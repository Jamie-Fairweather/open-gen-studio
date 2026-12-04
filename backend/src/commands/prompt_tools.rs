use super::util::run_blocking;
use crate::db::Job;
use crate::download_manager::{self, DownloadSpec, EnsureOpts};
use crate::gpu_jobs::{self, JobKind};
use crate::prompt_tools::{self, PromptToolWeightInfo};
use tauri::AppHandle;

#[tauri::command]
#[specta::specta]
pub async fn list_prompt_tool_weights(app: AppHandle) -> Result<Vec<PromptToolWeightInfo>, String> {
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

#[tauri::command]
#[specta::specta]
pub async fn save_temp_tool_image(
    app: AppHandle,
    bytes: Vec<u8>,
    ext: String,
) -> Result<String, String> {
    run_blocking(move || prompt_tools::save_temp_image(&app, bytes, &ext)).await
}

/// Queue image→prompt utility job; returns job immediately; result via jobs://progress.
#[tauri::command]
#[specta::specta]
pub fn run_image_to_prompt(
    app: AppHandle,
    args: prompt_tools::RunImageToPromptArgs,
) -> Result<Job, String> {
    let params = serde_json::to_string(&args).unwrap_or_else(|_| "{}".into());
    gpu_jobs::enqueue(&app, JobKind::PromptTool, &params, "Image to Prompt".into())
}

/// Queue a Prompt Enhancer job; returns job immediately; result via jobs://progress.
#[tauri::command]
#[specta::specta]
pub fn run_prompt_enhance(
    app: AppHandle,
    args: prompt_tools::RunPromptEnhanceArgs,
) -> Result<Job, String> {
    let params = serde_json::to_string(&args).unwrap_or_else(|_| "{}".into());
    gpu_jobs::enqueue(&app, JobKind::PromptTool, &params, "Prompt Enhancer".into())
}
