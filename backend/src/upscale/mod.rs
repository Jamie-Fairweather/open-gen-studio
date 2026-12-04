//! Shared Official upscale models (SR weights) + USDU / SUPIR generative paths.
//! SR files: `models/upscale_models/`. SUPIR + companion SDXL: `models/checkpoints/`.

mod catalog;
mod compile;
mod nodes;
mod types;

pub(crate) use catalog::{download_files, pack_files};
pub use catalog::{http_files, list_upscalers, model_name, model_needs_supir};
pub use compile::{check_installed, parse_upscale_opts, resolve_for_generate, set_source_image};
pub(crate) use nodes::{dir_at_commit, install_at_commit_from_git};
pub use nodes::{
    ensure_pinned_node, ensure_supir_custom_node, managed_node_at_pin, managed_nodes_pin_status,
    prepare_supir, supir_ready, usdu_at_pin,
};
pub use types::{
    UpscaleCompileOpts, UpscaleKind, UpscaleModelInfo, UpscaleProgress, UpscaleRequest,
    DEFAULT_UPSCALE_ID, SUPIR_SDXL_FILENAME,
};
