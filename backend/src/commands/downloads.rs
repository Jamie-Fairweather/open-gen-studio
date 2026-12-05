use super::util::run_blocking;
use crate::blueprints::UninstallSummary;
use crate::download_manager::{self, DownloadSnapshot, DownloadSpec, EnsureOpts, EnsureResult};
use crate::providers::{self, CivitaiLoraExpand, ResolvedModelUrl};
use crate::recipe::RecipeArch;
use tauri::AppHandle;

/// Resolve a model page/file URL (Hugging Face, CivitAI, direct) to a download URL + filename.
/// With `arch`, a CivitAI model page resolves to its newest version for that architecture.
#[tauri::command]
#[specta::specta]
pub async fn resolve_model_url(
    url: String,
    arch: Option<RecipeArch>,
) -> Result<ResolvedModelUrl, String> {
    run_blocking(move || providers::resolve_for_arch(&url, arch)).await
}

/// Expand a CivitAI model page into latest download URLs per supported architecture.
/// A link to one version is refused, so it is never swapped for "latest".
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

/// Remove what the Catalog row `spec` installed that nothing else needs: an upscale model
/// (with the file a SUPIR or SeedVR2 model shares, once nothing else needs it), Ultimate SD
/// Upscale, a ControlNet or style reference model, the ControlNet preprocessors or
/// IP-Adapter node, or the Prompt Tools model. Blueprints and LoRAs work too, though their
/// screens have their own commands. Refused for the ComfyUI runtime.
#[tauri::command]
#[specta::specta]
pub async fn uninstall_catalog_row(
    app: AppHandle,
    spec: DownloadSpec,
) -> Result<UninstallSummary, String> {
    run_blocking(move || download_manager::uninstall(&app, &spec)).await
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

/// Remove every finished download (done, failed or cancelled) from Downloads history.
/// Unfinished jobs and installed files are untouched.
#[tauri::command]
#[specta::specta]
pub async fn clear_download_history(app: AppHandle) -> Result<(), String> {
    run_blocking(move || download_manager::clear_history(&app)).await
}
