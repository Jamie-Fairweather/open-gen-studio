//! Prompt Tools Uninstall: the Qwen3-VL weights (about 17 GB) under
//! [`crate::model_uninstall`]'s rules, then the ComfyUI-QwenVL node, which nothing else
//! uses. Its Python packages stay in ComfyUI's own Python.

use std::path::PathBuf;
use tauri::AppHandle;

use crate::blueprints::UninstallSummary;
use crate::model_uninstall::{self, Target};
use crate::upscale;

use super::ensure::download_files;

/// Pin id of the ComfyUI-QwenVL custom node.
const QWENVL_NODE_ID: &str = "qwenvl";

/// What messages call the Prompt Tools install.
const NAME: &str = "Prompt Tools";

/// The QwenVL weight files, under the models folder.
fn uninstall_candidates() -> Vec<PathBuf> {
    download_files().into_iter().map(|f| f.rel).collect()
}

/// Remove the Prompt Tools model: its weight files that nothing else needs, then its
/// custom node once every weight file that should go is gone (a file still held open
/// keeps the node, so trying again finishes the job). Both tools then read "not
/// installed" and Install brings everything back.
///
/// # Errors
/// While the data folder moves, a Prompt Tools job is queued, or its download won't stop
/// (see [`model_uninstall::uninstall`]).
pub fn uninstall(app: &AppHandle) -> Result<UninstallSummary, String> {
    let mut summary =
        model_uninstall::uninstall(app, Target::PromptTools, NAME, &uninstall_candidates())?;
    if summary.failed.is_empty() {
        upscale::remove_managed_node(app, QWENVL_NODE_ID, &mut summary);
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pins;

    #[test]
    fn candidates_are_every_qwenvl_weight_file() {
        let files = uninstall_candidates();
        assert_eq!(files.len(), super::super::types::QWENVL_HF_FILES.len());
        for rel in &files {
            let key = crate::db::asset_key(rel.to_str().unwrap()).unwrap();
            assert!(key.starts_with("LLM/Qwen-VL/"), "{key}");
        }
    }

    #[test]
    fn the_node_it_removes_is_the_qwenvl_one() {
        let pin = pins::node_pin(QWENVL_NODE_ID).expect("qwenvl pin");
        assert_eq!(pin.folder, "ComfyUI-QwenVL");
    }
}
