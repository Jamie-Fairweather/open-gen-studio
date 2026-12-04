//! Upscaler Uninstall: an upscale model's weights, and the SUPIR custom node once nothing
//! needs it. Model files follow [`crate::model_uninstall`]'s rules (only recorded downloads
//! that no other pack needs, refused while a queued job uses the model, its own download
//! cancelled first).
//!
//! The SUPIR node is installed by each SUPIR model's job, so uninstalling the last SUPIR
//! model takes the node too. The node's own row removes a node that is left over (a SUPIR
//! install cancelled after its node step). Either way the node stays while a SUPIR model is
//! installed or still downloading.
//!
//! Ultimate SD Upscale is only a node: its row removes it, refused while a queued job
//! refines with it.

use std::path::PathBuf;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::blueprints::UninstallSummary;
use crate::commands::AppState;
use crate::db::Job;
use crate::download_manager::{self, DownloadSpec};
use crate::ipc::UpscaleUpdated;
use crate::model_assets::InstalledModels;
use crate::model_uninstall::{self, Target, DOWNLOAD_STOP_WAIT};
use crate::relocating;

use super::catalog::{catalog_entry, file_ready, rel_path, sdxl_rel_path, CatalogEntry, CATALOG};
use super::nodes;
use super::types::UpscaleKind;

/// Upscale id (and custom-node pin id) of the SUPIR node on its own.
pub(crate) const SUPIR_NODE_ID: &str = "supir";
/// Upscale id (and custom-node pin id) of Ultimate SD Upscale.
pub(crate) const USDU_NODE_ID: &str = "usdu";

/// The files `entry` downloads, under the models folder: its weights and, for a SUPIR
/// model, the companion SDXL checkpoint (kept while the other SUPIR model or an SDXL
/// Blueprint needs it).
fn uninstall_candidates(entry: &CatalogEntry) -> Vec<PathBuf> {
    let mut files = vec![rel_path(entry)];
    if entry.kind == UpscaleKind::Supir {
        files.push(sdxl_rel_path());
    }
    files
}

/// Remove upscale model `id`'s files that nothing else needs. For a SUPIR model, the SUPIR
/// node goes too when no other SUPIR model is left.
///
/// # Errors
/// When `id` is not a catalog model, or removal is refused (see
/// [`model_uninstall::uninstall`]).
pub fn uninstall_model(app: &AppHandle, id: &str) -> Result<UninstallSummary, String> {
    let entry = catalog_entry(id)?;
    let mut summary = model_uninstall::uninstall(
        app,
        Target::Upscale(entry.id),
        entry.name,
        &uninstall_candidates(entry),
    )?;
    if entry.kind == UpscaleKind::Supir && supir_node_needed_by(app)?.is_none() {
        nodes::remove_managed_node(app, SUPIR_NODE_ID, &mut summary);
    }
    let _ = UpscaleUpdated(entry.id.into()).emit(app);
    Ok(summary)
}

/// Remove the SUPIR custom node (its Python packages stay in ComfyUI's Python).
///
/// # Errors
/// While the data folder moves, a queued job upscales with SUPIR, the node's download
/// won't stop, or a SUPIR model is installed or downloading (it needs the node).
pub fn uninstall_supir_node(app: &AppHandle) -> Result<UninstallSummary, String> {
    relocating::ensure_not_relocating()?;
    model_uninstall::refuse_if_queued_jobs(app, "SUPIR", job_uses_supir)?;
    download_manager::cancel_matching(app, is_supir_node_download, DOWNLOAD_STOP_WAIT)
        .map_err(|e| format!("Can't remove SUPIR yet. {e}"))?;
    if let Some(name) = supir_node_needed_by(app)? {
        return Err(format!(
            "{name} needs the SUPIR node. Uninstall {name} first."
        ));
    }
    let mut summary = UninstallSummary::default();
    nodes::remove_managed_node(app, SUPIR_NODE_ID, &mut summary);
    let _ = UpscaleUpdated(SUPIR_NODE_ID.into()).emit(app);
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

/// Whether the GPU job `job` upscales with a SUPIR model (and so runs the SUPIR node).
fn job_uses_supir(job: &Job) -> bool {
    model_uninstall::job_custom_nodes(job).contains(&SUPIR_NODE_ID)
}

/// Whether a download of `spec` is the SUPIR node's own.
fn is_supir_node_download(spec: &DownloadSpec) -> bool {
    matches!(spec, DownloadSpec::Upscale { id } if id == SUPIR_NODE_ID)
}

/// What still needs the SUPIR node in the open library, by name; `None` when nothing does.
fn supir_node_needed_by(app: &AppHandle) -> Result<Option<&'static str>, String> {
    let installed = InstalledModels::load(app)?;
    let unfinished = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        download_manager::unfinished_specs(&db)?
    };
    Ok(supir_needed_by(&installed, &unfinished))
}

