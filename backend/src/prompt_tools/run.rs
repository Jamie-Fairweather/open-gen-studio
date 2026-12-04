//! Blocking Image→Prompt and Prompt Enhancer pipelines.

use super::ensure::{check_tool_nodes_loaded, model_for_run, report_run, start_comfy};
use super::io::stage_input_image;
use super::models::PromptToolsModelId;
use super::types::{
    PromptFormat, PromptTarget, PromptToolsResult, RunImageToPromptArgs, RunPromptEnhanceArgs,
};
use super::workflows::{build_enhance_workflow, build_image_workflow, random_seed, Sampling};
use crate::comfy::ProcessState;
use crate::db::{Db, RuntimeInstall};
use crate::generate;
use crate::gpu_jobs::CancelToken;
use crate::ipc::JobStage;
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;
use uuid::Uuid;

/// Wait for a text prompt. On any failure (timeout, error, cancel) take it off ComfyUI, so it
/// does not keep the GPU and leave the next job stuck at 0%.
fn wait_for_text_or_cancel(
    port: u16,
    prompt_id: &str,
    timeout: Duration,
    cancel: &CancelToken,
) -> Result<String, String> {
    generate::wait_for_text(port, prompt_id, timeout, cancel).inspect_err(|_| {
        if let Err(e) = generate::cancel_prompt(port, prompt_id) {
            log::warn!("could not take prompt {prompt_id} off ComfyUI: {e}");
        }
    })
}

/// Opening and closing tags of the model's reasoning.
const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

/// The model's answer without its reasoning: every `<think>…</think>` block goes, as does
/// everything before a `</think>` that has no opening tag (the chat template can open the
/// block itself) and everything after an opening tag that never closes (the answer ran
/// out of room while still thinking).
fn strip_thinking(text: &str) -> String {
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
    let _ = generate::free_vram(port);
    Ok((model, port))
}

/// Run a tool's text `workflow` on ComfyUI and return the model's prompt: stop here when the
/// job was cancelled, check ComfyUI has the nodes, queue it, wait up to `timeout`, strip
/// the reasoning (`thinking`) from the answer, and free the model from VRAM again.
#[allow(clippy::too_many_arguments)] // One tool run's context; a struct would only wrap it.
fn run_text_workflow(
    app: &AppHandle,
    job_id: &str,
    port: u16,
    cancel: &CancelToken,
    workflow: &Value,
    running: &str,
    thinking: bool,
    timeout: Duration,
) -> Result<String, String> {
    if cancel.stop_requested() {
        return Err("cancelled".into());
    }
    check_tool_nodes_loaded(port, workflow)?;

    let client_id = Uuid::new_v4().to_string();
    report_run(app, job_id, JobStage::Run, running);
    let prompt_id = generate::queue_prompt(port, workflow, &client_id)?;
    let text = clean_model_text(
        &wait_for_text_or_cancel(port, &prompt_id, timeout, cancel)?,
        thinking,
    )?;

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
) -> Result<PromptToolsResult, String> {
    let format = PromptFormat::from_str(&args.format)?;
    let target = PromptTarget::from_str(&args.target)?.resolve(args.arch.as_deref());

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
    let staged = stage_input_image(app, &args.image_path)?;
    let sampling = Sampling {
        thinking: args.thinking,
        seed: random_seed(),
    };
    let workflow = build_image_workflow(model, format, target, &staged.filename(), sampling);
    let text = run_text_workflow(
        app,
        job_id,
        port,
        cancel,
        &workflow,
        running_message("Running image→prompt…", args.thinking),
        args.thinking,
        Duration::from_secs(20 * 60),
    )?;
    // One-prompt formats: drop anything the model wrote after the prompt.
    let text = if matches!(format, PromptFormat::General | PromptFormat::GraphicDesign) {
        super::chatter::keep_first_prompt(&text)
    } else {
        text
    };
    if text.is_empty() {
        return Err("No prompt returned".into());
    }

    Ok(PromptToolsResult {
        prompt: text,
        negative: suggest_negative(target, format),
        provider: model.as_str().into(),
        format: format.as_str().into(),
        target: target.as_str().into(),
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
) -> Result<PromptToolsResult, String> {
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
    let workflow = build_enhance_workflow(model, prompt, target, mode, sampling);
    let text = run_text_workflow(
        app,
        job_id,
        port,
        cancel,
        &workflow,
        running_message("Enhancing prompt…", args.thinking),
        args.thinking,
        Duration::from_secs(15 * 60),
    )?;
    let text = super::chatter::keep_first_prompt(&text);
    if text.is_empty() {
        return Err("No prompt returned".into());
    }

    Ok(PromptToolsResult {
        prompt: text,
        negative: suggest_negative(target, PromptFormat::General),
        provider: model.as_str().into(),
        format: "enhance".into(),
        target: target.as_str().into(),
    })
}

#[cfg(test)]
mod tests {
    use super::{clean_model_text, running_message, strip_meta_tail, strip_thinking};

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
