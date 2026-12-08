//! Shared Official upscale models: plain SR weights, SeedVR2 and SUPIR restore, and the
//! Ultimate SD Upscale refine. SR files: `models/upscale_models/`. SeedVR2:
//! `models/diffusion_models/` plus its VAE in `models/vae/`. SUPIR: `models/model_patches/`
//! plus its SDXL checkpoint in `models/checkpoints/`. SeedVR2 and SUPIR run on ComfyUI's own
//! nodes; only Ultimate SD Upscale is a custom node.

mod catalog;
mod compile;
mod migrate;
mod nodes;
mod types;
mod uninstall;

pub(crate) use catalog::{download_files, pack_files};
pub use catalog::{http_files, list_upscalers, model_name, model_refines_itself};
pub use compile::{check_installed, parse_upscale_opts, resolve_for_generate, set_source_image};
pub(crate) use migrate::{move_old_supir_weights, old_supir_files};
pub(crate) use nodes::{
    dir_at_commit, install_at_commit_from_git, managed_node_dir, portable_root,
    remove_managed_node, remove_node_folder,
};
pub use nodes::{ensure_pinned_node, managed_node_at_pin, managed_nodes_pin_status, usdu_at_pin};
pub use types::{
    UpscaleCompileOpts, UpscaleKind, UpscaleModelInfo, UpscaleRequest, UpscaleTarget,
    DEFAULT_UPSCALE_ID, SEEDVR2_VAE_FILENAME, SUPIR_SDXL_FILENAME,
};
pub(crate) use uninstall::{installed_models, USDU_NODE_ID};
pub use uninstall::{uninstall_model, uninstall_usdu};
