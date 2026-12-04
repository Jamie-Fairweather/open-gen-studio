//! Shared-safe blueprint weight uninstall.
//! Deletes model files only when no other *installed* blueprint still lists them.

use crate::ipc::BlueprintsUpdated;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use tauri_specta::Event;

use crate::model_assets::{self, InstalledModels};
use crate::safe_path;

use super::crud::load_manifest;
use super::install::model_is_ready;
use super::list::list_blueprints;
use super::types::{ManifestFile, UninstallSummary};

pub(crate) fn file_key(path: &str, filename: &str) -> String {
    let path = path.trim().trim_matches(|c| c == '/' || c == '\\');
    format!("{path}/{filename}")
}

/// Delete candidate weight files that are not in `protected`. Also returns the deleted
/// files' paths under `models_root`, so the caller can drop them from the install ledger
/// ([`model_assets::forget`]).
pub(crate) fn gc_model_files(
    models_root: &Path,
    candidates: impl IntoIterator<Item = (String, String)>,
    protected: &HashSet<String>,
) -> Result<(UninstallSummary, Vec<PathBuf>), String> {
    let mut removed = 0u32;
    let mut kept = 0u32;
    let mut removed_paths = Vec::new();
    let mut seen = HashSet::new();
    for (path, filename) in candidates {
        let key = file_key(&path, &filename);
        if !seen.insert(key.clone()) {
            continue;
        }
        // Never delete outside the library: skip entries that could leave it, directly
        // or through a link inside it.
        let Ok((rel, dest)) = safe_path::model_file(&path, &filename).and_then(|rel| {
            let dest = safe_path::contained_join(models_root, &rel)?;
            Ok((rel, dest))
        }) else {
            continue;
        };
        if !dest.is_file() {
            continue;
        }
        if protected.contains(&key) {
            kept += 1;
            continue;
        }
        fs::remove_file(&dest).map_err(|e| format!("failed to remove {}: {e}", dest.display()))?;
        removed += 1;
        removed_paths.push(rel);
    }
    Ok((UninstallSummary { removed, kept }, removed_paths))
}

fn model_candidates(manifest: &ManifestFile) -> Vec<(String, String)> {
    manifest
        .models
        .iter()
        .map(|m| (m.path.clone(), m.filename.clone()))
        .collect()
}

fn protect_keys_for_installed(
    installed: &InstalledModels,
    exclude_id: &str,
    packs: &[(String, ManifestFile)],
) -> HashSet<String> {
    let mut protected = HashSet::new();
    for (id, manifest) in packs {
        if id == exclude_id {
            continue;
        }
        let model_count = manifest.models.len() as u32;
        let models_ready = manifest
            .models
            .iter()
            .filter(|m| model_is_ready(m, installed))
            .count() as u32;
        // Match frontend `isInstalled`: empty model list counts as installed.
        if model_count == 0 || models_ready >= model_count {
            for m in &manifest.models {
                protected.insert(file_key(&m.path, &m.filename));
            }
        }
    }
    protected
}

