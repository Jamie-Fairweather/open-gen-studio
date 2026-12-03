use super::util::run_blocking;
use crate::download_manager::{self, DownloadSpec, EnsureOpts};
use crate::upscale::{self, UpscaleModelInfo};
use tauri::AppHandle;

#[tauri::command]
#[specta::specta]
pub async fn list_upscalers(app: AppHandle) -> Result<Vec<UpscaleModelInfo>, String> {
    run_blocking(move || upscale::list_upscalers(&app)).await
}

#[tauri::command]
#[specta::specta]
pub async fn usdu_node_ready(app: AppHandle) -> Result<bool, String> {
    run_blocking(move || Ok(upscale::usdu_installed(&app))).await
}

#[tauri::command]
#[specta::specta]
pub async fn supir_node_ready(app: AppHandle) -> Result<bool, String> {
    run_blocking(move || Ok(upscale::supir_installed(&app))).await
}

/// Enqueue upscale weight install via Download Manager.
#[tauri::command]
#[specta::specta]
pub async fn install_upscaler(app: AppHandle, id: String) -> Result<(), String> {
    run_blocking(move || {
        let _ =
            download_manager::ensure(&app, DownloadSpec::Upscale { id }, EnsureOpts::default())?;
        Ok(())
    })
    .await
}

/// Ensure Ultimate SD Upscale is at the app-pinned commit.
#[tauri::command]
#[specta::specta]
pub async fn ensure_usdu_node(app: AppHandle) -> Result<(), String> {
    run_blocking(move || {
        let _ = download_manager::ensure(
            &app,
            DownloadSpec::Upscale { id: "usdu".into() },
            EnsureOpts::default(),
        )?;
        Ok(())
    })
    .await
}

/// Ensure SUPIR custom node is at the app-pinned commit + deps.
#[tauri::command]
#[specta::specta]
pub async fn ensure_supir_node(app: AppHandle) -> Result<(), String> {
    run_blocking(move || {
        let _ = download_manager::ensure(
            &app,
            DownloadSpec::Upscale { id: "supir".into() },
            EnsureOpts::default(),
        )?;
        Ok(())
    })
    .await
}
