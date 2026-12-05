//! Moves SUPIR weights an older version downloaded into `models/checkpoints/` (where the
//! old SUPIR custom node read them) to `models/model_patches/`, where ComfyUI's own
//! `ModelPatchLoader` reads them, so nobody downloads the 2.66 GB again.
//!
//! A rename inside the models folder, and the install ledger row follows the file. Only
//! files the ledger recorded as the app's download move: a copy the user placed by hand
//! stays where it is. Safe to run at every launch: once moved there is nothing left to do.

use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

use crate::comfy;
use crate::commands::AppState;
use crate::db::{self, Db, ModelAsset};
use crate::model_assets::{file_identity, KnownFile};

use super::catalog::{rel_path, CATALOG};
use super::types::UpscaleKind;

/// Where versions that ran SUPIR through its custom node put its weights.
const OLD_SUPIR_DIR: &str = "checkpoints";

/// Move SUPIR weights from where older versions put them. Run at launch, before anything
/// lists the catalog, and after a library is reopened; a failure (a file held open) is
/// logged and tried again next time.
pub(crate) fn move_old_supir_weights(app: &AppHandle) {
    if let Err(e) = try_move(app) {
        log::warn!("SUPIR weights move: {e}");
    }
}

fn try_move(app: &AppHandle) -> Result<(), String> {
    let root = comfy::models_dir(app)?;
    let state = app.state::<AppState>();
    let rows = state
        .db
        .lock()
        .map_err(|e| e.to_string())?
        .list_model_assets()?;
    // File work first, without the library lock.
    let moved = move_files(&root, &rows);
    if moved.is_empty() {
        return Ok(());
    }
    let db = state.db.lock().map_err(|e| e.to_string())?;
    record_moves(&db, &moved)?;
    log::info!("moved {} SUPIR file(s) to model_patches", moved.len());
    Ok(())
}

/// One SUPIR file's ledger change: the key it had, and its row under the new path.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Moved {
    old_key: String,
    row: ModelAsset,
}

/// Each SUPIR download where older versions put it, for the install ledger's one-time
/// back-fill (`model_assets::backfill_once`, which runs just before the move). A library
/// from before the ledger then records them there, so they move instead of SUPIR
/// downloading again.
pub(crate) fn old_supir_files() -> Vec<KnownFile> {
    CATALOG
        .iter()
        .filter(|e| e.kind == UpscaleKind::Supir)
        .map(|e| KnownFile {
            rel: Path::new(OLD_SUPIR_DIR).join(e.filename),
            url: e.url.into(),
        })
        .collect()
}

/// Each SUPIR catalog file: where older versions put it, and where it goes now.
fn supir_paths() -> impl Iterator<Item = (PathBuf, PathBuf)> {
    CATALOG
        .iter()
        .filter(|e| e.kind == UpscaleKind::Supir)
        .map(|e| (Path::new(OLD_SUPIR_DIR).join(e.filename), rel_path(e)))
}

/// Move each recorded SUPIR download under `root` (the models folder) from its old place
/// to its new one, and return the ledger changes for the files now there. A row whose
/// file another library already moved is re-keyed too. Nothing is overwritten: when a file
/// already sits at the new path and is not the recorded download, the old one stays.
fn move_files(root: &Path, rows: &[ModelAsset]) -> Vec<Moved> {
    let mut moved = Vec::new();
    for (old_rel, new_rel) in supir_paths() {
        let Some(old_id) = file_identity(&old_rel) else {
            continue;
        };
        let Some(row) = rows
            .iter()
            .find(|r| file_identity(Path::new(&r.rel_path)).as_deref() == Some(&old_id))
        else {
            continue;
        };
        let (old, new) = (root.join(&old_rel), root.join(&new_rel));
        let is_download =
            |path: &Path| fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == row.size);
        if !new.exists() && is_download(&old) {
            let renamed = new
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::rename(&old, &new));
            if let Err(e) = renamed {
                log::warn!("could not move {} to {}: {e}", old.display(), new.display());
                continue;
            }
        }
        if !is_download(&new) {
            continue;
        }
        let Some(new_key) = new_rel.to_str().and_then(|rel| db::asset_key(rel).ok()) else {
            continue;
        };
        moved.push(Moved {
            old_key: row.rel_path.clone(),
            row: ModelAsset {
                rel_path: new_key,
                ..row.clone()
            },
        });
    }
    moved
}

