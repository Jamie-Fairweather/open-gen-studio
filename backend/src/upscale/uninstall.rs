//! Upscaler Uninstall: an upscale model's weights, and the companion file a SUPIR or
//! SeedVR2 model runs with once nothing else needs it. Model files follow
//! [`crate::model_uninstall`]'s rules (only recorded downloads that no other pack needs,
//! refused while a queued job uses the model, its own download cancelled first).
//!
//! SUPIR and SeedVR2 run on ComfyUI's own nodes, so no custom node goes with them.
//!
//! Ultimate SD Upscale is only a node: its row removes it, refused while a queued job
//! refines with it.

use std::path::PathBuf;
use tauri::AppHandle;
use tauri_specta::Event;

use crate::blueprints::UninstallSummary;
use crate::download_manager::DownloadSpec;
use crate::ipc::UpscaleUpdated;
use crate::model_assets::InstalledModels;
use crate::model_uninstall::{self, Target};

use super::catalog::{catalog_entry, companion, file_ready, rel_path, CatalogEntry, CATALOG};

/// Upscale id (and custom-node pin id) of Ultimate SD Upscale.
pub(crate) const USDU_NODE_ID: &str = "usdu";

/// The files `entry` downloads, under the models folder: its weights and, for a SUPIR or
/// SeedVR2 model, its companion file (kept while another model of its kind, or a Blueprint
/// that lists the same file, needs it).
fn uninstall_candidates(entry: &CatalogEntry) -> Vec<PathBuf> {
    let mut files = vec![rel_path(entry)];
    files.extend(companion(entry.kind).map(|c| c.rel_path()));
    files
}

/// Remove upscale model `id`'s files that nothing else needs.
///
/// # Errors
/// When `id` is not a catalog model, or removal is refused (see
/// [`model_uninstall::uninstall`]).
pub fn uninstall_model(app: &AppHandle, id: &str) -> Result<UninstallSummary, String> {
    let entry = catalog_entry(id)?;
    let summary = model_uninstall::uninstall(
        app,
        Target::Upscale(entry.id),
        entry.name,
        &uninstall_candidates(entry),
    )?;
    let _ = UpscaleUpdated(entry.id.into()).emit(app);
    Ok(summary)
}

/// Remove the Ultimate SD Upscale custom node. Refine and Upscale install it again the next
/// time they use it.
///
/// # Errors
/// While the data folder moves, a queued job refines with it, or its download won't stop
/// (see [`model_uninstall::uninstall_custom_node`]).
pub fn uninstall_usdu(app: &AppHandle) -> Result<UninstallSummary, String> {
    let summary = model_uninstall::uninstall_custom_node(
        app,
        USDU_NODE_ID,
        "Ultimate SD Upscale",
        |spec| matches!(spec, DownloadSpec::Upscale { id } if id == USDU_NODE_ID),
    )?;
    let _ = UpscaleUpdated(USDU_NODE_ID.into()).emit(app);
    Ok(summary)
}

/// Upscale models whose weights are installed, for Settings > Storage: each catalog entry
/// with its weights file under the models folder.
pub(crate) fn installed_models(
    installed: &InstalledModels,
) -> Vec<(&'static CatalogEntry, PathBuf)> {
    CATALOG
        .iter()
        .filter(|e| file_ready(installed, e))
        .map(|e| (e, rel_path(e)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::ModelAsset;
    use crate::user_packs::tests::temp_root;
    use std::fs;
    use std::path::Path;

    /// A models folder holding (and a ledger recording) `entry`'s weights.
    fn with_weights(root: &Path, entries: &[&CatalogEntry]) -> InstalledModels {
        let rows: Vec<ModelAsset> = entries
            .iter()
            .map(|e| {
                let rel = rel_path(e);
                let dest = root.join(&rel);
                fs::create_dir_all(dest.parent().unwrap()).unwrap();
                fs::write(&dest, b"weights").unwrap();
                ModelAsset {
                    rel_path: crate::db::asset_key(rel.to_str().unwrap()).unwrap(),
                    url: e.url.into(),
                    size: 7,
                    sha256: None,
                    completed_at: 1,
                }
            })
            .collect();
        InstalledModels::new(root.to_path_buf(), rows)
    }

    #[test]
    fn a_model_uninstalls_its_weights_and_its_shared_companion() {
        let supir = catalog_entry("supir-v0q").unwrap();
        assert_eq!(
            uninstall_candidates(supir),
            vec![
                Path::new("model_patches").join("SUPIR-v0Q_fp16.safetensors"),
                Path::new("checkpoints").join("RealVisXL_V5.0_fp16.safetensors"),
            ]
        );
        let seedvr2 = catalog_entry("seedvr2-7b").unwrap();
        assert_eq!(
            uninstall_candidates(seedvr2),
            vec![
                Path::new("diffusion_models").join("seedvr2_7b_int8_convrot.safetensors"),
                Path::new("vae").join("seedvr2_ema_vae_fp16.safetensors"),
            ]
        );
        let sr = catalog_entry("4x-ultrasharp").unwrap();
        assert_eq!(
            uninstall_candidates(sr),
            vec![Path::new("upscale_models").join("4x-UltraSharp.pth")]
        );
    }

    #[test]
    fn storage_lists_only_upscalers_whose_weights_are_installed() {
        let root = temp_root("upscale-installed");
        let sr = catalog_entry("4x-ultrasharp").unwrap();
        let installed = with_weights(&root, &[sr]);
        // A file the ledger never recorded is not the app's to uninstall.
        let unrecorded = catalog_entry("realesrgan-x2plus").unwrap();
        let dest = root.join(rel_path(unrecorded));
        fs::write(dest, b"placed by hand, downloadable").unwrap();

        let listed: Vec<&str> = installed_models(&installed)
            .iter()
            .map(|(e, _)| e.id)
            .collect();
        assert_eq!(listed, vec!["4x-ultrasharp"]);
        let _ = fs::remove_dir_all(&root);
    }
}
