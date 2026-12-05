use super::util::run_blocking;
use crate::control_models::{self, ControlModelInfo, CustomNodeInfo};
use tauri::AppHandle;

/// The ControlNet, style reference and Select by name models the app can install with one
/// click, each with whether it is installed. Install and Uninstall go through `ensure_download` and
/// `uninstall_catalog_row` with a `control-model` spec.
#[tauri::command]
#[specta::specta]
pub async fn list_control_models(app: AppHandle) -> Result<Vec<ControlModelInfo>, String> {
    run_blocking(move || control_models::list_control_models(&app)).await
}

/// The custom nodes ControlNet and style reference install on first use (the preprocessors,
/// IP-Adapter), each with whether it is on disk. Uninstall goes through
/// `uninstall_catalog_row` with a `custom-node` spec.
#[tauri::command]
#[specta::specta]
pub async fn list_custom_nodes(app: AppHandle) -> Result<Vec<CustomNodeInfo>, String> {
    run_blocking(move || Ok(control_models::list_custom_nodes(&app))).await
}
