use super::util::run_blocking;
use crate::upscale::{self, UpscaleModelInfo};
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
