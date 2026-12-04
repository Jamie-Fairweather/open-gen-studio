use super::util::run_blocking;
use crate::blueprints::{
    self, Blueprint, BlueprintDetail, ModelEntry, ModelFileEntry, RecipeCapabilities,
    UninstallSummary,
};
use crate::download_manager::{self, DownloadSpec, EnsureOpts};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::AppHandle;

#[tauri::command]
#[specta::specta]
pub async fn list_official_blueprints(app: AppHandle) -> Result<Vec<Blueprint>, String> {
    list_blueprints(app).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_blueprints(app: AppHandle) -> Result<Vec<Blueprint>, String> {
    run_blocking(move || {
        // Instant: manifests + local sizes (+ cached remote sizes). Network probe is async.
        let list = blueprints::list_blueprints(&app, false)?;
        blueprints::enqueue_size_probe(&app);
        Ok(list)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_official_blueprint(app: AppHandle, id: String) -> Result<BlueprintDetail, String> {
    run_blocking(move || blueprints::get_detail(&app, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_blueprint(app: AppHandle, id: String) -> Result<BlueprintDetail, String> {
    run_blocking(move || blueprints::get_detail(&app, &id)).await
}

#[derive(Debug, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveUserBlueprintArgs {
    pub id: String,
    pub name: String,
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub runtime: String,
    #[serde(default)]
    pub models: Vec<ModelEntry>,
    #[serde(default)]
    pub flow_type: String,
    pub arch: crate::recipe::RecipeArch,
    #[serde(default)]
    pub sampler: String,
    #[serde(default)]
    pub scheduler: String,
    #[serde(default)]
    pub capabilities: RecipeCapabilities,
    #[serde(default)]
    #[specta(type = specta_typescript::Any)]
    pub defaults: serde_json::Map<String, Value>,
    /// True when saving a new blueprint: the save is refused if the id is already
    /// used (ignoring case) instead of overwriting that pack. False when editing.
    pub create_new: bool,
}

#[tauri::command]
#[specta::specta]
pub async fn save_user_blueprint(
    app: AppHandle,
    args: SaveUserBlueprintArgs,
) -> Result<String, String> {
    run_blocking(move || {
        let dir = blueprints::save_user_blueprint(
            &app,
            &args.id,
            &args.name,
            &args.category,
            &args.description,
            &args.runtime,
            args.models,
            &args.flow_type,
            args.arch.as_str(),
            &args.sampler,
            &args.scheduler,
            args.capabilities,
            args.defaults,
            args.create_new,
        )?;
        Ok(dir.display().to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_user_blueprint(app: AppHandle, id: String) -> Result<(), String> {
    run_blocking(move || blueprints::delete_user_blueprint(&app, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn open_user_blueprints_dir(app: AppHandle) -> Result<String, String> {
    run_blocking(move || blueprints::open_user_blueprints_dir(&app)).await
}

#[tauri::command]
#[specta::specta]
pub async fn set_user_blueprint_thumbnail(
    app: AppHandle,
    id: String,
    bytes: Vec<u8>,
    ext: String,
) -> Result<String, String> {
    run_blocking(move || blueprints::set_user_blueprint_thumbnail(&app, &id, bytes, &ext)).await
}

#[tauri::command]
#[specta::specta]
pub async fn clear_user_blueprint_thumbnail(app: AppHandle, id: String) -> Result<(), String> {
    run_blocking(move || blueprints::clear_user_blueprint_thumbnail(&app, &id)).await
}

/// Enqueue blueprint install via Download Manager (soft / non-blocking).
#[tauri::command]
#[specta::specta]
pub async fn install_official_blueprint(app: AppHandle, id: String) -> Result<(), String> {
    run_blocking(move || {
        let _ =
            download_manager::ensure(&app, DownloadSpec::Blueprint { id }, EnsureOpts::default())?;
        Ok(())
    })
    .await
}

/// Remove weight files for a blueprint that are unused by other installed packs.
#[tauri::command]
#[specta::specta]
pub async fn uninstall_blueprint(app: AppHandle, id: String) -> Result<UninstallSummary, String> {
    run_blocking(move || blueprints::uninstall_models(&app, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_blueprint_install(app: AppHandle) -> Result<(), String> {
    run_blocking(move || cancel_active_install(&app)).await
}

/// Cancel the download-manager job that is running now, if any. Blueprint installs only run
/// as download jobs, so with no active job there is nothing to stop.
fn cancel_active_install(app: &AppHandle) -> Result<(), String> {
    match download_manager::snapshot(app)?.active {
        Some(active) => download_manager::cancel_job(app, &active.id),
        None => Ok(()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn list_model_files(app: AppHandle) -> Result<Vec<ModelFileEntry>, String> {
    run_blocking(move || blueprints::list_model_files(&app)).await
}

#[tauri::command]
#[specta::specta]
pub async fn open_models_dir(app: AppHandle) -> Result<String, String> {
    run_blocking(move || blueprints::open_models_dir(&app)).await
}
