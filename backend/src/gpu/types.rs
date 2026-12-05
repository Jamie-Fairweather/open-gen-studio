//! GPU types and portable archive identifiers.

use serde::{Deserialize, Serialize};
use specta::Type;

pub const SETTING_GPU_VENDOR: &str = "gpu_vendor";
pub const SETTING_NVIDIA_PORTABLE_OVERRIDE: &str = "nvidia_portable_override";
/// NVIDIA build detected for this PC, saved next to [`SETTING_GPU_VENDOR`] by the backend.
///
/// Installs reuse it while the primary NVIDIA card is still [`SETTING_NVIDIA_VARIANT_CARD`];
/// it is cleared when the vendor changes so the next install probes again.
pub const SETTING_NVIDIA_VARIANT: &str = "gpu_nvidia_variant";
/// Name of the card [`SETTING_NVIDIA_VARIANT`] was detected on. A different card (same vendor,
/// new model) makes the next install pick the build again.
pub const SETTING_NVIDIA_VARIANT_CARD: &str = "gpu_nvidia_variant_card";

/// Compute capability below this → cu126 portable (GTX 10-series and older).
pub const NVIDIA_MODERN_MIN_COMPUTE_CAP: f32 = 7.5;
/// Driver max CUDA below this → cu126 (modern portable ships PyTorch CUDA 13).
pub const NVIDIA_MODERN_MIN_DRIVER_CUDA: f32 = 13.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
}

impl GpuVendor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nvidia => "nvidia",
            Self::Amd => "amd",
            Self::Intel => "intel",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "nvidia" => Some(Self::Nvidia),
            "amd" => Some(Self::Amd),
            "intel" => Some(Self::Intel),
            _ => None,
        }
    }

    pub(crate) fn from_pnp_ven(ven: &str) -> Option<Self> {
        match ven.to_ascii_uppercase().as_str() {
            "10DE" => Some(Self::Nvidia),
            "1002" => Some(Self::Amd),
            "8086" => Some(Self::Intel),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum NvidiaVariant {
    Modern,
    Cu126,
}

impl NvidiaVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Modern => "modern",
            Self::Cu126 => "cu126",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "modern" => Some(Self::Modern),
            "cu126" => Some(Self::Cu126),
            _ => None,
        }
    }
}

/// GPU build of the ComfyUI portable. [`Self::as_str`] is its archive / pin id
/// (`nvidia`, `nvidia_cu126`, `amd`, `intel`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PortableKind {
    NvidiaModern,
    NvidiaCu126,
    Amd,
    Intel,
}

impl PortableKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NvidiaModern => "nvidia",
            Self::NvidiaCu126 => "nvidia_cu126",
            Self::Amd => "amd",
            Self::Intel => "intel",
        }
    }

    /// Inverse of [`Self::as_str`] (e.g. the kind half of the portable pin marker).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "nvidia" => Some(Self::NvidiaModern),
            "nvidia_cu126" => Some(Self::NvidiaCu126),
            "amd" => Some(Self::Amd),
            "intel" => Some(Self::Intel),
            _ => None,
        }
    }

    /// True for the CUDA portables (their torch must stay a CUDA build).
    pub fn is_nvidia(self) -> bool {
        matches!(self, Self::NvidiaModern | Self::NvidiaCu126)
    }

    pub fn from_choice(vendor: GpuVendor, nvidia: Option<NvidiaVariant>) -> Self {
        match vendor {
            GpuVendor::Nvidia => match nvidia.unwrap_or(NvidiaVariant::Modern) {
                NvidiaVariant::Modern => Self::NvidiaModern,
                NvidiaVariant::Cu126 => Self::NvidiaCu126,
            },
            GpuVendor::Amd => Self::Amd,
            GpuVendor::Intel => Self::Intel,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GpuAdapter {
    pub vendor: GpuVendor,
    pub name: String,
    pub memory_total: Option<String>,
    pub driver_version: Option<String>,
    pub compute_cap: Option<String>,
    pub cuda_version: Option<String>,
    /// Built into the CPU (shares system memory). Setup prefers a discrete card over it.
    pub integrated: bool,
    /// The card's place in PCI bus order among the NVIDIA cards (from `nvidia-smi`'s
    /// `pci.bus_id`, which is also the order `nvidia-smi` numbers them): what ComfyUI's
    /// `--cuda-device` means when ComfyUI is started with `CUDA_DEVICE_ORDER=PCI_BUS_ID`.
    /// Unset for cards `nvidia-smi` didn't list (every AMD and Intel card).
    pub cuda_index: Option<u32>,
    /// Why no ComfyUI build can run on this card; unset when one can or the name is unknown.
    pub unsupported_reason: Option<String>,
}

/// The NVIDIA cards ComfyUI's `--cuda-device` can name, from one detection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CudaCards {
    /// Every NVIDIA card's [`GpuAdapter::cuda_index`], in detection order. Empty when no
    /// NVIDIA card has one (none fitted, or `nvidia-smi` didn't answer).
    pub indexes: Vec<u32>,
    /// The index of the primary NVIDIA card (the one with the most VRAM): the card the app's
    /// VRAM numbers and model advice describe. `None` when it has no index or is too old for
    /// ComfyUI's builds.
    pub primary: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub available: bool,
    pub name: Option<String>,
    pub memory_total: Option<String>,
    pub driver_version: Option<String>,
    /// The vendor setup uses without asking (or pre-selects when it asks): a usable discrete
    /// card first, then NVIDIA, AMD, Intel.
    pub vendor: Option<GpuVendor>,
    pub nvidia_variant: Option<NvidiaVariant>,
    pub adapters: Vec<GpuAdapter>,
    /// True when two or more vendors each have a usable discrete card, so the user picks one
    /// (caller checks the persisted choice). An iGPU next to a discrete card never asks.
    pub needs_vendor_choice: bool,
    /// Set when no card of `vendor` can run its ComfyUI build, so setup warns before
    /// downloading it.
    pub unsupported_reason: Option<String>,
    pub error: Option<String>,
}
