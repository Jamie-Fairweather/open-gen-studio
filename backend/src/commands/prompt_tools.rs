use super::raw_body::RawBody;
use super::util::run_blocking;
use crate::db::Job;
use crate::download_manager::{self, DownloadSpec, EnsureOpts};
use crate::gpu_jobs::{self, JobKind};
use crate::prompt_tools::{self, PromptToolsWeightInfo};
use serde::Serialize;
use tauri::AppHandle;

#[tauri::command]
#[specta::specta]
pub async fn list_prompt_tools_weights(
    app: AppHandle,
) -> Result<Vec<PromptToolsWeightInfo>, String> {
    run_blocking(move || prompt_tools::list_weights(&app)).await
}

/// Enqueue Prompt Tools provider install via Download Manager.
#[tauri::command]
#[specta::specta]
pub async fn ensure_prompt_tools_provider(
    app: AppHandle,
    provider_id: String,
) -> Result<(), String> {
    run_blocking(move || {
        let _ = download_manager::ensure(
            &app,
            DownloadSpec::PromptTools {
                provider: provider_id,
            },
            EnsureOpts::default(),
        )?;
        Ok(())
    })
    .await
}

/// Save an image the user dropped, pasted or picked for Image to Prompt or one of the
/// Studio's image inputs (Vary start image, style reference, ControlNet image); returns its path.
/// Only PNG, JPEG and WebP up to 50 MB are accepted, judged by the bytes. The image is the
/// raw request body: call `saveTempToolImage` in `lib/host`, not this binding.
#[tauri::command]
#[specta::specta]
pub async fn save_temp_tool_image(app: AppHandle, body: RawBody) -> Result<String, String> {
    run_blocking(move || prompt_tools::save_temp_image(&app, &body.into_image_bytes()?)).await
}

/// Save the image on the system clipboard as an upload, like `save_temp_tool_image` (the
/// Paste of Image to Prompt and of the Studio's start, style and control images); returns
/// its path, or null when the clipboard holds no image.
#[tauri::command]
#[specta::specta]
pub async fn paste_tool_image(app: AppHandle) -> Result<Option<String>, String> {
    run_blocking(move || prompt_tools::paste_clipboard_image(&app)).await
}

/// Delete an Image to Prompt upload the panel no longer shows. Paths that aren't uploads,
/// and uploads a queued job still reads, are left alone.
#[tauri::command]
#[specta::specta]
pub async fn discard_temp_tool_image(app: AppHandle, path: String) -> Result<(), String> {
    run_blocking(move || prompt_tools::discard_upload(&app, &path)).await
}

/// Queue a Prompt Tools job running `args` (the runner tells the tools apart by their args),
/// shown as `label`; returns the job straight away.
fn enqueue_tool_job(app: &AppHandle, args: &impl Serialize, label: &str) -> Result<Job, String> {
    let params = serde_json::to_string(args).map_err(|e| format!("bad Prompt Tools args: {e}"))?;
    gpu_jobs::enqueue(app, JobKind::PromptTools, &params, label.into())
}

/// Queue image→prompt utility job; returns job immediately; result via jobs://progress.
#[tauri::command]
#[specta::specta]
pub fn run_image_to_prompt(
    app: AppHandle,
    args: prompt_tools::RunImageToPromptArgs,
) -> Result<Job, String> {
    enqueue_tool_job(&app, &args, "Image to Prompt")
}

/// Queue a Prompt Enhancer job; returns job immediately; result via jobs://progress.
#[tauri::command]
#[specta::specta]
pub fn run_prompt_enhance(
    app: AppHandle,
    args: prompt_tools::RunPromptEnhanceArgs,
) -> Result<Job, String> {
    enqueue_tool_job(&app, &args, "Prompt Enhancer")
}
