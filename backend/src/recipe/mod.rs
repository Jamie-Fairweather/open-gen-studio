//! Recipe Blueprints: compile Comfy API graphs at generate time.
//! See docs/contributing/adding-model-architectures.md.

mod arch;
mod arch_id;
mod controlnet;
mod controls;
mod defaults;
mod edit;
mod graph;
mod img2img;
mod inpaint;
mod layout;
mod lora;
mod profile;
pub mod segment;
mod style_reference;
mod upscale_tail;
mod values;

#[cfg(test)]
pub(crate) mod graph_check;
#[cfg(test)]
mod shipped_tests;
#[cfg(test)]
mod tests;

use crate::blueprints::ManifestFile;
use crate::media::MediaCategory;
use serde_json::Value;
use std::collections::HashMap;

pub use arch_id::RecipeArch;
#[cfg(test)]
pub(crate) use controlnet::CONTROLNET_MODELS_DIR;
pub use controlnet::{
    read_controlnet, set_controlnet_image, typescript_controlnet_consts, ArchControlNet,
    ControlNetMethod, ControlNetRequest, ControlType, CONTROLNET_KEY, MODEL_PATCHES_DIR,
};
pub(crate) use controls::{check_values, SEED_MAX};
pub use controls::{synthetic_controls, typescript_saved_default_ranges_const, SavedDefaultRange};
pub(crate) use defaults::manifest_size_caps;
#[cfg(test)]
pub(crate) use defaults::{arch_defaults, FALLBACK_SIZE_CAPS};
pub use defaults::{typescript_defaults_consts, ArchDefaults, SizeCaps, SIZE_CAP_STEPS};
pub(crate) use edit::edit_method;
pub use edit::EditMethod;
pub use img2img::{
    inpaint_output_size, read_img2img, set_img2img_image, set_img2img_mask,
    typescript_img2img_consts, Img2ImgRequest, RecipeFlow, IMG2IMG_DENOISE_DEFAULT,
    IMG2IMG_DENOISE_MIN, IMG2IMG_KEY,
};
pub use inpaint::{painted_box, typescript_inpaint_consts, InpaintArea, PixelBox};
pub use layout::{
    layout_labels, typescript_layout_consts, LayoutMethod, LayoutRequest, LAYOUT_KEY,
};
pub use profile::{arch_profile, loras_compatible, typescript_profiles_const, ArchProfile};
pub use style_reference::{
    read_style_reference, set_style_reference_image, typescript_style_reference_consts,
    StyleReference, StyleReferenceRequest, STYLE_REFERENCE_KEY,
};
pub(crate) use values::{main_model_sha256, value_f64, value_i64};

use arch::{
    compile_checkpoint, compile_chroma, compile_ernie_image, compile_flux, compile_flux2,
    compile_flux3, compile_ideogram4, compile_ideogram46, compile_krea2, compile_moss_image,
    compile_qwen_image, compile_qwen_image21, compile_sd35, compile_z_image,
};

/// Compile a Comfy API workflow from a recipe + live User Mode values.
///
/// The job's flow ([`RecipeFlow::of_job`]) picks what the graph starts from: empty noise
/// (txt2img), or the image `values.img2img` names (img2img, "Vary"), which a run stages into
/// ComfyUI first ([`set_img2img_image`]), or only part of that image when it has a painted
/// mask ([`set_img2img_mask`]) or an outpaint (inpaint, which comes back at the start image's
/// own size plus the outpaint, [`inpaint_output_size`]). An edit (the same image sent with
/// `edit` set) makes a new image from it as the prompt says, on archs that edit, at the
/// image's own shape ([`edit_output_size`]). A `values.controlnet` control image
/// (staged the same way, [`set_controlnet_image`]) steers the sampler on archs that take one,
/// and a `values.styleReference` picture ([`set_style_reference_image`]) lends it its look.
/// `values.layout` boxes ([`LayoutRequest`]) place labelled things where the user drew them,
/// on archs that read a layout.
/// Number settings are checked against the Blueprint's control ranges first
/// ([`check_values`]), so a negative seed or 0 steps fails here, not in ComfyUI.
pub fn compile(manifest: &ManifestFile, values: &HashMap<String, Value>) -> Result<Value, String> {
    check_makes_images(manifest)?;
    // Every arch compiler applies an img2img or inpaint request itself (`finish_recipe`), so
    // the flow only has to be one this compiler knows, with an image when it needs one.
    check_flow(manifest, values)?;
    compile_recipe(manifest, values)
}

