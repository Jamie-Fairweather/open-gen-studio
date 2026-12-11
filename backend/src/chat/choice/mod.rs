//! The pure rules Chat's tools decide with (spec #391, section 5): which Blueprints can
//! Edit, which one an Edit runs on, which upscaler an upscale runs, and what to install
//! when the model a tool needs is missing.
//!
//! - [`edit`]: Edit capability, from the arch's profile and the Blueprint's `flowType`. The
//!   shared `edit_support.json` keeps it in step with `frontend/lib/vary.ts editSupported`.
//! - [`blueprint`]: the Blueprint an Edit switches to, weighing licence terms and VRAM.
//! - [`upscaler`]: the installed upscaler that suits an upscale, with or without refine.
//! - [`missing`]: the model a tool needs that isn't installed, which the chat offers with
//!   an Install card (#476).
//! - [`picker`]: the composer's model picker (#494): what it offers, what a new thread
//!   starts with, and the check a pick passes.
//!
//! Nothing here reads the app: the callers pass the Blueprint list, the VRAM and the
//! upscale catalog in.

pub(crate) mod blueprint;
pub(crate) mod edit;
pub(crate) mod missing;
pub(crate) mod picker;
pub(crate) mod upscaler;

/// An installed Official image Blueprint `id` of `arch` and `flow_type`, with one model, no
/// licence and no VRAM need: what the tests change from.
#[cfg(test)]
pub(super) fn test_blueprint(
    id: &str,
    arch: &str,
    flow_type: &str,
) -> crate::blueprints::Blueprint {
    crate::blueprints::Blueprint {
        id: id.into(),
        name: id.into(),
        category: crate::media::MediaCategory::Image,
        description: String::new(),
        arch: arch.into(),
        flow_type: flow_type.into(),
        runtime: "comfyui".into(),
        source: crate::ipc::CatalogOrigin::Official,
        minimum_vram_gb: None,
        model_count: 1,
        models_ready: 1,
        total_size_bytes: None,
        local_size_bytes: 0,
        dir: String::new(),
        thumbnail_path: None,
        requires_hf_token: false,
        requires_civitai_token: false,
        license: None,
    }
}