/// What needs the SUPIR node, by name: a SUPIR model whose weights are `installed`, or an
/// `unfinished` download that installs SUPIR (a SUPIR model, or the node itself, which an
/// uninstall must not race). `None` when nothing does.
fn supir_needed_by(
    installed: &InstalledModels,
    unfinished: &[DownloadSpec],
) -> Option<&'static str> {
    if let Some(entry) = supir_models().find(|e| file_ready(installed, e)) {
        return Some(entry.name);
    }
    unfinished.iter().find_map(|spec| match spec {
        DownloadSpec::Upscale { id } if id == SUPIR_NODE_ID => Some("SUPIR"),
        DownloadSpec::Upscale { id } => supir_models().find(|e| e.id == id).map(|e| e.name),
        _ => None,
    })
}

/// The SUPIR models in the catalog.
fn supir_models() -> impl Iterator<Item = &'static CatalogEntry> {
    CATALOG.iter().filter(|e| e.kind == UpscaleKind::Supir)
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

/// True when the SUPIR node is on disk with no SUPIR model installed: a left-over node that
/// Settings > Storage offers to remove (`node_present` says whether its folder is there).
pub(crate) fn supir_node_left_over(installed: &InstalledModels, node_present: bool) -> bool {
    node_present && supir_models().all(|e| !file_ready(installed, e))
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

    fn upscale(id: &str) -> DownloadSpec {
        DownloadSpec::Upscale { id: id.into() }
    }

    #[test]
    fn a_supir_model_uninstalls_its_weights_and_the_shared_sdxl() {
        let supir = catalog_entry("supir-v0q").unwrap();
        assert_eq!(
            uninstall_candidates(supir),
            vec![
                Path::new("checkpoints").join("SUPIR-v0Q_fp16.safetensors"),
                Path::new("checkpoints").join("sd_xl_base_1.0.safetensors"),
            ]
        );
        let sr = catalog_entry("4x-ultrasharp").unwrap();
        assert_eq!(
            uninstall_candidates(sr),
            vec![Path::new("upscale_models").join("4x-UltraSharp.pth")]
        );
    }

    #[test]
    fn the_supir_node_stays_while_a_supir_model_is_installed_or_downloading() {
        let root = temp_root("upscale-supir-node");
        let v0q = catalog_entry("supir-v0q").unwrap();
        let v0f = catalog_entry("supir-v0f").unwrap();
        let sr = catalog_entry("4x-ultrasharp").unwrap();

        // Only a plain upscaler: nothing needs the node.
        let installed = with_weights(&root, &[sr]);
        assert_eq!(supir_needed_by(&installed, &[]), None);
        assert_eq!(supir_needed_by(&installed, &[upscale("usdu")]), None);
        assert!(supir_node_left_over(&installed, true));
        assert!(!supir_node_left_over(&installed, false));

        // The other SUPIR model's download still installs (and so needs) the node.
        assert_eq!(
            supir_needed_by(&installed, &[upscale("supir-v0f")]),
            Some("SUPIR v0F")
        );
        // So does the node's own install, which an uninstall must not race.
        assert_eq!(
            supir_needed_by(&installed, &[upscale("supir")]),
            Some("SUPIR")
        );

        // An installed SUPIR model needs it, and it is no left-over then.
        let installed = with_weights(&root, &[sr, v0q]);
        assert_eq!(supir_needed_by(&installed, &[]), Some("SUPIR v0Q"));
        assert!(!supir_node_left_over(&installed, true));
        let installed = with_weights(&root, &[v0f]);
        assert_eq!(supir_needed_by(&installed, &[]), Some("SUPIR v0F"));
        let _ = fs::remove_dir_all(&root);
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

    #[test]
    fn only_supir_jobs_and_the_nodes_own_download_count_for_the_node() {
        use crate::gpu_jobs::JobKind::{Generate, PromptTools, Upscale};
        let job = |kind, params: &str| Job {
            id: "j".into(),
            status: crate::db::JobStatus::Queued,
            kind,
            params_json: params.into(),
            error: None,
            created_at: 0,
            updated_at: 0,
        };
        assert!(job_uses_supir(&job(
            Upscale,
            r#"{"sourceId":"g","upscale":{"modelId":"supir-v0f"}}"#
        )));
        assert!(job_uses_supir(&job(
            Generate,
            r#"{"values":{"upscale":{"modelId":"supir-v0q"}}}"#
        )));
        assert!(!job_uses_supir(&job(
            Generate,
            r#"{"values":{"upscale":{"modelId":"4x-ultrasharp"}}}"#
        )));
        assert!(!job_uses_supir(&job(Generate, r#"{"values":{}}"#)));
        assert!(!job_uses_supir(&job(PromptTools, "{}")));

        assert!(is_supir_node_download(&upscale("supir")));
        assert!(!is_supir_node_download(&upscale("supir-v0q")));
        assert!(!is_supir_node_download(&upscale("usdu")));
    }
}
