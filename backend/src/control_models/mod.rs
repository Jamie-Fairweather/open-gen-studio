//! What ControlNet and style reference need besides the graph (`recipe::controlnet`,
//! `recipe::style_reference`): a pinned catalog of models to install with one click, and the
//! preprocessors that turn a photo into a depth map, a pose or line art, installed on first
//! use, like the IP-Adapter node ([`nodes`]). The same catalog holds the model Select by name
//! and Remove background run (`crate::recipe::segment`), so it installs, shows in Storage and
//! uninstalls the same way.

mod catalog;
mod nodes;
mod preprocessors;

use std::path::PathBuf;

use tauri::AppHandle;

use crate::blueprints::UninstallSummary;
use crate::model_uninstall::{self, Target};

pub(crate) use catalog::{
    catalog_entry, entry_ready, ids_used, installed_entries, is_union_controlnet, pack_files,
    pending_acceptances, segmentation_entry, segmentation_file, style_files, ModelFile,
    CLIP_VISION_MODELS_DIR, IPADAPTER_MODELS_DIR, LORAS_DIR, STYLE_MODELS_DIR,
};
pub use catalog::{
    http_files, list_control_models, style_entry_id, ControlModelInfo, SEGMENTATION_ENTRY_ID,
};
pub(crate) use nodes::{custom_node, custom_nodes, node_ready};
pub use nodes::{list_custom_nodes, uninstall_node, CustomNodeInfo};
pub use preprocessors::{ensure_preprocessors, preprocessors_ready, DEPTH_PREPROCESSOR_CKPT};

/// Remove catalog row `id`'s files that nothing else needs (the ViT-H encoder stays while
/// the other IP-Adapter row is installed, the SigLIP one while Redux or USO is). The Studio reloads its lists when this returns.
///
/// # Errors
/// When `id` is not a catalog row, or removal is refused (see [`model_uninstall::uninstall`]).
pub fn uninstall_model(app: &AppHandle, id: &str) -> Result<UninstallSummary, String> {
    let entry = catalog_entry(id)?;
    let candidates: Vec<PathBuf> = entry.files.iter().map(|f| f.rel_path()).collect();
    model_uninstall::uninstall(app, Target::ControlModel(entry.id), entry.name, &candidates)
}
