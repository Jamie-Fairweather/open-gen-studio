use serde::{Deserialize, Serialize};
use specta::Type;

pub const SUPIR_NODE_NAME: &str = "ComfyUI-SUPIR";
pub const DEFAULT_UPSCALE_ID: &str = "4x-nomos2-hq-dat2";

/// SDXL checkpoint SUPIR merges with (shared companion, not blueprint-owned). SDXL
/// Blueprints may list the same file; while SUPIR is installed, uninstalling them keeps it
/// (see `upscale::pack_files`).
pub const SUPIR_SDXL_FILENAME: &str = "sd_xl_base_1.0.safetensors";
/// Same URL as the `sdxl-base` Blueprint's checkpoint, so the shared file has one source.
pub(crate) const SUPIR_SDXL_URL: &str =
    "https://huggingface.co/stabilityai/stable-diffusion-xl-base-1.0/resolve/462165984030d82259a11f4367a4eed129e94a7b/sd_xl_base_1.0.safetensors";
/// SHA-256 of [`SUPIR_SDXL_URL`].
pub(crate) const SUPIR_SDXL_SHA256: &str =
    "31e35c80fc4829d14f90153f4c74cd59c90b779f6afe05a74cd6120b893f7e5b";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UpscaleKind {
    Sr,
    Supir,
}

impl UpscaleKind {
    pub fn as_str(self) -> &'static str {
        match self {
            UpscaleKind::Sr => "sr",
            UpscaleKind::Supir => "supir",
        }
    }

    pub(crate) fn from_str(s: &str) -> Self {
        match s {
            "supir" => UpscaleKind::Supir,
            _ => UpscaleKind::Sr,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpscaleModelInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub filename: String,
    pub url: String,
    pub scale: u32,
    pub kind: UpscaleKind,
    pub ready: bool,
}

/// `upscale://progress` payload: how an upscale model or node install ended.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "upscale://progress")]
#[serde(rename_all = "camelCase")]
pub struct UpscaleProgress {
    /// Catalog id (`usdu` / `supir` for the nodes).
    pub model_id: String,
    /// How the install ended.
    pub stage: crate::ipc::InstallStage,
    /// Status line (the error text when `stage` is `error`).
    pub message: String,
}

/// What the Studio sends as `values.upscale` when Refine is on. The host adds the model's
/// `filename`, `scale` and `kind` before compiling (`resolve_for_generate`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpscaleRequest {
    /// Upscale catalog id; empty or missing means [`DEFAULT_UPSCALE_ID`].
    #[serde(default)]
    pub model_id: String,
    /// Run Ultimate SD Upscale after the upscale model (SR models only).
    #[serde(default)]
    pub usdu: bool,
    /// USDU enlarge factor: 2 or 4. Missing means 2×.
    #[serde(default)]
    pub usdu_scale: Option<u32>,
    /// USDU sampler steps (1–40). Missing means the arch's stock `usdu_steps`
    /// ([`crate::recipe::ArchDefaults`]).
    #[serde(default)]
    pub usdu_steps: Option<i64>,
    /// USDU denoise (0.05–0.75). Missing means the arch's stock `usdu_denoise`
    /// ([`crate::recipe::ArchDefaults`]).
    #[serde(default)]
    pub usdu_denoise: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct UpscaleCompileOpts {
    pub filename: String,
    pub scale: u32,
    pub kind: UpscaleKind,
    pub usdu: bool,
    pub sdxl_filename: Option<String>,
    /// Explicit USDU enlarge (2 or 4). None → arch default (2×).
    pub usdu_scale: Option<u32>,
    pub usdu_steps: Option<i64>,
    pub usdu_denoise: Option<f64>,
    /// An Upscale job's input: the image (a file in ComfyUI's `input` folder) the tail
    /// enlarges instead of a freshly sampled one. `None` on a generate.
    pub source_image: Option<String>,
}
