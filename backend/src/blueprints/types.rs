use crate::media::MediaCategory;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::ipc::CatalogOrigin;

/// What an Uninstall or Delete did with the pack's model files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UninstallSummary {
    /// Weight files deleted from the shared models library.
    pub removed: u32,
    /// Weight files left on disk because another pack (installed, or still downloading)
    /// needs them.
    pub kept: u32,
    /// Weight files left on disk because the app did not download them: placed by hand,
    /// changed since, or reachable only through a link that leads outside the library.
    pub skipped: u32,
    /// Files (path under the models folder) that should have been deleted but could not
    /// be, usually because another program has them open. They are still installed.
    pub failed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Blueprint {
    /// Id the app uses for this pack: the folder id, or `official@<id>` for an Official
    /// pack whose id a Mine pack also uses (both are listed).
    pub id: String,
    pub name: String,
    /// The media it makes, so the studio tab of that kind lists it.
    pub category: MediaCategory,
    pub description: String,
    /// Recipe architecture id (e.g. `flux`, `pony`).
    pub arch: String,
    pub runtime: String,
    /// Official or Mine.
    pub source: CatalogOrigin,
    pub minimum_vram_gb: Option<u32>,
    pub model_count: u32,
    pub models_ready: u32,
    /// Sum of remote Content-Lengths when probes succeed.
    pub total_size_bytes: Option<u64>,
    /// Bytes already on disk for this blueprint's models.
    pub local_size_bytes: u64,
    pub dir: String,
    /// Absolute path to `thumbnail.png` / `.jpg` / `.webp` when present.
    pub thumbnail_path: Option<String>,
    /// True if any model URL is a gated Hugging Face repo (token required).
    #[serde(default)]
    pub requires_hf_token: bool,
    /// True if any model URL is from CivitAI (API key required).
    #[serde(default)]
    pub requires_civitai_token: bool,
}

/// `blueprints://progress` payload: how a Blueprint install ended (its bytes and steps are on
/// the download-manager events).
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "blueprints://progress")]
#[serde(rename_all = "camelCase")]
pub struct BlueprintProgress {
    /// Blueprint being installed.
    pub blueprint_id: String,
    /// How the install ended.
    pub stage: crate::ipc::InstallStage,
    /// The Blueprint's name when `stage` is `done`, the error text when it is `error`.
    pub message: String,
}

/// Where the background remote size check is (`blueprints://probe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ProbeStage {
    /// The check started.
    Start,
    /// The check finished; `blueprints://sizes` carried the new list just before.
    Done,
    /// The check failed; `message` says why.
    Error,
}

/// `blueprints://probe` payload: the background remote size check started or ended.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "blueprints://probe")]
#[serde(rename_all = "camelCase")]
pub struct BlueprintProbe {
    /// Where the check is.
    pub stage: ProbeStage,
    /// Status line.
    pub message: String,
}

/// `blueprints://sizes` payload: the Blueprint list after a remote size check.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "blueprints://sizes")]
pub struct BlueprintSizes(pub Vec<Blueprint>);

/// One Studio control for a Blueprint setting. Number controls carry the range the UI
/// enforces and `recipe::compile` checks, so the two never disagree.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintControl {
    pub id: String,
    /// `textarea`, `number`, or `sampler` / `scheduler`: a ComfyUI sampler or scheduler
    /// name, picked from the list the Studio keeps (`comfy-samplers.ts`).
    #[serde(rename = "type")]
    pub control_type: String,
    pub node_id: String,
    pub input: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_group")]
    pub group: String,
    #[serde(default)]
    #[specta(type = specta_typescript::Any)]
    pub default: Option<serde_json::Value>,
    /// Smallest value a number control takes; `None` for text controls.
    #[serde(default)]
    pub min: Option<f64>,
    /// Largest value a number control takes; `None` for text controls.
    #[serde(default)]
    pub max: Option<f64>,
    /// Slider and stepper increment of a number control; `None` for text controls.
    #[serde(default)]
    pub step: Option<f64>,
    /// Whether a number control takes whole numbers only (seed, steps, size).
    #[serde(default)]
    pub integer: bool,
}

