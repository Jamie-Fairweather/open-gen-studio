use super::raw_body::{RawBody, PACK_ID_HEADER};
use super::util::run_blocking;
use crate::blueprints::UninstallSummary;
use crate::download_manager::{self, DownloadSpec};
use crate::loras::{self, BrokenLoraPack, LoraPack, SaveUserLoraArgs};
use tauri::AppHandle;

#[tauri::command]
#[specta::specta]
pub async fn list_loras(app: AppHandle) -> Result<Vec<LoraPack>, String> {
    run_blocking(move || loras::list_loras(&app)).await
}

/// LoRA pack folders the library leaves out because their manifest can't be used, each
/// with the reason, so the picker can say why a pack is missing.
#[tauri::command]
#[specta::specta]
pub async fn list_broken_loras(app: AppHandle) -> Result<Vec<BrokenLoraPack>, String> {
    run_blocking(move || loras::list_broken_loras(&app)).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_lora(app: AppHandle, id: String) -> Result<LoraPack, String> {
    run_blocking(move || loras::get_lora(&app, &id)).await
}

/// Remove a LoRA variant's downloaded weight file if no other pack needs it.
#[tauri::command]
#[specta::specta]
pub async fn uninstall_lora_variant(
    app: AppHandle,
    id: String,
    arch: crate::recipe::RecipeArch,
) -> Result<UninstallSummary, String> {
    run_blocking(move || download_manager::uninstall(&app, &DownloadSpec::Lora { id, arch })).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_user_lora(app: AppHandle, args: SaveUserLoraArgs) -> Result<LoraPack, String> {
    run_blocking(move || loras::save_user_lora(&app, args)).await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_user_lora(app: AppHandle, id: String) -> Result<UninstallSummary, String> {
    run_blocking(move || loras::delete_user_lora(&app, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn open_user_loras_dir(app: AppHandle) -> Result<String, String> {
    run_blocking(move || loras::open_user_loras_dir(&app)).await
}

/// Write or replace a user LoRA's thumbnail; returns its path. PNG, JPEG or WebP up to
/// 50 MB, judged by the bytes. The image is the raw request body and the pack id the
/// `ogs-pack-id` header: call `setUserLoraThumbnail` in `lib/host`, not this binding.
#[tauri::command]
#[specta::specta]
pub async fn set_user_lora_thumbnail(app: AppHandle, body: RawBody) -> Result<String, String> {
    run_blocking(move || {
        let id = body.header(PACK_ID_HEADER)?;
        loras::set_user_lora_thumbnail(&app, &id, &body.into_image_bytes()?)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn clear_user_lora_thumbnail(app: AppHandle, id: String) -> Result<(), String> {
    run_blocking(move || loras::clear_user_lora_thumbnail(&app, &id)).await
}
