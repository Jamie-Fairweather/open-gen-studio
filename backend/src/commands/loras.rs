use super::util::run_blocking;
use crate::blueprints::UninstallSummary;
use crate::download_manager::{self, DownloadSpec, EnsureOpts};
use crate::loras::{self, LoraPack, SaveUserLoraArgs};
use tauri::AppHandle;

#[tauri::command]
#[specta::specta]
pub async fn list_loras(app: AppHandle) -> Result<Vec<LoraPack>, String> {
    run_blocking(move || loras::list_loras(&app)).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_lora(app: AppHandle, id: String) -> Result<LoraPack, String> {
    run_blocking(move || loras::get_lora(&app, &id)).await
}

/// Enqueue LoRA variant install via Download Manager.
#[tauri::command]
#[specta::specta]
pub async fn install_lora_variant(
    app: AppHandle,
    id: String,
    arch: crate::recipe::RecipeArch,
) -> Result<(), String> {
    run_blocking(move || {
        let _ =
            download_manager::ensure(&app, DownloadSpec::Lora { id, arch }, EnsureOpts::default())?;
        Ok(())
    })
    .await
}

/// Remove a LoRA variant weight file if unused by other ready variants.
#[tauri::command]
#[specta::specta]
pub async fn uninstall_lora_variant(
    app: AppHandle,
    id: String,
    arch: crate::recipe::RecipeArch,
) -> Result<UninstallSummary, String> {
    run_blocking(move || loras::uninstall_variant(&app, &id, arch.as_str())).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_user_lora(app: AppHandle, args: SaveUserLoraArgs) -> Result<LoraPack, String> {
    run_blocking(move || loras::save_user_lora(&app, args)).await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_user_lora(app: AppHandle, id: String) -> Result<(), String> {
    run_blocking(move || loras::delete_user_lora(&app, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn open_user_loras_dir(app: AppHandle) -> Result<String, String> {
    run_blocking(move || loras::open_user_loras_dir(&app)).await
}

#[tauri::command]
#[specta::specta]
pub async fn set_user_lora_thumbnail(
    app: AppHandle,
    id: String,
    bytes: Vec<u8>,
    ext: String,
) -> Result<String, String> {
    run_blocking(move || loras::set_user_lora_thumbnail(&app, &id, bytes, &ext)).await
}

#[tauri::command]
#[specta::specta]
pub async fn clear_user_lora_thumbnail(app: AppHandle, id: String) -> Result<(), String> {
    run_blocking(move || loras::clear_user_lora_thumbnail(&app, &id)).await
}
