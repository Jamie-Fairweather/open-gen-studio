use super::util::run_blocking;
use crate::download_manager::{self, DownloadSnapshot, DownloadSpec, EnsureOpts, EnsureResult};
use crate::providers::{self, CivitaiLoraExpand, ResolvedModelUrl};
use tauri::AppHandle;

/// Resolve a model page/file URL (Hugging Face, CivitAI, direct) to a download URL + filename.
#[tauri::command]
#[specta::specta]
pub async fn resolve_model_url(url: String) -> Result<ResolvedModelUrl, String> {
    run_blocking(move || providers::resolve(&url)).await
}

/// Expand a CivitAI model URL into latest download URLs per supported architecture.
#[tauri::command]
#[specta::specta]
pub async fn expand_civitai_lora_url(url: String) -> Result<CivitaiLoraExpand, String> {
    run_blocking(move || providers::expand_lora_url(&url)).await
}

#[tauri::command]
#[specta::specta]
pub async fn ensure_download(
    app: AppHandle,
    spec: DownloadSpec,
    opts: Option<EnsureOpts>,
) -> Result<EnsureResult, String> {
    run_blocking(move || download_manager::ensure(&app, spec, opts.unwrap_or_default())).await
}

#[tauri::command]
#[specta::specta]
pub fn list_downloads(app: AppHandle) -> Result<DownloadSnapshot, String> {
    download_manager::snapshot(&app)
}

#[tauri::command]
#[specta::specta]
pub fn pause_download(app: AppHandle, job_id: String) -> Result<(), String> {
    download_manager::pause_job(&app, &job_id)
}

#[tauri::command]
#[specta::specta]
pub fn resume_download(app: AppHandle, job_id: String) -> Result<(), String> {
    download_manager::resume_job(&app, &job_id)
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_download(app: AppHandle, job_id: String) -> Result<(), String> {
    run_blocking(move || download_manager::cancel_job(&app, &job_id)).await
}
