use super::util::run_blocking;
use crate::db::Job;
use crate::generate;
use crate::upscale::{self, UpscaleModelInfo, UpscaleRequest};
use tauri::AppHandle;

#[tauri::command]
#[specta::specta]
pub async fn list_upscalers(app: AppHandle) -> Result<Vec<UpscaleModelInfo>, String> {
    run_blocking(move || upscale::list_upscalers(&app)).await
}

/// Whether Ultimate SD Upscale is installed at its pin (with its submodule), not just
/// whether its folder exists.
#[tauri::command]
#[specta::specta]
pub async fn usdu_node_ready(app: AppHandle) -> Result<bool, String> {
    run_blocking(move || Ok(upscale::usdu_at_pin(&app))).await
}

/// Queue an Upscale job for gallery image `id`: enlarge it with `upscale`'s model, and refine
/// it with Ultimate SD Upscale when asked, without generating it again. The result is saved
/// as a new gallery image linked to this one. Refused at once when the image, the model, or
/// (for a refine) the Blueprint that made the image is missing.
#[tauri::command]
#[specta::specta]
pub async fn upscale_gallery_image(
    app: AppHandle,
    id: String,
    upscale: UpscaleRequest,
) -> Result<Job, String> {
    run_blocking(move || generate::queue_upscale(&app, &id, upscale)).await
}
