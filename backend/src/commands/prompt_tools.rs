use super::raw_body::RawBody;
use super::util::run_blocking;
use crate::db::Job;
use crate::download_manager::{self, DownloadSpec, EnsureOpts};
use crate::gpu_jobs::{self, JobKind};
use crate::prompt_tools::{self, PromptToolsModelId, PromptToolsModels};
use serde::Serialize;
use tauri::AppHandle;

/// The Prompt Tools models (Qwen3.5 9B and 4B) with their size, GPU memory need and whether
/// each is installed, the one that suits this PC's GPU, and the one runs use.
#[tauri::command]
#[specta::specta]
pub async fn list_prompt_tools_models(app: AppHandle) -> Result<PromptToolsModels, String> {
    run_blocking(move || prompt_tools::list_models(&app)).await
}

/// Save `model` as the one Prompt Tools runs use. Refused while it isn't installed.
#[tauri::command]
#[specta::specta]
pub async fn set_prompt_tools_model(
    app: AppHandle,
    model: PromptToolsModelId,
) -> Result<(), String> {
    run_blocking(move || prompt_tools::set_active_model(&app, model)).await
}

/// Enqueue the install of the Prompt Tools model `provider_id` names (`qwen3.5-9b`,
/// `qwen3.5-4b`; an id older builds used asks for the 4B) via the Download Manager.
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

/// Queue image→prompt utility job on `args.image_paths` (one to
/// `IMAGE_TO_PROMPT_MAX_IMAGES` images, read together in `args.mode` when there are
/// several); returns job immediately; result via jobs://progress.
/// The job names the model it runs: `args.model`, or the active one. Refused in plain words
/// when there are no images or too many, or when that model, or any, isn't installed.
#[tauri::command]
#[specta::specta]
pub async fn run_image_to_prompt(
    app: AppHandle,
    mut args: prompt_tools::RunImageToPromptArgs,
) -> Result<Job, String> {
    run_blocking(move || {
        prompt_tools::check_image_count(args.image_paths.len())?;
        args.model = Some(prompt_tools::model_for_run(&app, args.model)?);
        enqueue_tool_job(&app, &args, "Image to Prompt")
    })
    .await
}

/// Queue a Prompt Enhancer job; returns job immediately; result via jobs://progress.
/// The job names the model it runs: `args.model`, or the active one. Refused in plain words
/// when that model, or any, isn't installed.
#[tauri::command]
#[specta::specta]
pub async fn run_prompt_enhance(
    app: AppHandle,
    mut args: prompt_tools::RunPromptEnhanceArgs,
) -> Result<Job, String> {
    run_blocking(move || {
        args.model = Some(prompt_tools::model_for_run(&app, args.model)?);
        enqueue_tool_job(&app, &args, "Prompt Enhancer")
    })
    .await
}
