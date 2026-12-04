use super::util::run_blocking;
use crate::storage::{self, CleanupKind, CleanupResult, StorageReport};
use tauri::AppHandle;

/// Settings > Storage: space by category, what can be freed, and where the app keeps data.
/// Walks the library, so it can take a few seconds on a large one.
#[tauri::command]
#[specta::specta]
pub async fn get_storage_report(app: AppHandle) -> Result<StorageReport, String> {
    run_blocking(move || storage::report(&app)).await
}

/// Free one kind of space from the Storage view.
#[tauri::command]
#[specta::specta]
pub async fn clean_storage(app: AppHandle, kind: CleanupKind) -> Result<CleanupResult, String> {
    run_blocking(move || storage::clean(&app, kind)).await
}
