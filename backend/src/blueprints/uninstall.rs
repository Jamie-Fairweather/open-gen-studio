//! Blueprint Uninstall: remove the pack's model files that nothing else needs
//! ([`crate::model_uninstall`] holds the rules).

use crate::ipc::BlueprintsUpdated;
use std::path::PathBuf;
use tauri::AppHandle;
use tauri_specta::Event;

use crate::model_uninstall::{self, Target};

use super::crud::load_manifest;
use super::install::model_rel_path;
use super::types::{ManifestFile, UninstallSummary};

/// The files `manifest` names, as paths under the models folder. Entries that could point
/// outside it (`..`, absolute, drive or UNC paths, alternate data streams) are left out:
/// they are never deleted.
pub(crate) fn uninstall_candidates(manifest: &ManifestFile) -> Vec<PathBuf> {
    manifest
        .models
        .iter()
        .filter_map(|m| model_rel_path(m).ok())
        .collect()
}

/// Remove this blueprint's downloaded model files that no other pack needs.
/// `blueprint_id` is a list id (plain, or `official@<id>`); `load_manifest` checks it.
///
/// # Errors
/// When the pack can't be loaded, or removal is refused (see
/// [`model_uninstall::uninstall`]).
pub fn uninstall_models(app: &AppHandle, blueprint_id: &str) -> Result<UninstallSummary, String> {
    let (_dir, manifest) = load_manifest(app, blueprint_id)?;
    let summary = model_uninstall::uninstall(
        app,
        Target::Blueprint(blueprint_id),
        &manifest.name,
        &uninstall_candidates(&manifest),
    )?;
    let _ = BlueprintsUpdated(blueprint_id.to_string()).emit(app);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blueprints::types::ModelEntry;
    use crate::user_packs::tests::temp_root;
    use std::fs;
    use std::path::Path;

    fn entry(path: &str, filename: &str) -> ModelEntry {
        ModelEntry {
            filename: filename.into(),
            path: path.into(),
            url: String::new(),
            sha256: None,
            gated: false,
            role: "unet".into(),
            acceptance: None,
        }
    }

    fn manifest(models: Vec<ModelEntry>) -> ManifestFile {
        ManifestFile {
            id: "evil".into(),
            name: "evil".into(),
            category: Default::default(),
            description: String::new(),
            runtime: "comfy".into(),
            minimum_vram_gb: None,
            models,
            custom_nodes: vec![],
            flow_type: String::new(),
            arch: "flux".into(),
            sampler: String::new(),
            scheduler: String::new(),
            capabilities: Default::default(),
            defaults: Default::default(),
            license: None,
        }
    }

    #[test]
    fn candidates_are_the_manifest_files_under_the_models_folder() {
        let m = manifest(vec![
            entry("vae", "ae.safetensors"),
            entry("loras/flux/", "x.safetensors"),
        ]);
        assert_eq!(
            uninstall_candidates(&m),
            vec![
                Path::new("vae").join("ae.safetensors"),
                Path::new("loras").join("flux").join("x.safetensors"),
            ]
        );
    }

    #[test]
    fn a_malicious_manifest_path_is_never_a_candidate() {
        // SEC-4: a manifest naming a file outside the library gives nothing to delete.
        let base = temp_root("bp-uninstall-escape");
        let outside = base.join("thesis.docx");
        fs::write(&outside, b"irreplaceable").unwrap();
        let m = manifest(vec![
            entry("..", "thesis.docx"),
            entry(base.to_str().unwrap(), "thesis.docx"),
            entry("C:\\Users\\me\\Documents", "thesis.docx"),
            entry("C:x", "thesis.docx"),
            entry("\\\\server\\share", "thesis.docx"),
            entry("vae", "..\\..\\thesis.docx"),
            entry("vae", "ae.safetensors:stream"),
        ]);
        assert!(uninstall_candidates(&m).is_empty());
        assert!(outside.is_file());
        let _ = fs::remove_dir_all(&base);
    }
}