/// Remove this blueprint's weight files that are unused by other installed blueprints.
/// `blueprint_id` is a list id (plain, or `official@<id>`); `load_manifest` checks it.
pub fn uninstall_models(app: &AppHandle, blueprint_id: &str) -> Result<UninstallSummary, String> {
    let (_dir, target) = load_manifest(app, blueprint_id)?;
    let installed = InstalledModels::load(app)?;

    let listed = list_blueprints(app, false)?;
    let mut packs: Vec<(String, ManifestFile)> = Vec::new();
    for bp in listed {
        if bp.id == blueprint_id {
            continue;
        }
        if let Ok((_, m)) = load_manifest(app, &bp.id) {
            packs.push((bp.id, m));
        }
    }

    let protected = protect_keys_for_installed(&installed, blueprint_id, &packs);
    let (summary, removed) =
        gc_model_files(installed.root(), model_candidates(&target), &protected)?;
    model_assets::forget(app, &removed);
    let _ = BlueprintsUpdated(blueprint_id.to_string()).emit(app);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blueprints::types::ModelEntry;
    use std::io::Write;

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut f = fs::File::create(path).unwrap();
        f.write_all(b"x").unwrap();
    }

    fn entry(path: &str, filename: &str) -> ModelEntry {
        ModelEntry {
            filename: filename.into(),
            path: path.into(),
            url: String::new(),
            sha256: None,
            gated: false,
            role: "unet".into(),
        }
    }

    fn manifest(id: &str, models: Vec<ModelEntry>) -> ManifestFile {
        ManifestFile {
            id: id.into(),
            name: id.into(),
            category: "test".into(),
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
        }
    }

    #[test]
    fn gc_keeps_shared_file_when_protected() {
        let root = std::env::temp_dir().join(format!("oga-bp-gc-keep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let shared = root.join("vae").join("ae.safetensors");
        let unique = root.join("unet").join("a.safetensors");
        touch(&shared);
        touch(&unique);

        let mut protected = HashSet::new();
        protected.insert(file_key("vae", "ae.safetensors"));

        let (summary, removed) = gc_model_files(
            &root,
            vec![
                ("vae".into(), "ae.safetensors".into()),
                ("unet".into(), "a.safetensors".into()),
            ],
            &protected,
        )
        .unwrap();

        assert_eq!(summary.removed, 1);
        assert_eq!(summary.kept, 1);
        // Only the deleted file is handed back, to be dropped from the install ledger.
        assert_eq!(removed, vec![Path::new("unet").join("a.safetensors")]);
        assert!(shared.is_file());
        assert!(!unique.is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn protect_only_installed_packs() {
        let root = std::env::temp_dir().join(format!("oga-bp-protect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("vae")).unwrap();
        touch(&root.join("vae").join("ae.safetensors"));
        touch(&root.join("unet").join("b.safetensors")); // B fully present
                                                         // A is missing its unet → not installed

        let a = manifest(
            "a",
            vec![
                entry("vae", "ae.safetensors"),
                entry("unet", "a.safetensors"),
            ],
        );
        let b = manifest(
            "b",
            vec![
                entry("vae", "ae.safetensors"),
                entry("unet", "b.safetensors"),
            ],
        );

        // Uninstalling a fictional pack C; only B is installed → ae protected.
        let packs = vec![("a".into(), a), ("b".into(), b)];
        let protected = protect_keys_for_installed(&InstalledModels::empty(&root), "c", &packs);
        assert!(protected.contains(&file_key("vae", "ae.safetensors")));
        assert!(protected.contains(&file_key("unet", "b.safetensors")));
        assert!(!protected.contains(&file_key("unet", "a.safetensors")));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gc_removes_all_when_nothing_protects() {
        let root = std::env::temp_dir().join(format!("oga-bp-gc-all-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let f = root.join("unet").join("solo.safetensors");
        touch(&f);
        let (summary, _) = gc_model_files(
            &root,
            vec![("unet".into(), "solo.safetensors".into())],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(summary.removed, 1);
        assert_eq!(summary.kept, 0);
        assert!(!f.is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gc_never_deletes_outside_the_models_folder() {
        let base = crate::user_packs::tests::temp_root("bp-gc-escape");
        let root = base.join("models");
        let outside = base.join("outside.safetensors");
        touch(&outside);
        fs::create_dir_all(&root).unwrap();
        let (summary, _) = gc_model_files(
            &root,
            vec![
                ("..".into(), "outside.safetensors".into()),
                (
                    base.to_string_lossy().into_owned(),
                    "outside.safetensors".into(),
                ),
                ("C:x".into(), "outside.safetensors".into()),
                ("unet".into(), "a:b".into()),
            ],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(summary.removed, 0);
        assert!(outside.is_file());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn gc_does_not_delete_through_a_junction() {
        let base = crate::user_packs::tests::temp_root("bp-gc-junction");
        let (root, elsewhere) = (base.join("models"), base.join("elsewhere"));
        let target = elsewhere.join("ae.safetensors");
        touch(&target);
        fs::create_dir_all(&root).unwrap();
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(root.join("vae"))
            .arg(&elsewhere)
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "mklink /J failed");

        let (summary, _) = gc_model_files(
            &root,
            vec![("vae".into(), "ae.safetensors".into())],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(summary.removed, 0);
        assert!(target.is_file());
        let _ = fs::remove_dir(root.join("vae"));
        let _ = fs::remove_dir_all(&base);
    }
}
