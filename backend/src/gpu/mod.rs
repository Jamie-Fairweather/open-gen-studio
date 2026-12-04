//! GPU detection and Comfy portable variant selection (Windows).

mod detect;
mod portable;
mod support;
mod types;

#[allow(unused_imports)]
pub use detect::{
    cuda_user_mode_driver_present, detect_gpus, detected_cuda_indexes, parse_cuda_version_from_smi,
};
#[allow(unused_imports)]
pub use portable::{
    choose_gpu, nvidia_variant_for, primary_adapter, resolve_choice, select_nvidia_variant,
    DetectedBuild, GpuChoice,
};
#[allow(unused_imports)]
pub use types::{
    GpuAdapter, GpuInfo, GpuVendor, NvidiaVariant, PortableKind, NVIDIA_MODERN_MIN_COMPUTE_CAP,
    NVIDIA_MODERN_MIN_DRIVER_CUDA, SETTING_GPU_VENDOR, SETTING_NVIDIA_PORTABLE_OVERRIDE,
    SETTING_NVIDIA_VARIANT, SETTING_NVIDIA_VARIANT_CARD,
};
