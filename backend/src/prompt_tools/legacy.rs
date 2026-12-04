//! The Prompt Tools model older builds installed: Qwen3-VL-8B (about 17 GB under
//! `models/LLM/Qwen-VL/Qwen3-VL-8B-Instruct`) run by the ComfyUI-QwenVL custom node. Nothing
//! uses it any more. Storage lists what is left of it as one row, and only that row's
//! Uninstall removes it: it is never deleted without the user asking.

use std::path::{Path, PathBuf};
use tauri::AppHandle;

use crate::blueprints::UninstallSummary;
use crate::model_assets::{InstalledModels, KnownFile};
use crate::model_uninstall::{self, Target};
use crate::upscale;

/// Provider id of the Catalog row for the old model. It only uninstalls: it can't be
/// installed any more.
pub const LEGACY_PROVIDER_ID: &str = "qwen3-vl-8b-old";

/// What Storage and messages call the old model.
pub const LEGACY_NAME: &str = "Old Prompt Tools model (no longer used)";

/// The old weights folder under the models folder (ComfyUI-QwenVL's `ensure_model()`).
const LEGACY_DIR: &str = "LLM/Qwen-VL/Qwen3-VL-8B-Instruct";

/// The old custom node's folder under `ComfyUI/custom_nodes`.
const LEGACY_NODE_FOLDER: &str = "ComfyUI-QwenVL";

/// Marker the old pip step left in the portable root.
const LEGACY_DEPS_MARKER: &str = ".oga_qwenvl_hf_deps";

/// True for a path under the models folder inside the old weights folder.
fn in_legacy_dir(rel: &Path) -> bool {
    let Some(id) = crate::model_assets::file_identity(rel) else {
        return false;
    };
    // `file_identity` lower-cases where file names ignore case; compare the same way.
    let prefix = format!("{}/", LEGACY_DIR.to_ascii_lowercase());
    id.to_ascii_lowercase().starts_with(&prefix)
}

/// The old weight files the app downloaded and recorded that are still on disk, under the
/// models folder. Files a user put there are not the app's to delete and aren't listed.
pub(crate) fn legacy_files(installed: &InstalledModels) -> Vec<PathBuf> {
    installed
        .recorded_files()
        .into_iter()
        .filter(|rel| in_legacy_dir(rel) && installed.recorded_download(rel).is_some())
        .collect()
}

/// The old weight files as a pack's files, so "Unused model files" leaves them to the
/// old model's own row instead of listing them a second time.
pub(crate) fn legacy_pack_files(installed: &InstalledModels) -> Vec<KnownFile> {
    legacy_files(installed)
        .into_iter()
        .map(|rel| KnownFile {
            rel,
            url: String::new(),
        })
        .collect()
}

/// Where the old custom node is in our ComfyUI, when it is there.
pub(crate) fn legacy_node_dir(app: &AppHandle) -> Option<PathBuf> {
    let root = upscale::portable_root(app).ok()?;
    let dir = root
        .join("ComfyUI")
        .join("custom_nodes")
        .join(LEGACY_NODE_FOLDER);
    dir.exists().then_some(dir)
}

/// Remove the old model: its recorded weight files, then (once they are all gone) the old
/// custom node and its pip marker. A file still held open keeps the node, so trying again
/// finishes the job.
///
/// # Errors
/// While the data folder moves, or when the library can't be read (see
/// [`model_uninstall::uninstall`]).
pub fn uninstall_legacy(app: &AppHandle) -> Result<UninstallSummary, String> {
    let candidates = legacy_files(&InstalledModels::load(app)?);
    let mut summary =
        model_uninstall::uninstall(app, Target::LegacyPromptTools, LEGACY_NAME, &candidates)?;
    if summary.failed.is_empty() {
        if let Some(dir) = legacy_node_dir(app) {
            upscale::remove_node_folder(&dir, &mut summary);
        }
        if let Ok(root) = upscale::portable_root(app) {
            let _ = std::fs::remove_file(root.join(LEGACY_DEPS_MARKER));
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn recorded(root: &Path, rel: &str, bytes: usize) -> crate::db::ModelAsset {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, vec![0u8; bytes]).unwrap();
        crate::db::ModelAsset {
            rel_path: rel.into(),
            url: format!("https://huggingface.co/x/{rel}"),
            size: bytes as u64,
            sha256: None,
            completed_at: 1,
        }
    }

    #[test]
    fn only_recorded_files_in_the_old_folder_are_the_old_model() {
        let root = crate::user_packs::tests::temp_root("qwenvl-legacy");
        let rows = vec![
            recorded(&root, "LLM/Qwen-VL/Qwen3-VL-8B-Instruct/config.json", 3),
            recorded(
                &root,
                "LLM/Qwen-VL/Qwen3-VL-8B-Instruct/model-00001-of-00004.safetensors",
                9,
            ),
            // A Blueprint's text encoder and the new Prompt Tools model are not it.
            recorded(&root, "text_encoders/qwen3.5_4b_bf16.safetensors", 5),
            recorded(&root, "LLM/Qwen-VL/Other/config.json", 2),
        ];
        // A file the user put in the folder: not recorded, never listed.
        let placed = root.join("LLM/Qwen-VL/Qwen3-VL-8B-Instruct/mine.bin");
        fs::write(&placed, b"x").unwrap();
        let installed = InstalledModels::new(root.clone(), rows);

        let files: Vec<String> = legacy_files(&installed)
            .iter()
            .map(|p| crate::db::asset_key(p.to_str().unwrap()).unwrap())
            .collect();
        assert_eq!(
            files,
            vec![
                "LLM/Qwen-VL/Qwen3-VL-8B-Instruct/config.json",
                "LLM/Qwen-VL/Qwen3-VL-8B-Instruct/model-00001-of-00004.safetensors",
            ]
        );
        assert_eq!(legacy_pack_files(&installed).len(), 2);

        // Deleted by hand since: nothing left to list.
        for rel in legacy_files(&installed) {
            fs::remove_file(root.join(rel)).unwrap();
        }
        assert!(legacy_files(&installed).is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