fn default_group() -> String {
    "default".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintModelInfo {
    pub filename: String,
    pub path: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub gated: bool,
    #[serde(default)]
    pub role: String,
    /// True when the file is already usable in the shared models library.
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintDetail {
    /// The id this detail was asked for: the same id the list gives the pack.
    pub id: String,
    pub name: String,
    /// The media it makes.
    pub category: MediaCategory,
    pub description: String,
    pub runtime: String,
    pub minimum_vram_gb: Option<u32>,
    pub model_count: u32,
    pub models_ready: u32,
    pub controls: Vec<BlueprintControl>,
    #[serde(default)]
    pub flow_type: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub capabilities: RecipeCapabilities,
    /// Official or Mine.
    pub source: CatalogOrigin,
    #[serde(default)]
    pub sampler: String,
    #[serde(default)]
    pub scheduler: String,
    #[serde(default)]
    pub models: Vec<BlueprintModelInfo>,
    #[serde(default)]
    #[specta(type = specta_typescript::Any)]
    pub defaults: serde_json::Map<String, serde_json::Value>,
    /// Absolute path to pack `thumbnail.*` when present.
    #[serde(default)]
    pub thumbnail_path: Option<String>,
}

/// What a recipe Blueprint can take beyond a prompt. Only flags the compilers read live here:
/// Refine (upscale) works on every arch, ControlNet works on every arch whose profile names a
/// ControlNet family (`recipe::ArchProfile::controlnet`), and older manifests' `controlnet` /
/// `upscale` flags are ignored when read and dropped when saved.
#[derive(Debug, Clone, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecipeCapabilities {
    /// Takes a text negative prompt (used when CFG > 1).
    #[serde(default)]
    pub negative: bool,
    /// Takes a LoRA stack.
    #[serde(default)]
    pub loras: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManifestFile {
    pub(crate) id: String,
    pub(crate) name: String,
    /// Free text on disk (hand edits may say `"Image"` or `"photo"`, or leave it out), read
    /// into the enum here: see [`MediaCategory::parse`].
    #[serde(default, deserialize_with = "MediaCategory::deserialize_lenient")]
    pub(crate) category: MediaCategory,
    #[serde(default)]
    pub(crate) description: String,
    pub(crate) runtime: String,
    pub(crate) minimum_vram_gb: Option<u32>,
    #[serde(default)]
    pub(crate) models: Vec<ModelEntry>,
    #[serde(default)]
    pub(crate) custom_nodes: Vec<CustomNodeDep>,
    #[serde(default)]
    pub(crate) flow_type: String,
    #[serde(default)]
    pub(crate) arch: String,
    #[serde(default)]
    pub(crate) sampler: String,
    #[serde(default)]
    pub(crate) scheduler: String,
    #[serde(default)]
    pub(crate) capabilities: RecipeCapabilities,
    #[serde(default)]
    pub(crate) defaults: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelEntry {
    pub filename: String,
    pub path: String,
    /// Empty = local-only (no download).
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha256: Option<String>,
    /// Hugging Face gated repo - anonymous download returns 401.
    #[serde(default)]
    pub gated: bool,
    /// Recipe role: `unet` | `unet_uncond` | `vae` | `text_encoder` | `checkpoint` | …
    #[serde(default)]
    pub role: String,
}

/// A ComfyUI custom node an Official Blueprint needs: `repo` cloned into
/// `ComfyUI/custom_nodes/<name>` at exactly `commit`, never a branch tip.
///
/// A custom node is Python that ComfyUI runs at its next start, so only Official
/// Blueprints (shipped and reviewed with the app) may list them. A Blueprint the user adds
/// that lists any is refused at install (see `install::checked_custom_nodes`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomNodeDep {
    /// Folder name under `custom_nodes`: one plain name (no separators, `..` or `:`).
    pub name: String,
    /// https clone URL (`https://github.com/…/….git`). Empty only in an old-style entry
    /// (which had a `url` and no pin); such an entry is refused at install.
    #[serde(default)]
    pub repo: String,
    /// Full 40-digit commit SHA to check out.
    #[serde(default)]
    pub commit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelFileEntry {
    pub relative_path: String,
    pub bytes: u64,
}