/// Point the ledger at the moved files: each new row in, each old key out.
fn record_moves(db: &Db, moved: &[Moved]) -> Result<(), String> {
    for m in moved {
        db.record_model_asset(&m.row)?;
        db.delete_model_assets(std::slice::from_ref(&m.old_key))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::temp_db;
    use crate::model_assets::InstalledModels;
    use crate::user_packs::tests::temp_root;

    const V0Q: &str = "SUPIR-v0Q_fp16.safetensors";
    const V0F: &str = "SUPIR-v0F_fp16.safetensors";

    fn put(root: &Path, rel: &str, bytes: &[u8]) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn row(rel: &str, size: u64) -> ModelAsset {
        ModelAsset {
            rel_path: rel.into(),
            url: "https://huggingface.co/Kijai/SUPIR_pruned/resolve/c/x".into(),
            size,
            sha256: Some("ab".into()),
            completed_at: 42,
        }
    }

    #[test]
    fn recorded_supir_weights_move_to_model_patches_with_their_ledger_row() {
        let root = temp_root("supir-move");
        let t = temp_db();
        put(&root, &format!("checkpoints/{V0Q}"), b"weights");
        put(
            &root,
            "checkpoints/RealVisXL_V5.0_fp16.safetensors",
            b"sdxl",
        );
        let rows = vec![
            row(&format!("checkpoints/{V0Q}"), 7),
            row("checkpoints/RealVisXL_V5.0_fp16.safetensors", 4),
        ];
        for r in &rows {
            t.db.record_model_asset(r).unwrap();
        }

        let moved = move_files(&root, &rows);
        assert_eq!(moved.len(), 1);
        assert!(!root.join("checkpoints").join(V0Q).exists());
        assert_eq!(
            fs::read(root.join("model_patches").join(V0Q)).unwrap(),
            b"weights"
        );
        assert!(
            root.join("checkpoints/RealVisXL_V5.0_fp16.safetensors")
                .is_file(),
            "only SUPIR weights move"
        );

        record_moves(&t.db, &moved).unwrap();
        let after = t.db.list_model_assets().unwrap();
        let keys: Vec<&str> = after.iter().map(|r| r.rel_path.as_str()).collect();
        assert_eq!(
            keys,
            [
                "checkpoints/RealVisXL_V5.0_fp16.safetensors",
                &format!("model_patches/{V0Q}")
            ]
        );
        // The row keeps what the download recorded.
        let moved_row = &after[1];
        assert_eq!(
            (
                moved_row.size,
                moved_row.sha256.as_deref(),
                moved_row.completed_at
            ),
            (7, Some("ab"), 42)
        );
        // And the catalog reads it as installed, with no new download.
        let entry = super::super::catalog::catalog_entry("supir-v0q").unwrap();
        let installed = InstalledModels::new(root.clone(), after);
        assert!(super::super::catalog::file_ready(&installed, entry));

        // Run again: nothing left to do.
        assert!(move_files(&root, &t.db.list_model_assets().unwrap()).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_library_from_before_the_ledger_records_old_supir_weights_so_they_move() {
        // The back-fill reads a real safetensors header, so the file must be one.
        let header = br#"{"a":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#;
        let mut weights = (header.len() as u64).to_le_bytes().to_vec();
        weights.extend_from_slice(header);
        weights.extend_from_slice(&[0u8; 4]);
        let root = temp_root("supir-move-backfill");
        put(&root, &format!("checkpoints/{V0Q}"), &weights);

        let rows = crate::model_assets::backfill_assets(&root, &old_supir_files(), |_| None);
        assert_eq!(
            rows.iter().map(|r| r.rel_path.as_str()).collect::<Vec<_>>(),
            [format!("checkpoints/{V0Q}")]
        );
        let moved = move_files(&root, &rows);
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].row.rel_path, format!("model_patches/{V0Q}"));
        assert_eq!(
            fs::read(root.join("model_patches").join(V0Q)).unwrap(),
            weights
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_unrecorded_or_changed_file_stays_where_it_is() {
        let root = temp_root("supir-move-keep");
        // Placed by hand: no ledger row, so not the app's to move.
        put(&root, &format!("checkpoints/{V0Q}"), b"weights");
        // Recorded, but the file on disk is no longer the recorded download.
        put(
            &root,
            &format!("checkpoints/{V0F}"),
            b"replaced by the user",
        );
        let rows = vec![row(&format!("checkpoints/{V0F}"), 7)];

        assert!(move_files(&root, &rows).is_empty());
        assert!(root.join("checkpoints").join(V0Q).is_file());
        assert!(root.join("checkpoints").join(V0F).is_file());
        assert!(!root.join("model_patches").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_file_already_moved_is_rekeyed_and_nothing_is_overwritten() {
        let root = temp_root("supir-move-moved");
        // Another library sharing this models folder moved it already.
        put(&root, &format!("model_patches/{V0Q}"), b"weights");
        // A different file already sits where v0F would go.
        put(&root, &format!("checkpoints/{V0F}"), b"weights");
        put(&root, &format!("model_patches/{V0F}"), b"someone else's");
        let rows = vec![
            row(&format!("checkpoints/{V0Q}"), 7),
            row(&format!("checkpoints/{V0F}"), 7),
        ];

        let moved = move_files(&root, &rows);
        assert_eq!(
            moved
                .iter()
                .map(|m| m.row.rel_path.as_str())
                .collect::<Vec<_>>(),
            [format!("model_patches/{V0Q}")]
        );
        assert_eq!(moved[0].old_key, format!("checkpoints/{V0Q}"));
        assert_eq!(
            fs::read(root.join("model_patches").join(V0F)).unwrap(),
            b"someone else's"
        );
        assert!(root.join("checkpoints").join(V0F).is_file());
        let _ = fs::remove_dir_all(&root);
    }
}