/// The flow a generate of `manifest` compiles as ([`RecipeFlow::of_job`]), checked against
/// its arch: an inpaint (a Vary with a mask or an outpaint) needs an arch whose profile
/// takes one ([`ArchProfile::inpaint`]), an edit one whose profile edits
/// ([`ArchProfile::edit`]), and layout boxes one that reads them ([`ArchProfile::layout`]).
///
/// # Errors
/// When the flow is not supported, gets less than it needs, its arch can't inpaint or
/// edit, or its layout boxes are not valid or not read by its arch.
pub fn check_flow(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
) -> Result<RecipeFlow, String> {
    let flow = RecipeFlow::of_job(&manifest.flow_type, values)?;
    // An unknown arch is reported by the compile itself.
    if let Some(arch) = RecipeArch::parse(&manifest.arch) {
        let profile = arch_profile(arch);
        inpaint::check_inpaint(&profile, values)?;
        edit::check_edit(&profile, &manifest.flow_type, values)?;
        layout::check_layout(&profile, values)?;
    }
    Ok(flow)
}

/// The finished image's size for an edit of `manifest` the run has staged: the picture at
/// its own shape, scaled to about a megapixel. `None` for any other job.
pub fn edit_output_size(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
) -> Option<(u32, u32)> {
    let arch = RecipeArch::parse(&manifest.arch)?;
    edit::edit_output_size(&arch_profile(arch), &manifest.flow_type, values)
}

/// Whether a job of `manifest` with `values` is an edit whose graph itself puts back the
/// pixels the edit didn't change ([`EditMethod::restores_untouched`], Ideogram 4.6's
/// `Ideogram46Snapback`). Chat's "keep untouched areas" pass is not run on such an edit: it
/// would blend an already-restored picture a second time. `false` for any other job or a
/// Blueprint that can't edit.
pub fn edit_restores_untouched(manifest: &ManifestFile, values: &HashMap<String, Value>) -> bool {
    RecipeArch::parse(&manifest.arch).is_some_and(|arch| {
        edit::check_edit(&arch_profile(arch), &manifest.flow_type, values)
            .ok()
            .flatten()
            .is_some_and(EditMethod::restores_untouched)
    })
}

/// Error unless `manifest` is an image Blueprint: every arch compiler builds an image graph,
/// so a video or audio Blueprint has nothing to run it yet (and its output would be filed
/// under the wrong tab).
pub(crate) fn check_makes_images(manifest: &ManifestFile) -> Result<(), String> {
    match manifest.category {
        MediaCategory::Image => Ok(()),
        kind @ (MediaCategory::Video | MediaCategory::Audio) => Err(format!(
            "{} Blueprints can't generate yet: only image Blueprints run in this version.",
            kind.label()
        )),
    }
}

/// Compile `manifest`'s arch graph for `values`, whatever its flow.
fn compile_recipe(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
) -> Result<Value, String> {
    if manifest.arch.is_empty() {
        return Err("blueprint missing arch - only recipe blueprints are supported".into());
    }

    let Some(arch) = RecipeArch::parse(&manifest.arch) else {
        return Err(format!(
            "unsupported arch '{}' (supported: {})",
            manifest.arch,
            RecipeArch::supported_list()
        ));
    };

    check_values(manifest, values)?;

    let profile = arch_profile(arch);
    controlnet::check_controlnet(&profile, values)?;
    style_reference::check_style_reference(&profile, values)?;
    match arch {
        RecipeArch::ZImage => compile_z_image(manifest, values, &profile),
        RecipeArch::Krea2 => compile_krea2(manifest, values, &profile),
        RecipeArch::Flux => compile_flux(manifest, values, &profile),
        RecipeArch::Flux2 => compile_flux2(manifest, values, &profile),
        RecipeArch::Flux3 => compile_flux3(manifest, values, &profile),
        RecipeArch::Ideogram4 => compile_ideogram4(manifest, values, &profile),
        RecipeArch::Ideogram46 => compile_ideogram46(manifest, values, &profile),
        RecipeArch::QwenImage => compile_qwen_image(manifest, values, &profile),
        RecipeArch::Sd35 => compile_sd35(manifest, values, &profile),
        RecipeArch::Chroma => compile_chroma(manifest, values, &profile),
        RecipeArch::MossImage => compile_moss_image(manifest, values, &profile),
        RecipeArch::ErnieImage => compile_ernie_image(manifest, values, &profile),
        RecipeArch::QwenImage21 => compile_qwen_image21(manifest, values, &profile),
        RecipeArch::Sdxl | RecipeArch::Sd15 | RecipeArch::Pony | RecipeArch::Illustrious => {
            compile_checkpoint(manifest, values, &profile)
        }
    }
}

