//! GPU detection and Comfy portable variant selection (Windows).

mod detect;
mod memory;
mod portable;
mod support;
mod types;

#[cfg(test)]
pub use detect::cuda_cards;
pub use detect::{cuda_user_mode_driver_present, detect_gpus, detected_cuda_cards};
pub use memory::{vram_bytes, vram_gb};
pub use portable::{choose_gpu, runs_fp4_weights, runs_int8_weights, DetectedBuild};
#[cfg(test)]
pub use types::GpuAdapter;
pub use types::{
    CudaCards, GpuInfo, GpuVendor, NvidiaVariant, PortableKind, SETTING_GPU_VENDOR,
    SETTING_NVIDIA_PORTABLE_OVERRIDE, SETTING_NVIDIA_VARIANT, SETTING_NVIDIA_VARIANT_CARD,
};
