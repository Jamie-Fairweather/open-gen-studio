//! In-app updates (`crate::updater`): which channel this copy is on, check, download, install.

use super::util::run_blocking;
use crate::updater::{self, AvailableUpdate, UpdateBlocker, UpdateChannel};
use tauri::AppHandle;

/// Where this copy gets its updates. Only `direct` (a release NSIS install) checks the feed.
#[tauri::command]
#[specta::specta]
pub fn get_update_channel() -> UpdateChannel {
    updater::update_channel()
}

/// What a running GPU job or download means for installing an update now.
#[tauri::command]
#[specta::specta]
pub fn get_update_blocker() -> UpdateBlocker {
    updater::update_blocker()
}

/// Ask the update feed for a newer version; `null` when this is the newest.
#[tauri::command]
#[specta::specta]
pub async fn check_for_update(app: AppHandle) -> Result<Option<AvailableUpdate>, String> {
    updater::check(&app).await
}

/// Download the update the last check found and verify its signature (`updater://progress`).
#[tauri::command]
#[specta::specta]
pub async fn download_update(app: AppHandle) -> Result<(), String> {
    updater::download(&app).await
}

/// Run the downloaded installer and quit; the new version starts when it is done.
#[tauri::command]
#[specta::specta]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    run_blocking(move || updater::install(&app)).await
}