/// Read a generate's ControlNet request (`values.controlnet`) and the way `manifest`'s arch
/// takes one, so a queued job fails at once rather than when its turn comes. `None` when the
/// job has no control image.
///
/// # Errors
/// When the request is not valid, or the Blueprint's arch has no ControlNet support.
pub fn controlnet_request(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
) -> Result<Option<(ControlNetRequest, ArchControlNet)>, String> {
    if read_controlnet(values)?.is_none() {
        return Ok(None);
    }
    let arch = RecipeArch::parse(&manifest.arch)
        .ok_or_else(|| format!("unsupported arch '{}'", manifest.arch))?;
    controlnet::check_controlnet(&arch_profile(arch), values)
}

/// Read a generate's style reference (`values.styleReference`) and the way `manifest`'s arch
/// takes it, so a queued job fails at once rather than when its turn comes. `None` when the
/// job has none.
///
/// # Errors
/// When the request is not valid, or the Blueprint's arch takes no style reference.
pub fn style_reference_request(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
) -> Result<Option<(StyleReferenceRequest, StyleReference)>, String> {
    if read_style_reference(values)?.is_none() {
        return Ok(None);
    }
    let arch = RecipeArch::parse(&manifest.arch)
        .ok_or_else(|| format!("unsupported arch '{}'", manifest.arch))?;
    style_reference::check_style_reference(&arch_profile(arch), values)
}

/// Compile an Upscale job: load an existing image and run the upscale tail on it, with no
/// sampling. `values.upscale` must be resolved and name the image
/// ([`crate::upscale::set_source_image`]).
///
/// Ultimate SD Upscale refines each tile with the Blueprint's models, prompt and seed, so it
/// compiles the Blueprint's recipe (`manifest`, the one that made the image) and keeps only
/// the nodes the refine reads. A plain upscale model, SeedVR2 or SUPIR needs no Blueprint. The image
/// is refined as it is: an img2img start image, a ControlNet control image, a style
/// reference or layout boxes in the values (the image was made with one) are not used, and an
/// img2img-only Blueprint refines like any other.
///
/// # Errors
/// When `values.upscale` names no model or no image, when Ultimate SD Upscale is asked for
/// without a Blueprint, or when the Blueprint's recipe doesn't compile.
pub fn compile_upscale(
    manifest: Option<&ManifestFile>,
    values: &HashMap<String, Value>,
) -> Result<Value, String> {
    let opts = crate::upscale::parse_upscale_opts(values)
        .ok_or_else(|| "no upscale model to run".to_string())?;
    if opts.source_image.is_none() {
        return Err("no image to upscale".into());
    }
    match manifest {
        Some(manifest) if opts.usdu => {
            let mut values = values.clone();
            values.remove(IMG2IMG_KEY);
            values.remove(CONTROLNET_KEY);
            values.remove(STYLE_REFERENCE_KEY);
            values.remove(LAYOUT_KEY);
            compile_recipe(manifest, &values)
        }
        _ => upscale_tail::compile_image_upscale(values, &opts),
    }
}

/// Give every save node in a compiled graph the `filename_prefix` `{blueprint_id}_{job_id}`.
///
/// ComfyUI caches each node by its inputs. Two runs of the exact same graph (fixed seed, same
/// settings) would make it skip `SaveImage` and report the first run's file, which we already
/// moved to the gallery and deleted, so `/view` fails. A per-job prefix makes every job's save
/// node new (only the save re-runs; the sampled image still comes from the cache) and makes
/// stray files in `ComfyUI/output` traceable to their job.
pub fn stamp_output_prefix(workflow: &mut Value, blueprint_id: &str, job_id: &str) {
    let prefix = format!("{blueprint_id}_{job_id}");
    let Some(nodes) = workflow.as_object_mut() else {
        return;
    };
    for node in nodes.values_mut() {
        if let Some(slot) = node
            .get_mut("inputs")
            .and_then(|inputs| inputs.get_mut("filename_prefix"))
        {
            if slot.is_string() {
                *slot = Value::String(prefix.clone());
            }
        }
    }
}
