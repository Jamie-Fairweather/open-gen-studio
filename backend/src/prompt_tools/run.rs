//! Blocking Image→Prompt and Prompt Enhancer pipelines.

use super::ensure::{
    emit_progress, ensure_comfy_with_nodes, ensure_provider, provider_required_nodes,
};
use super::io::stage_input_image;
use super::types::{
    provider_for_format, PromptFormat, PromptTarget, PromptToolResult, Provider,
    RunImageToPromptArgs, RunPromptEnhanceArgs,
};
use super::workflows::{build_enhance_workflow, build_workflow};
use crate::comfy::ProcessState;
use crate::db::{Db, Job, RuntimeInstall};
use crate::generate;
use serde_json::json;
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

/// Wait for a text prompt. On any failure (timeout, error, cancel) take it off ComfyUI, so it
/// does not keep the GPU and leave the next job stuck at 0%.
fn wait_for_text_or_cancel(
    port: u16,
    prompt_id: &str,
    timeout: Duration,
    cancelled: &Mutex<HashSet<String>>,
    job_id: &str,
) -> Result<String, String> {
    generate::wait_for_text(port, prompt_id, timeout, cancelled, job_id).inspect_err(|_| {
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
fn starts_with_meta_label(paragraph: &str) -> bool {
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

pub(crate) fn job_cancelled(cancelled: &Mutex<HashSet<String>>, job_id: &str) -> bool {
    cancelled
        .lock()
        .map(|set| set.contains(job_id))
        .unwrap_or(false)
}

/// Blocking image→prompt pipeline.
pub fn run_image_to_prompt(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    cancelled: &Mutex<HashSet<String>>,
    job: &Job,
    args: &RunImageToPromptArgs,
    runtime: &RuntimeInstall,
) -> Result<PromptToolResult, String> {
    let format = PromptFormat::from_str(&args.format)?;
    let target = PromptTarget::from_str(&args.target)?.resolve(args.arch.as_deref());
    let provider = provider_for_format(format);

    emit_progress(
        app,
        "prepare",
        "Preparing Prompt Tools…",
        Some(provider.id()),
        None,
    );
    if !crate::prompt_tools::provider_ready(app, provider.pin_id()) {
        return Err("Model not installed. Install it from this tool page first.".into());
    }
    let ensured = ensure_provider(app, provider.pin_id())?;
    let port = ensure_comfy_with_nodes(
        app,
        db,
        processes,
        runtime,
        provider_required_nodes(provider),
        ensured.restart_comfy,
    )?;
    emit_progress(app, "free", "Freeing VRAM before tool run…", None, None);
    let _ = generate::free_vram(port);

    let filename = stage_input_image(app, &args.image_path)?;
    let workflow = build_workflow(format, target, &filename)?;

    if job_cancelled(cancelled, &job.id) {
        return Err("cancelled".into());
    }

    let client_id = Uuid::new_v4().to_string();
    emit_progress(app, "queue", "Running image→prompt…", None, None);
    let prompt_id = generate::queue_prompt(port, &workflow, &client_id)?;
    let text = reject_model_error_text(&wait_for_text_or_cancel(
        port,
        &prompt_id,
        Duration::from_secs(20 * 60),
        cancelled,
        &job.id,
    )?)?;

    emit_progress(app, "free", "Freeing tool models from VRAM…", None, None);
    let _ = generate::free_vram(port);

    let _ = app.emit(
        "jobs://progress",
        json!({
            "jobId": job.id,
            "stage": "done",
            "message": "Prompt ready",
            "text": text,
        }),
    );

    Ok(PromptToolResult {
        prompt: text,
        negative: suggest_negative(target, format),
        provider: provider.id().into(),
        format: format.as_str().into(),
        target: target.as_str().into(),
    })
}

/// Blocking prompt enhance pipeline.
pub fn run_prompt_enhance(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    cancelled: &Mutex<HashSet<String>>,
    job: &Job,
    args: &RunPromptEnhanceArgs,
    runtime: &RuntimeInstall,
) -> Result<PromptToolResult, String> {
    let prompt = args.prompt.trim();
    if prompt.is_empty() {
        return Err("Prompt is empty - use Image to Prompt or type an idea first".into());
    }
    let target = PromptTarget::from_str(&args.target)?.resolve(args.arch.as_deref());
    let mode = args.mode.as_deref().unwrap_or("expand");

    emit_progress(app, "prepare", "Preparing Prompt Enhancer…", None, None);
    if !crate::prompt_tools::provider_ready(app, "qwenvl") {
        return Err("Model not installed. Install it from this tool page first.".into());
    }
    let ensured = ensure_provider(app, "qwenvl")?;
    let port = ensure_comfy_with_nodes(
        app,
        db,
        processes,
        runtime,
        provider_required_nodes(Provider::QwenVl),
        ensured.restart_comfy,
    )?;
    emit_progress(app, "free", "Freeing VRAM before tool run…", None, None);
    let _ = generate::free_vram(port);

    let workflow = build_enhance_workflow(prompt, target, mode);
    if job_cancelled(cancelled, &job.id) {
        return Err("cancelled".into());
    }

    let client_id = Uuid::new_v4().to_string();
    emit_progress(app, "queue", "Enhancing prompt…", None, None);
    let prompt_id = generate::queue_prompt(port, &workflow, &client_id)?;
    let text = reject_model_error_text(&wait_for_text_or_cancel(
        port,
        &prompt_id,
        Duration::from_secs(15 * 60),
        cancelled,
        &job.id,
    )?)?;

    emit_progress(app, "free", "Freeing tool models from VRAM…", None, None);
    let _ = generate::free_vram(port);

    let _ = app.emit(
        "jobs://progress",
        json!({
            "jobId": job.id,
            "stage": "done",
            "message": "Enhanced prompt ready",
            "text": text,
        }),
    );

    Ok(PromptToolResult {
        prompt: text,
        negative: suggest_negative(target, PromptFormat::General),
        provider: Provider::QwenVl.id().into(),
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
