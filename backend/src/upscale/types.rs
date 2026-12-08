use serde::{Deserialize, Serialize};
use specta::Type;

use crate::blueprints::ModelLicense;

/// The plain upscale model: what an empty `modelId` means, and the default upscaler on
/// every machine (4x Nomos2 DAT2).
pub const DEFAULT_UPSCALE_ID: &str = "4x-nomos2-hq-dat2";

/// SeedVR2 3B, the restore model. Offered in the catalog, but no longer anyone's default
/// (see `machine_default_id`).
pub const SEEDVR2_DEFAULT_ID: &str = "seedvr2-3b";

/// SDXL checkpoint SUPIR patches: RealVisXL V5.0, the same file (and source) the `sdxl-base`
/// Official Blueprint ships, so the two share one download. Core's SUPIR works with any SDXL
/// checkpoint (the official template uses a Juggernaut XL one). While SUPIR is installed,
/// uninstalling the Blueprint keeps it, and the other way round (see `upscale::pack_files`).
pub const SUPIR_SDXL_FILENAME: &str = "RealVisXL_V5.0_fp16.safetensors";
/// RealVisXL V5.0, pinned to a commit: the URL `sdxl-base` lists for [`SUPIR_SDXL_FILENAME`].
pub(crate) const SUPIR_SDXL_URL: &str =
    "https://huggingface.co/SG161222/RealVisXL_V5.0/resolve/ac93e0dda1f6d448cae19bbfab8c5e720a5e48bc/RealVisXL_V5.0_fp16.safetensors";
/// SHA-256 of [`SUPIR_SDXL_URL`].
pub(crate) const SUPIR_SDXL_SHA256: &str =
    "6a35a7855770ae9820a3c931d4964c3817b6d9e3c6f9c4dabb5b3a94e5643b80";

/// The VAE every SeedVR2 model decodes with, in `models/vae/`.
pub const SEEDVR2_VAE_FILENAME: &str = "seedvr2_ema_vae_fp16.safetensors";
/// [`SEEDVR2_VAE_FILENAME`] in Comfy-Org's SeedVR2 repo, pinned to a commit.
pub(crate) const SEEDVR2_VAE_URL: &str =
    "https://huggingface.co/Comfy-Org/SeedVR2/resolve/a31b4bb015e3c4c5e0f518cfbe071c808e3929ce/vae/seedvr2_ema_vae_fp16.safetensors";
/// SHA-256 of [`SEEDVR2_VAE_URL`].
pub(crate) const SEEDVR2_VAE_SHA256: &str =
    "20678548f420d98d26f11442d3528f8b8c94e57ee046ef93dbb7633da8612ca1";

/// How an upscale model runs, which also says where its file goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UpscaleKind {
    /// A plain super-resolution model (`models/upscale_models/`), loaded through spandrel.
    Sr,
    /// SUPIR: a model patch (`models/model_patches/`) on an SDXL checkpoint, run by core's
    /// `SUPIRApply`. Refines by itself, so Ultimate SD Upscale never runs after it.
    Supir,
    /// SeedVR2: a one-step diffusion restore model (`models/diffusion_models/`) with its own
    /// VAE, run by core's SeedVR2 nodes. Refines by itself, like SUPIR.
    Seedvr2,
}

impl UpscaleKind {
    /// How the resolved `values.upscale` spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            UpscaleKind::Sr => "sr",
            UpscaleKind::Supir => "supir",
            UpscaleKind::Seedvr2 => "seedvr2",
        }
    }

    pub(crate) fn from_str(s: &str) -> Self {
        match s {
            "supir" => UpscaleKind::Supir,
            "seedvr2" => UpscaleKind::Seedvr2,
            _ => UpscaleKind::Sr,
        }
    }
}

/// One upscale catalog model, as Refine and the Models library list it.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpscaleModelInfo {
    /// Catalog id, what `values.upscale.modelId` names.
    pub id: String,
    /// Display name.
    pub name: String,
    /// One line for the picker: what it is for and what it needs.
    pub description: String,
    /// Its weights file.
    pub filename: String,
    /// Where its weights download from.
    pub url: String,
    /// How many times larger it makes the image.
    pub scale: u32,
    /// How it runs.
    pub kind: UpscaleKind,
    /// Its license, as the picker shows it (every catalog model has one).
    pub license: ModelLicense,
    /// True when its weights (and the file it shares, for SUPIR and SeedVR2) are installed.
    pub ready: bool,
    /// True for the one model Refine starts on: always the plain [`DEFAULT_UPSCALE_ID`].
    pub is_default: bool,
}

/// What the Studio sends as `values.upscale` when Refine is on. The host adds the model's
/// `filename`, `scale` and `kind` before compiling (`resolve_for_generate`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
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
    /// The exact size the finished picture ends at: after the upscaler (and Ultimate SD
    /// Upscale), it is scaled to this width × height with lanczos, centre-cropped to its
    /// shape. Chat sets it when a picture is made smaller, then upscaled (#472), so a 4×
    /// upscaler still lands on the size asked for. Missing keeps the size the upscaler makes.
    #[serde(default)]
    pub target: Option<UpscaleTarget>,
}

/// The exact width × height an upscaled picture is scaled to ([`UpscaleRequest::target`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpscaleTarget {
    /// The finished width, in pixels.
    pub width: u32,
    /// The finished height, in pixels.
    pub height: u32,
}

/// The resolved `values.upscale` the compiler builds the upscale tail from.
#[derive(Debug, Clone)]
pub struct UpscaleCompileOpts {
    /// The model's weights file.
    pub filename: String,
    /// How many times larger the image gets.
    pub scale: u32,
    /// How the model runs.
    pub kind: UpscaleKind,
    /// Run Ultimate SD Upscale after a plain SR model.
    pub usdu: bool,
    /// The file the model runs with: SUPIR's SDXL checkpoint, or SeedVR2's VAE. `None` for
    /// a plain SR model.
    pub companion_filename: Option<String>,
    /// Explicit USDU enlarge (2 or 4). None → arch default (2×).
    pub usdu_scale: Option<u32>,
    /// USDU sampler steps.
    pub usdu_steps: Option<i64>,
    /// USDU denoise.
    pub usdu_denoise: Option<f64>,
    /// An Upscale job's input: the image (a file in ComfyUI's `input` folder) the tail
    /// enlarges instead of a freshly sampled one. `None` on a generate.
    pub source_image: Option<String>,
    /// The exact size the finished picture is scaled to ([`UpscaleRequest::target`]).
    pub target: Option<UpscaleTarget>,
}
