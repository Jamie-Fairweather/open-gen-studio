//! Blocking Image→Prompt and Prompt Enhancer pipelines.

use super::ensure::{
    check_tool_nodes_loaded, model_for_run, report_run, report_tokens, start_comfy,
};
use super::io::{stage_input_images, StagedInput};
use super::models::PromptToolsModelId;
use super::types::{
    check_image_count, ImageInput, ImageSetMode, PromptFormat, PromptTarget, PromptToolsOutput,
    PromptToolsResult, RunImageToPromptArgs, RunPromptEnhanceArgs,
};
use super::workflows::{
    build_enhance_workflow, build_image_workflow, random_seed, Sampling, TextGraph,
};
use crate::comfy::ProcessState;
use crate::db::{Db, RuntimeInstall};
use crate::generate::{self, TextOutputs};
use crate::gpu_jobs::CancelToken;
use crate::ipc::JobStage;
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;
use uuid::Uuid;

/// Wait for a text prompt over `socket` (or `/history` without one), handing each token
/// count to `on_progress`. On any failure (no progress, error, cancel) take it off ComfyUI,
/// so it does not keep the GPU and leave the next job stuck at 0%.
pub(crate) fn wait_for_text_or_cancel(
    socket: Option<generate::ComfySocket>,
    port: u16,
    prompt_id: &str,
    idle_timeout: Duration,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(u32, u32),
) -> Result<TextOutputs, String> {
    generate::wait_for_text(socket, port, prompt_id, idle_timeout, cancel, on_progress).inspect_err(
        |_| {
            if let Err(e) = generate::cancel_prompt(port, prompt_id) {
                log::warn!("could not take prompt {prompt_id} off ComfyUI: {e}");
            }
        },
    )
}

/// What a run's model wrote: the prompt to show, and its reasoning when it thought first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ModelText {
    /// The answer, reasoning and trailing chatter stripped ([`clean_model_text`]).
    answer: String,
    /// The reasoning from the graph's reasoning node, trimmed; `None` with thinking off or
    /// when it is blank.
    reasoning: Option<String>,
}

/// Read what the model wrote from the nodes `graph` wired for it.
///
/// # Errors
/// When the answer is empty once cleaned ([`clean_model_text`]).
fn model_text(
    graph: &TextGraph,
    outputs: &TextOutputs,
    thinking: bool,
) -> Result<ModelText, String> {
    let answer = clean_model_text(outputs.node(graph.answer_node).unwrap_or(""), thinking)?;
    let reasoning = graph
        .reasoning_node
        .filter(|_| thinking)
        .and_then(|node| outputs.node(node))
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string);
    Ok(ModelText { answer, reasoning })
}

/// How long a run may go with no sign that ComfyUI is working on it before it is stopped,
/// as for image jobs. A healthy run reports a token many times a second, so a long answer
/// (thinking on a slow GPU) is never cut off by a fixed deadline.
pub(crate) const TEXT_IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Opening and closing tags of the model's reasoning.
const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

