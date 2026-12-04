//! The custom nodes ControlNet and style reference install on first use: the preprocessors
//! (`comfyui_controlnet_aux`) and IP-Adapter (`ComfyUI_IPAdapter_plus`). Each is a Catalog
//! row of its own (`DownloadSpec::CustomNode`, by pin id), so Settings > Storage and the
//! panel that uses it can uninstall it.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event;

use crate::blueprints::UninstallSummary;
use crate::download_manager::DownloadSpec;
use crate::ipc::CustomNodesUpdated;
use crate::model_uninstall;
use crate::pins::{CONTROLNET_AUX_NODE_ID, IPADAPTER_NODE_ID};
use crate::upscale;

/// Each custom node with what the screens call it, in the order they list them.
const CUSTOM_NODES: &[(&str, &str)] = &[
    (CONTROLNET_AUX_NODE_ID, "ControlNet preprocessors"),
    (IPADAPTER_NODE_ID, "IP-Adapter node"),
];

/// The custom node `id` and its name.
///
/// # Errors
/// When `id` is not one of them (Ultimate SD Upscale, SUPIR and Prompt Tools' node have
/// rows of their own).
pub(crate) fn custom_node(id: &str) -> Result<(&'static str, &'static str), String> {
    CUSTOM_NODES
        .iter()
        .copied()
        .find(|(pin_id, _)| *pin_id == id)
        .ok_or_else(|| format!("Unknown custom node: {id}"))
}

/// Every custom node pin id with its name, for Settings > Storage.
pub(crate) fn custom_nodes() -> &'static [(&'static str, &'static str)] {
    CUSTOM_NODES
}

/// True when custom node `id` can run: the preprocessors also need their Python packages
/// and weights.
pub(crate) fn node_ready(app: &AppHandle, id: &str) -> bool {
    if id == CONTROLNET_AUX_NODE_ID {
        super::preprocessors_ready(app)
    } else {
        upscale::managed_node_at_pin(app, id)
    }
}

/// One custom node as the Studio shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CustomNodeInfo {
    /// Pin id; `{ kind: "custom-node", id }` is its Catalog row.
    pub id: String,
    /// What the screens call it, e.g. "ControlNet preprocessors".
    pub name: String,
    /// Its folder is in ComfyUI's `custom_nodes`, so Uninstall has something to remove
    /// (also when an install stopped part way).
    pub installed: bool,
}

/// Every custom node, with whether its folder is there.
pub fn list_custom_nodes(app: &AppHandle) -> Vec<CustomNodeInfo> {
    CUSTOM_NODES
        .iter()
        .map(|(id, name)| CustomNodeInfo {
            id: (*id).into(),
            name: (*name).into(),
            installed: upscale::managed_node_dir(app, id).is_some_and(|dir| dir.exists()),
        })
        .collect()
}

/// Remove custom node `id` from our ComfyUI. The next generate that needs it installs it
/// again. Its Python packages and the models it loads stay.
///
/// # Errors
/// When `id` is not a custom node, or removal is refused (see
/// [`model_uninstall::uninstall_custom_node`]).
pub fn uninstall_node(app: &AppHandle, id: &str) -> Result<UninstallSummary, String> {
    let (id, name) = custom_node(id)?;
    let summary = model_uninstall::uninstall_custom_node(
        app,
        id,
        name,
        |spec| matches!(spec, DownloadSpec::CustomNode { id: other } if other == id),
    )?;
    let _ = CustomNodesUpdated(id.into()).emit(app);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pins;

    #[test]
    fn each_custom_node_is_a_managed_node_with_a_name() {
        for (id, name) in custom_nodes() {
            assert!(pins::node_pin(id).is_some(), "{id} must be pinned");
            assert_eq!(custom_node(id).unwrap(), (*id, *name));
        }
        // These have Catalog rows of their own.
        for other in ["usdu", "supir", "qwenvl", "nope"] {
            let err = custom_node(other).unwrap_err();
            assert!(err.contains("Unknown custom node"), "{err}");
        }
    }
}
