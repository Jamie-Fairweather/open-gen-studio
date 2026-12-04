use serde::{Deserialize, Serialize};
use specta::Type;

pub const USDU_NODE_NAME: &str = "ComfyUI_UltimateSDUpscale";
pub const SUPIR_NODE_NAME: &str = "ComfyUI-SUPIR";
pub const DEFAULT_UPSCALE_ID: &str = "4x-nomos2-hq-dat2";

/// SDXL checkpoint SUPIR merges with (shared companion, not blueprint-owned). SDXL
/// Blueprints may list the same file; while SUPIR is installed, uninstalling them keeps it
/// (see `upscale::pack_files`).
pub const SUPIR_SDXL_FILENAME: &str = "sd_xl_base_1.0.safetensors";
/// Same URL as the `sdxl-base` Blueprint's checkpoint, so the shared file has one source.
pub(crate) const SUPIR_SDXL_URL: &str =
    "https://huggingface.co/stabilityai/stable-diffusion-xl-base-1.0/resolve/main/sd_xl_base_1.0.safetensors";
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

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpscaleProgress {
    pub model_id: String,
    pub stage: String,
    pub message: String,
    #[serde(default)]
    pub filename: Option<String>,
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
}