/// The model's answer without its reasoning: every `<think>…</think>` block goes, as does
/// everything before a `</think>` that has no opening tag (the chat template can open the
/// block itself) and everything after an opening tag that never closes (the answer ran
/// out of room while still thinking).
pub(crate) fn strip_thinking(text: &str) -> String {
    let mut rest = text;
    if let Some(close) = rest.find(THINK_CLOSE) {
        if !rest[..close].contains(THINK_OPEN) {
            rest = &rest[close + THINK_CLOSE.len()..];
        }
    }
    let mut out = String::with_capacity(rest.len());
    while let Some(open) = rest.find(THINK_OPEN) {
        out.push_str(&rest[..open]);
        let inside = &rest[open + THINK_OPEN.len()..];
        match inside.find(THINK_CLOSE) {
            Some(close) => rest = &inside[close + THINK_CLOSE.len()..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The prompt to show from the model's `text`: any reasoning stripped, then trailing
/// chatter. Refused when nothing is left; `thinking` says why that likely happened.
///
/// ComfyUI's `TextGenerateV2` already takes the reasoning out of its answer, and when the
/// reasoning runs out of room before `</think>` the answer comes back empty. So with
/// thinking on, an empty answer means the model spent its length thinking.
/// [`strip_thinking`] stays as a safety net in case raw tags ever come through.
fn clean_model_text(text: &str, thinking: bool) -> Result<String, String> {
    let cleaned = strip_meta_tail(strip_thinking(text).trim());
    if cleaned.is_empty() {
        return Err(if thinking {
            "The model used up its answer length while thinking. Try again, or turn thinking off."
                .into()
        } else {
            "No prompt returned".into()
        });
    }
    Ok(cleaned)
}

/// True when a paragraph opens with a meta label such as `Note:`, `**Important:**` or
/// `(Disclaimer -`. Prose that merely starts with those words ("Notebooks…",
/// "Important landmarks…") is not a label.
pub(super) fn starts_with_meta_label(paragraph: &str) -> bool {
    let lower = paragraph.to_ascii_lowercase();
    let body = lower.trim_start_matches(['*', '#', '-', '_', '(', '[', ' ']);
    let word_len = body
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(body.len());
    let (word, rest) = body.split_at(word_len);
    if !matches!(word, "note" | "notes" | "disclaimer" | "important") {
        return false;
    }
    // `Note: …`, `**Note:**`, `(Note: …`, or a spaced dash (`Note - …`).
    // "Note-worthy" or "Notes on the desk" stay prose.
    rest.trim_start_matches(['*', '_', ')', ']', ' '])
        .starts_with(':')
        || rest.starts_with(" - ")
        || rest.starts_with(" — ")
}

/// Drop trailing model chatter (Notes / disclaimers) that sometimes follows the real prompt.
fn strip_meta_tail(text: &str) -> String {
    let parts: Vec<&str> = text.split("\n\n").collect();
    if parts.len() < 2 {
        return text.to_string();
    }
    let mut end = parts.len();
    while end > 1 {
        let last = parts[end - 1].trim();
        let lower = last.to_ascii_lowercase();
        let is_meta = starts_with_meta_label(last)
            || lower.contains("original query specifically")
            || lower.contains("remains compliant")
            || lower.contains("visually verifiable");
        if is_meta {
            end -= 1;
        } else {
            break;
        }
    }
    parts[..end].join("\n\n").trim().to_string()
}

/// The progress line while the model runs: `running`, or that it is thinking first.
fn running_message(running: &'static str, thinking: bool) -> &'static str {
    if thinking {
        "Thinking before answering…"
    } else {
        running
    }
}

/// The progress line while Image to Prompt runs on `input`.
fn image_running_label(input: ImageInput) -> &'static str {
    match input {
        ImageInput::One => "Running image→prompt…",
        ImageInput::Set { .. } => "Reading the images…",
    }
}

/// The text to show from Image to Prompt's cleaned `answer`. A single prompt in prose
/// (General or Graphic design, for one image or the style a set shares) loses anything the
/// model wrote after it. "Describe each" holds one part per image and "What's different" is
/// a list, so neither is cut down to its first paragraph.
fn image_answer(answer: &str, format: PromptFormat, input: ImageInput) -> String {
    let one_prompt = matches!(input.mode(), None | Some(ImageSetMode::Common));
    if one_prompt && matches!(format, PromptFormat::General | PromptFormat::GraphicDesign) {
        super::chatter::keep_first_prompt(answer)
    } else {
        answer.trim().to_string()
    }
}

/// The suggested negative prompt for an Image to Prompt result; none for a list of
/// differences, which is not a prompt.
fn image_negative(target: PromptTarget, format: PromptFormat, input: ImageInput) -> Option<String> {
    if input.mode() == Some(ImageSetMode::Difference) {
        return None;
    }
    suggest_negative(target, format)
}

fn suggest_negative(target: PromptTarget, _format: PromptFormat) -> Option<String> {
    if matches!(target, PromptTarget::StableDiffusion) {
        Some("blurry, low quality, distorted, watermark, text artifacts, extra limbs".into())
    } else {
        None
    }
}

/// The steps before a tool builds its graph: pick the model (`requested`, or the active
/// one), refusing when it is not installed (a run never installs; the Download Manager
/// does), start ComfyUI and free VRAM for the model. Returns the model and ComfyUI's port.
fn prepare_comfy(
    app: &AppHandle,
    job_id: &str,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
    requested: Option<PromptToolsModelId>,
    preparing: &str,
) -> Result<(PromptToolsModelId, u16), String> {
    report_run(app, job_id, JobStage::Start, preparing);
    let model = model_for_run(app, requested)?;
    let port = start_comfy(app, job_id, db, processes, runtime)?;
    report_run(
        app,
        job_id,
        JobStage::Start,
        "Freeing VRAM before tool run…",
    );
    // Prompt Tools always frees before and after its run, so it never asks the record of
    // what is loaded (`gpu_jobs::vram`); each free leaves that record unknown.
    let _ = generate::free_vram(port);
    Ok((model, port))
}

/// Run a tool's text `graph` on ComfyUI and return what the model wrote: stop here when the
/// job was cancelled, check ComfyUI has the nodes, queue it, follow it on ComfyUI's socket
/// (each token count goes to the screen under `running`) until it finishes or shows no
/// progress for `idle_timeout`, strip the reasoning (`thinking`) from the answer, and free
/// the model from VRAM again.
#[allow(clippy::too_many_arguments)] // One tool run's context; a struct would only wrap it.
fn run_text_workflow(
    app: &AppHandle,
    job_id: &str,
    port: u16,
    cancel: &CancelToken,
    graph: &TextGraph,
    running: &str,
    thinking: bool,
    idle_timeout: Duration,
) -> Result<ModelText, String> {
    if cancel.stop_requested() {
        return Err("cancelled".into());
    }
    check_tool_nodes_loaded(port, &graph.workflow, "Prompt Tools")?;

    let client_id = Uuid::new_v4().to_string();
    // Subscribe before /prompt so ComfyUI sends this prompt's progress here. Without the
    // socket the wait polls `/history` and the screen shows only `running`.
    let socket = generate::connect_comfy_ws(port, &client_id)
        .inspect_err(|e| log::warn!("Prompt Tools: no live progress: {e}"))
        .ok();
    report_run(app, job_id, JobStage::Run, running);
    let prompt_id = generate::queue_prompt(port, &graph.workflow, &client_id)?;
    let outputs = wait_for_text_or_cancel(
        socket,
        port,
        &prompt_id,
        idle_timeout,
        cancel,
        &mut |written, most| report_tokens(app, job_id, running, written, most),
    )?;
    let text = model_text(graph, &outputs, thinking)?;

    report_run(app, job_id, JobStage::Run, "Freeing tool models from VRAM…");
    let _ = generate::free_vram(port);
    Ok(text)
}

/// Blocking image→prompt pipeline for job `job_id`, reporting its steps on that job. The job
/// runner sends the "done" event with the result.
///
/// # Errors
/// When the model is not installed, ComfyUI can't run the graph, or the run fails or stops.
pub fn run_image_to_prompt(
    app: &AppHandle,
    job_id: &str,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    cancel: &CancelToken,
    args: &RunImageToPromptArgs,
    runtime: &RuntimeInstall,
) -> Result<PromptToolsOutput, String> {
    let format = PromptFormat::from_str(&args.format)?;
    let target = PromptTarget::from_str(&args.target)?.resolve(args.arch.as_deref());
    check_image_count(args.image_paths.len())?;
    let input = ImageInput::new(args.image_paths.len(), args.mode);

    let (model, port) = prepare_comfy(
        app,
        job_id,
        db,
        processes,
        runtime,
        args.model,
        "Preparing Prompt Tools…",
    )?;
    // Deleted from ComfyUI's input folder when this run ends, however it ends.
    let staged = stage_input_images(app, &args.image_paths)?;
    let filenames: Vec<String> = staged.iter().map(StagedInput::filename).collect();
    let sampling = Sampling {
        thinking: args.thinking,
        seed: random_seed(),
    };
    let graph = build_image_workflow(model, format, target, &filenames, args.mode, sampling);
    let ModelText { answer, reasoning } = run_text_workflow(
        app,
        job_id,
        port,
        cancel,
        &graph,
        running_message(image_running_label(input), args.thinking),
        args.thinking,
        TEXT_IDLE_TIMEOUT,
    )?;
    let text = image_answer(&answer, format, input);
    if text.is_empty() {
        return Err("No prompt returned".into());
    }

    Ok(PromptToolsOutput {
        result: PromptToolsResult {
            prompt: text,
            negative: image_negative(target, format, input),
            provider: model.as_str().into(),
            format: format.as_str().into(),
            target: target.as_str().into(),
        },
        reasoning,
    })
}

/// Blocking prompt enhance pipeline for job `job_id`, reporting its steps on that job. The
/// job runner sends the "done" event with the result.
///
/// # Errors
/// When the prompt is empty, the model is not installed, ComfyUI can't run the graph, or the
/// run fails or stops.
pub fn run_prompt_enhance(
    app: &AppHandle,
    job_id: &str,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    cancel: &CancelToken,
    args: &RunPromptEnhanceArgs,
    runtime: &RuntimeInstall,
) -> Result<PromptToolsOutput, String> {
    let prompt = args.prompt.trim();
    if prompt.is_empty() {
        return Err("Prompt is empty - use Image to Prompt or type an idea first".into());
    }
    let target = PromptTarget::from_str(&args.target)?.resolve(args.arch.as_deref());
    let mode = args.mode.as_deref().unwrap_or("expand");

    let (model, port) = prepare_comfy(
        app,
        job_id,
        db,
        processes,
        runtime,
        args.model,
        "Preparing Prompt Enhancer…",
    )?;
    let sampling = Sampling {
        thinking: args.thinking,
        seed: random_seed(),
    };
    let graph = build_enhance_workflow(model, prompt, target, mode, sampling);
    let ModelText { answer, reasoning } = run_text_workflow(
        app,
        job_id,
        port,
        cancel,
        &graph,
        running_message("Enhancing prompt…", args.thinking),
        args.thinking,
        TEXT_IDLE_TIMEOUT,
    )?;
    let text = super::chatter::keep_first_prompt(&answer);
    if text.is_empty() {
        return Err("No prompt returned".into());
    }

    Ok(PromptToolsOutput {
        result: PromptToolsResult {
            prompt: text,
            negative: suggest_negative(target, PromptFormat::General),
            provider: model.as_str().into(),
            format: "enhance".into(),
            target: target.as_str().into(),
        },
        reasoning,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        clean_model_text, image_answer, image_negative, image_running_label, model_text,
        running_message, strip_meta_tail, strip_thinking, ModelText,
    };
    use crate::generate::TextOutputs;
    use crate::prompt_tools::models::PromptToolsModelId;
    use crate::prompt_tools::types::{ImageInput, ImageSetMode, PromptFormat, PromptTarget};
    use crate::prompt_tools::workflows::{build_enhance_workflow, Sampling};
    use serde_json::json;

    /// What ComfyUI's `/history` holds for a finished text prompt: each `PreviewAny` node's
    /// `text`, as `["…"]`.
    fn outputs(nodes: &[(&str, &str)]) -> TextOutputs {
        let mut by_node = serde_json::Map::new();
        for (node, text) in nodes {
            by_node.insert((*node).into(), json!({ "text": [text] }));
        }
        TextOutputs::from_entry(&json!({ "outputs": by_node }))
    }

    #[test]
    fn the_answer_and_the_reasoning_come_from_their_own_nodes() {
        let thinking = Sampling {
            thinking: true,
            seed: 1,
        };
        let graph = build_enhance_workflow(
            PromptToolsModelId::Qwen4B,
            "a fox",
            PromptTarget::Flux,
            "expand",
            thinking,
        );
        let reasoning_node = graph.reasoning_node.unwrap();
        let text = model_text(
            &graph,
            &outputs(&[
                (graph.answer_node, "A red fox in snow."),
                (reasoning_node, "\nThe user wants a fox; add snow.\n"),
            ]),
            true,
        )
        .unwrap();
        assert_eq!(
            text,
            ModelText {
                answer: "A red fox in snow.".into(),
                reasoning: Some("The user wants a fox; add snow.".into()),
            }
        );

        // Blank reasoning is no reasoning.
        let text = model_text(
            &graph,
            &outputs(&[(graph.answer_node, "A fox."), (reasoning_node, "  ")]),
            true,
        )
        .unwrap();
        assert_eq!(text.reasoning, None);
    }

    #[test]
    fn thinking_off_never_returns_reasoning() {
        let graph = build_enhance_workflow(
            PromptToolsModelId::Qwen4B,
            "a fox",
            PromptTarget::Flux,
            "expand",
            Sampling {
                thinking: false,
                seed: 1,
            },
        );
        assert_eq!(graph.reasoning_node, None);
        // Even if some other node showed text, only the answer node is read.
        let text = model_text(
            &graph,
            &outputs(&[(graph.answer_node, "A fox."), ("99", "stray text")]),
            false,
        )
        .unwrap();
        assert_eq!(text.answer, "A fox.");
        assert_eq!(text.reasoning, None);
    }

    #[test]
    fn an_empty_answer_after_thinking_says_the_length_ran_out() {
        // TextGenerateV2 leaves slot 0 empty when the reasoning used up `max_length`; the
        // run says so instead of a generic "no text".
        let graph = build_enhance_workflow(
            PromptToolsModelId::Qwen4B,
            "a fox",
            PromptTarget::Flux,
            "expand",
            Sampling {
                thinking: true,
                seed: 1,
            },
        );
        let err = model_text(
            &graph,
            &outputs(&[
                (graph.answer_node, ""),
                (graph.reasoning_node.unwrap(), "First the fox, then"),
            ]),
            true,
        )
        .unwrap_err();
        assert!(
            err.starts_with("The model used up its answer length"),
            "{err}"
        );
    }

    #[test]
    fn strips_trailing_meta_paragraphs() {
        let text =
            "A red fox in snow.\n\nNote: I avoided naming the brand.\n\n**Disclaimer:** generated.";
        assert_eq!(strip_meta_tail(text), "A red fox in snow.");
        assert_eq!(
            strip_meta_tail("Prompt body.\n\n(Important - keep the flash look)"),
            "Prompt body."
        );
        assert_eq!(
            strip_meta_tail("Prompt body.\n\nNotes - shot on film."),
            "Prompt body."
        );
        assert_eq!(
            strip_meta_tail("Prompt body.\n\n**Note**: shot on film."),
            "Prompt body."
        );
        assert_eq!(
            strip_meta_tail("Prompt body.\n\nThis remains compliant with the request."),
            "Prompt body."
        );
    }

    #[test]
    fn keeps_real_paragraphs_that_start_with_note_or_important() {
        for text in [
            "A cluttered desk.\n\nNotebooks and pens are scattered across the left side.",
            "A cluttered desk.\n\nNoted architect's sketches pinned to the wall.",
            "A city street.\n\nImportant landmarks: a clock tower behind the tram.",
            "A city street.\n\nImportantly, the tram sits in the near foreground.",
            "A studio shot.\n\nNote-worthy detail: chipped red nail polish.",
        ] {
            assert_eq!(strip_meta_tail(text), text);
        }
    }

    #[test]
    fn single_paragraph_is_untouched() {
        assert_eq!(
            strip_meta_tail("Note: just one paragraph"),
            "Note: just one paragraph"
        );
    }

    #[test]
    fn rejects_empty_output_and_keeps_the_answer() {
        assert!(clean_model_text("   ", false).is_err());
        assert_eq!(
            clean_model_text("  Subject: cat\nNotebook: none  ", false).unwrap(),
            "Subject: cat\nNotebook: none"
        );
    }

    #[test]
    fn strips_the_reasoning_before_the_answer_is_shown_or_parsed() {
        let cases = [
            // Thinking on: the model's block, then its answer.
            (
                "<think>\nThe image shows a fox.\n</think>\n\nA red fox in snow.",
                "A red fox in snow.",
            ),
            // Thinking off: the template's empty block can come back too.
            (
                "<think>\n\n</think>\n\nA red fox in snow.",
                "A red fox in snow.",
            ),
            // The template opened the block, so only its end comes back.
            (
                "Let me look closely.\n</think>\nA red fox in snow.",
                "A red fox in snow.",
            ),
            // JSON after the reasoning parses on its own.
            (
                "<think>keys first</think>{\"subject\": \"fox\"}",
                "{\"subject\": \"fox\"}",
            ),
            // No reasoning at all: untouched.
            ("A red fox in snow.", "A red fox in snow."),
        ];
        for (raw, want) in cases {
            assert_eq!(clean_model_text(raw, true).unwrap(), want, "{raw:?}");
            assert_eq!(clean_model_text(raw, false).unwrap(), want, "{raw:?}");
        }
        assert_eq!(strip_thinking("a<think>x</think>b<think>y</think>c"), "abc");
    }

    #[test]
    fn reasoning_cut_off_before_its_answer_is_refused_in_plain_words() {
        let err =
            clean_model_text("<think>\nFirst, the fox. Then the snow, the", true).unwrap_err();
        assert_eq!(
            err,
            "The model used up its answer length while thinking. Try again, or turn thinking off."
        );
        assert_eq!(
            clean_model_text("<think>half", false).unwrap_err(),
            "No prompt returned"
        );
    }

    #[test]
    fn an_empty_answer_with_thinking_on_says_the_length_ran_out() {
        // What ComfyUI's TextGenerateV2 returns in its answer slot when `max_length` cuts the
        // reasoning off: the reasoning went to the other slot and the answer is empty.
        assert_eq!(
            clean_model_text("", true).unwrap_err(),
            "The model used up its answer length while thinking. Try again, or turn thinking off."
        );
        assert_eq!(
            clean_model_text("", false).unwrap_err(),
            "No prompt returned"
        );
    }

    #[test]
    fn only_a_single_prompt_is_cut_after_its_first_paragraph() {
        let two = "A red fox in snow.\n\nAlternatively: a fox at dusk.";
        let one = ImageInput::One;
        let set = |mode| ImageInput::new(3, mode);
        // One image, or the style a set shares: a single prompt, chatter after it dropped.
        assert_eq!(
            image_answer(two, PromptFormat::General, one),
            "A red fox in snow."
        );
        assert_eq!(
            image_answer(two, PromptFormat::GraphicDesign, set(ImageSetMode::Common)),
            "A red fox in snow."
        );
        // "Describe each" keeps every image's part; "What's different" its whole list.
        let parts = "Image 1:\nA red fox.\n\nImage 2:\nA grey wolf.\n\nImage 3:\nA hare.";
        assert_eq!(
            image_answer(parts, PromptFormat::General, set(ImageSetMode::Each)),
            parts
        );
        let list = "- Image 1 is a photo; Image 2 is a painting.\n\n- Image 3 is at night.";
        assert_eq!(
            image_answer(list, PromptFormat::General, set(ImageSetMode::Difference)),
            list
        );
        // Structured and JSON were never cut.
        assert_eq!(image_answer(two, PromptFormat::Json, one), two);
    }

    #[test]
    fn a_list_of_differences_gets_no_negative_prompt() {
        let sd = PromptTarget::StableDiffusion;
        let fmt = PromptFormat::General;
        assert!(image_negative(sd, fmt, ImageInput::One).is_some());
        assert!(image_negative(sd, fmt, ImageInput::new(2, ImageSetMode::Common)).is_some());
        assert!(image_negative(sd, fmt, ImageInput::new(2, ImageSetMode::Each)).is_some());
        assert_eq!(
            image_negative(sd, fmt, ImageInput::new(2, ImageSetMode::Difference)),
            None
        );
        assert_eq!(
            image_running_label(ImageInput::One),
            "Running image→prompt…"
        );
        assert_eq!(
            image_running_label(ImageInput::new(2, ImageSetMode::Common)),
            "Reading the images…"
        );
    }

    #[test]
    fn the_progress_line_says_when_the_model_thinks_first() {
        assert_eq!(
            running_message("Enhancing prompt…", false),
            "Enhancing prompt…"
        );
        assert_eq!(
            running_message("Enhancing prompt…", true),
            "Thinking before answering…"
        );
    }
}
