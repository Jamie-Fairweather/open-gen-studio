//! Blocking Image→Prompt and Prompt Enhancer pipelines.

use super::ensure::{check_tool_nodes_loaded, report_run, start_comfy};
use super::io::stage_input_image;
use super::types::{
    provider_for_format, PromptFormat, PromptTarget, PromptToolsResult, Provider,
    RunImageToPromptArgs, RunPromptEnhanceArgs,
};
use super::workflows::{build_enhance_workflow, build_workflow, random_seed};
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

fn reject_model_error_text(text: &str) -> Result<String, String> {
    let t = text.trim();
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("error loading model")
        || lower.starts_with("error:")
        || lower.contains("error loading model:")
        || lower.contains("object has no attribute")
        || lower.contains("qwen3vlchathandler")
    {
        return Err(format!(
            "QwenVL failed to load: {t}. Dependencies were installed - if this persists, restart ComfyUI from Settings and retry."
        ));
    }
    let cleaned = strip_meta_tail(t);
    if cleaned.is_empty() {
        return Err("No prompt returned".into());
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

fn suggest_negative(target: PromptTarget, _format: PromptFormat) -> Option<String> {
    if matches!(target, PromptTarget::StableDiffusion) {
        Some("blurry, low quality, distorted, watermark, text artifacts, extra limbs".into())
    } else {
        None
    }
}

/// The steps before a tool builds its graph: refuse when `provider_pin` is not installed (a
/// run never installs; the Download Manager does), start ComfyUI and free VRAM for the model.
/// Returns ComfyUI's port.
fn prepare_comfy(
    app: &AppHandle,
    job_id: &str,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
    provider_pin: &str,
    preparing: &str,
) -> Result<u16, String> {
    report_run(app, job_id, JobStage::Start, preparing);
    if !crate::prompt_tools::provider_ready(app, provider_pin) {
        return Err("Model not installed. Install it from this tool page first.".into());
    }
    let port = start_comfy(app, job_id, db, processes, runtime)?;
    report_run(
        app,
        job_id,
        JobStage::Start,
        "Freeing VRAM before tool run…",
    );
    let _ = generate::free_vram(port);
    Ok(port)
}

/// Run a tool's text `workflow` on ComfyUI and return the model's prompt: stop here when the
/// job was cancelled, check ComfyUI has the nodes, queue it, wait up to `timeout`, and free
/// the model from VRAM again.
fn run_text_workflow(
    app: &AppHandle,
    job_id: &str,
    port: u16,
    cancel: &CancelToken,
    workflow: &Value,
    running: &str,
    timeout: Duration,
) -> Result<String, String> {
    if cancel.stop_requested() {
        return Err("cancelled".into());
    }
    check_tool_nodes_loaded(app, port, workflow)?;

    let client_id = Uuid::new_v4().to_string();
    report_run(app, job_id, JobStage::Run, running);
    let prompt_id = generate::queue_prompt(port, workflow, &client_id)?;
    let text =
        reject_model_error_text(&wait_for_text_or_cancel(port, &prompt_id, timeout, cancel)?)?;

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
    let provider = provider_for_format(format);

    let port = prepare_comfy(
        app,
        job_id,
        db,
        processes,
        runtime,
        provider.pin_id(),
        "Preparing Prompt Tools…",
    )?;
    // Deleted from ComfyUI's input folder when this run ends, however it ends.
    let staged = stage_input_image(app, &args.image_path)?;
    let workflow = build_workflow(format, target, &staged.filename(), random_seed())?;
    let text = run_text_workflow(
        app,
        job_id,
        port,
        cancel,
        &workflow,
        "Running image→prompt…",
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
        provider: provider.id().into(),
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
    let provider = Provider::QwenVl;

    let port = prepare_comfy(
        app,
        job_id,
        db,
        processes,
        runtime,
        provider.pin_id(),
        "Preparing Prompt Enhancer…",
    )?;
    let workflow = build_enhance_workflow(prompt, target, mode, random_seed());
    let text = run_text_workflow(
        app,
        job_id,
        port,
        cancel,
        &workflow,
        "Enhancing prompt…",
        Duration::from_secs(15 * 60),
    )?;
    let text = super::chatter::keep_first_prompt(&text);
    if text.is_empty() {
        return Err("No prompt returned".into());
    }

    Ok(PromptToolsResult {
        prompt: text,
        negative: suggest_negative(target, PromptFormat::General),
        provider: provider.id().into(),
        format: "enhance".into(),
        target: target.as_str().into(),
    })
}

#[cfg(test)]
mod tests {
    use super::{reject_model_error_text, strip_meta_tail};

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
    fn rejects_model_errors_and_empty_output() {
        assert!(reject_model_error_text("Error loading model: boom").is_err());
        assert!(reject_model_error_text("   ").is_err());
        assert_eq!(
            reject_model_error_text("  Subject: cat\nNotebook: none  ").unwrap(),
            "Subject: cat\nNotebook: none"
        );
    }
}
