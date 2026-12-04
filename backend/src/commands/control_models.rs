use super::util::run_blocking;
use crate::control_models::{self, ControlModelInfo};
use tauri::AppHandle;

/// The ControlNet and style reference models the app can install with one click, each with
/// whether it is installed. Install and Uninstall go through `ensure_download` and
/// `uninstall_catalog_row` with a `control-model` spec.
#[tauri::command]
#[specta::specta]
pub async fn list_control_models(app: AppHandle) -> Result<Vec<ControlModelInfo>, String> {
    run_blocking(move || control_models::list_control_models(&app)).await
}
