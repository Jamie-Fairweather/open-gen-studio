//! Edit ("edit with words"): make a new picture from a source picture and an instruction in
//! the prompt ("make the sky purple"), keeping what the instruction doesn't touch.
//!
//! An edit is not a Vary: the source picture is not encoded as a start latent and partly
//! redrawn. The new picture is sampled from noise at the source's own shape, and the source
//! goes into the conditioning as a reference the model edits from. Which way an arch takes a
//! reference is a fact of its profile ([`super::ArchProfile::edit`]); archs without one
//! refuse an edit job. The Studio sends the source as a Vary start image with `edit` set
//! ([`super::Img2ImgRequest::edit`]), so it is picked, staged into ComfyUI and recorded on
//! the new image the same way. Some archs edit only with a model trained to
//! ([`super::ArchProfile::edit_needs_edit_flow`]): there only an edit Blueprint (`flowType`
//! `edit`) edits.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::controlnet::read_controlnet;
use super::graph::{is_linked, link_from_input};
use super::img2img::{read_img2img, staged_size, staged_start_image, RecipeFlow};
use super::inpaint::{insert_node, Link};
use super::upscale_tail::{RecipeWiring, UsduSampling};
use super::ArchProfile;

/// How an arch edits a picture, and so which nodes the graph uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EditMethod {
    /// Flux.2: the picture, scaled to about a megapixel and VAE-encoded, is added to the
    /// positive conditioning with core `ReferenceLatent`, and the new image is sampled from
    /// an `EmptyFlux2LatentImage` at the scaled picture's size (Comfy-Org's
    /// `image_flux2` template).
    ReferenceLatent,
    /// FLUX 3 Image Klein: core `ReferenceMultiLatent` scales the picture to about a
    /// megapixel ("resize"), VAE-encodes it and adds it to the positive and negative
    /// conditioning, and the sampler starts from its `empty_latent` (the picture's latent
    /// times zero), so the new image takes the scaled picture's size (Comfy-Org's
    /// `image_flux3_klein_distilled_image_edit` template). Needs a `KSampler` graph.
    ReferenceMultiLatent,
    /// Qwen-Image-Edit: `FluxKontextImageScale` scales the picture to the Kontext size
    /// nearest its shape; core `TextEncodeQwenImageEditPlus` re-encodes the prompt and the
    /// negative with it (as a vision input and a reference latent), each through
    /// `FluxKontextMultiReferenceLatentMethod` ("index_timestep_zero"); the sampler starts
    /// from the scaled picture's latent at full denoise, with `CFGNorm` on its model
    /// (Comfy-Org's `image_qwen_image_edit_2511` template). Needs a `KSampler` graph whose
    /// prompt is a `CLIPTextEncode`.
    QwenImageEditPlus,
    /// Ideogram 4.6: `ResizeImageMaskNode` stretches the picture down to whole 32-pixel
    /// cells ("stretch to multiple"); core `ReferenceMultiLatent` VAE-encodes it at that size
    /// ("keep resolution") onto the guider's conditioning, the sampler starts from its
    /// `empty_latent` and the scheduler takes the stretched size (`GetImageSize`). After the
    /// decode, `Ideogram46Snapback` scales the new image back to the picture's own size and
    /// puts back every pixel the edit didn't change (Comfy-Org's
    /// `image_ideogram_4_6_image_edit` template). Needs a guider graph.
    ReferenceMultiLatentSnapback,
}

impl EditMethod {
    /// The finished image's size for a picture of `(width, height)`, as the method's graph
    /// scales it; `None` when a side would round to nothing.
    fn output_size(self, (width, height): (u32, u32)) -> Option<(u32, u32)> {
        match self {
            // `EmptyFlux2LatentImage` makes a latent of `width // 16` by `height // 16`, and
            // the Flux.2 VAE that `ReferenceMultiLatent` encodes with crops a picture to
            // whole 16-pixel cells.
            EditMethod::ReferenceLatent | EditMethod::ReferenceMultiLatent => {
                let (width, height) = scaled_to_total_pixels((width, height));
                let snap = |side: u32| Some(side / 16 * 16).filter(|s| *s > 0);
                Some((snap(width)?, snap(height)?))
            }
            // Every Kontext size is whole 16-pixel cells, which the Qwen Image VAE keeps.
            EditMethod::QwenImageEditPlus => kontext_size((width, height)),
            // `Ideogram46Snapback` scales an image of the stretched size back to the
            // picture's, unless a side was under one cell: the stretch makes that side a
            // whole cell, which no longer matches, and the snapback passes the image through.
            EditMethod::ReferenceMultiLatentSnapback => {
                if width == 0 || height == 0 {
                    return None;
                }
                if width >= SNAP_MULTIPLE && height >= SNAP_MULTIPLE {
                    return Some((width, height));
                }
                Some((stretched_side(width), stretched_side(height)))
            }
        }
    }

    /// The graph itself puts back the pixels the edit didn't change (`Ideogram46Snapback`),
    /// against the picture it edited. Chat's "keep untouched areas" pass is then not run on
    /// top ([`crate::recipe::edit_restores_untouched`]).
    pub(crate) fn restores_untouched(self) -> bool {
        matches!(self, EditMethod::ReferenceMultiLatentSnapback)
    }
}

/// `ImageScaleToTotalPixels` method a reference picture is scaled with (the template's).
const EDIT_SCALE_METHOD: &str = "lanczos";
/// Size a reference picture is scaled to, in megapixels (the template's 1).
const EDIT_REFERENCE_MEGAPIXELS: f64 = 1.0;
/// `ImageScaleToTotalPixels` `resolution_steps`: the template rounds each side to whole
/// pixels. `ReferenceMultiLatent`'s "resize" rounds the same way.
const EDIT_RESOLUTION_STEPS: u32 = 1;
/// `ReferenceMultiLatent`'s `resolution` choice that scales each picture to
/// [`EDIT_REFERENCE_MEGAPIXELS`] (the FLUX 3 template's).
const MULTI_LATENT_RESOLUTION: &str = "resize";

/// `FluxKontextMultiReferenceLatentMethod`'s method for Qwen-Image-Edit's reference picture
/// (the 2511 template's).
const QWEN_EDIT_REFERENCE_METHOD: &str = "index_timestep_zero";
/// `CFGNorm` strength on a Qwen-Image-Edit model (the 2511 template's).
const QWEN_EDIT_CFG_NORM: f64 = 1.0;
/// Pictures `TextEncodeQwenImageEditPlus` reads (`image1` to `image3`).
const QWEN_EDIT_MAX_PICTURES: usize = 3;

/// `FluxKontextImageScale`'s sizes (ComfyUI's `PREFERRED_KONTEXT_RESOLUTIONS`, in its
/// order): a picture is scaled to the one nearest its aspect ratio.
const KONTEXT_SIZES: [(u32, u32); 17] = [
    (672, 1568),
    (688, 1504),
    (720, 1456),
    (752, 1392),
    (800, 1328),
    (832, 1248),
    (880, 1184),
    (944, 1104),
    (1024, 1024),
    (1104, 944),
    (1184, 880),
    (1248, 832),
    (1328, 800),
    (1392, 752),
    (1456, 720),
    (1504, 688),
    (1568, 672),
];

/// `ReferenceMultiLatent`'s `resolution` choice that encodes each picture at its own size
/// (the Ideogram 4.6 template's).
const MULTI_LATENT_KEEP_SIZE: &str = "keep resolution";
/// Grid an Ideogram 4.6 reference picture is stretched to, in pixels: the template's
/// `ResizeImageMaskNode` "stretch to multiple", and the grid `Ideogram46Snapback` scales back
/// from.
const SNAP_MULTIPLE: u32 = 32;
/// `ResizeImageMaskNode` method the picture is stretched with (the template's).
const SNAP_SCALE_METHOD: &str = "lanczos";
/// `Ideogram46Snapback` `change_threshold` (the template's, and the node's default): a pixel
/// whose blurred mean RGB moved less than this (0-255) is put back.
const SNAPBACK_CHANGE_THRESHOLD: f64 = 15.0;
/// `Ideogram46Snapback` `blur` (the template's): the Gaussian sigma the difference is
/// blurred with before the threshold.
const SNAPBACK_BLUR: f64 = 8.0;
/// `Ideogram46Snapback` `feather` (the template's): how many pixels the blend from the
/// changed areas back to the picture runs over.
const SNAPBACK_FEATHER: f64 = 60.0;
/// `Ideogram46Snapback` `shade_match` (the template's): match the edit's colours to the
/// picture just outside the changed areas.
const SNAPBACK_SHADE_MATCH: bool = true;

/// First node id an edit adds (style references start at 500).
const EDIT_FIRST_NODE: u64 = 600;

/// The way a Blueprint of `profile`'s arch and `flow_type` edits a picture, whatever the job
/// asks: the capability half of [`check_edit`], which Chat also uses to find the Blueprints
/// that can edit (`chat::choice::edit_supported`).
///
/// # Errors
/// When the arch can't edit, or edits only with a model trained to
/// ([`ArchProfile::edit_needs_edit_flow`]) and this is no edit Blueprint.
pub(crate) fn edit_method(profile: &ArchProfile, flow_type: &str) -> Result<EditMethod, String> {
    let method = profile.edit.ok_or_else(|| {
        format!(
            "Edit doesn't work with {} models yet. Switch the picture back to Vary, or pick a Blueprint that can edit.",
            profile.label
        )
    })?;
    if profile.edit_needs_edit_flow && RecipeFlow::parse(flow_type) != Some(RecipeFlow::Edit) {
        return Err(format!(
            "This {} Blueprint can't edit: only one made to edit can. Switch the picture back to Vary, or pick a Blueprint that can edit.",
            profile.label
        ));
    }
    Ok(method)
}

/// The way a Blueprint of `profile`'s arch and `flow_type` edits, when `values` asks for an
/// edit; `None` when it doesn't.
///
/// # Errors
/// When `values.img2img` is not valid, the Blueprint can't edit (its arch can't, or edits
/// only with a model trained to and it is no edit Blueprint), or the job also sends a
/// ControlNet image (which is scaled to the job's size, not the edited picture's).
pub(crate) fn check_edit(
    profile: &ArchProfile,
    flow_type: &str,
    values: &HashMap<String, Value>,
) -> Result<Option<EditMethod>, String> {
    if !read_img2img(values)?.is_some_and(|r| r.edit) {
        return Ok(None);
    }
    let method = edit_method(profile, flow_type)?;
    if read_controlnet(values)?.is_some() {
        return Err(
            "Edit can't use a ControlNet image yet. Remove it, or switch the picture back to Vary."
                .into(),
        );
    }
    Ok(Some(method))
}

/// Make the graph edit the job's picture, when it is an edit of a Blueprint of `flow_type`
/// ([`check_edit`]): load each reference picture (one for now) and add it to the
/// conditioning the sampler reads, the arch's way ([`EditMethod`]), and sample the new image
/// at the first picture's scaled size (which Ideogram 4.6's snapback scales back to the
/// picture's own). Any other job's graph is returned unchanged.
///
/// Runs last, after the LoRAs (a guider it copies keeps the LoRA'd model) and the upscale
/// tail: Ultimate SD Upscale refines each tile with the plain conditioning, as it does
/// without a style reference's picture, so a tile is never steered toward the whole picture.
///
/// # Errors
/// When the request is not valid or not staged, the arch can't edit, or the wiring names a
/// missing node.
pub(crate) fn finish_with_edit(
    mut graph: Value,
    values: &HashMap<String, Value>,
    flow_type: &str,
    profile: &ArchProfile,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    let Some(method) = check_edit(profile, flow_type, values)? else {
        return Ok(graph);
    };
    let references = [staged_start_image(values)?];
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;
    match method {
        EditMethod::ReferenceLatent => reference_latent_edit(obj, wiring, &references)?,
        EditMethod::ReferenceMultiLatent => reference_multi_latent_edit(obj, wiring, &references)?,
        EditMethod::QwenImageEditPlus => qwen_image_edit_plus(obj, wiring, &references)?,
        EditMethod::ReferenceMultiLatentSnapback => {
            reference_multi_latent_snapback(obj, wiring, &references)?
        }
    }
    Ok(graph)
}

/// Ideogram 4.6: load each picture in `references` (files in ComfyUI's input folder) and
/// stretch it down to whole [`SNAP_MULTIPLE`] cells; one `ReferenceMultiLatent` encodes them
/// at that size (with the graph's VAE: without one it would quietly ignore them) onto the
/// guider's conditioning. The sampler starts from its `empty_latent` in place of the empty
/// latent, which is dropped, and the scheduler takes the first picture's stretched size.
/// `Ideogram46Snapback` then stands in the decode's place, so the save and the upscale tail
/// read the new image scaled back to the first picture's size, with the pixels the edit
/// didn't change put back from it.
fn reference_multi_latent_snapback(
    obj: &mut Map<String, Value>,
    wiring: &RecipeWiring,
    references: &[String],
) -> Result<(), String> {
    if !matches!(wiring.sampling, UsduSampling::Guider(_)) {
        return Err("Ideogram 4.6 edits need a guider graph".into());
    }
    let (target, input) = sampler_conditioning(obj, wiring)?;
    let (positive, positive_slot) = link_from_input(obj, &target, input)?;
    let mut inputs = Map::new();
    inputs.insert("positive".into(), json!([positive, positive_slot]));
    inputs.insert("vae".into(), json!([wiring.vae.0, wiring.vae.1]));
    inputs.insert("resolution".into(), json!(MULTI_LATENT_KEEP_SIZE));
    let mut first: Option<(String, String)> = None;
    for (i, image) in references.iter().enumerate() {
        let load = insert_node(
            obj,
            EDIT_FIRST_NODE,
            json!({ "class_type": "LoadImage", "inputs": { "image": image } }),
        );
        let stretched = insert_node(
            obj,
            EDIT_FIRST_NODE,
            json!({
                "class_type": "ResizeImageMaskNode",
                "inputs": {
                    "input": [load, 0],
                    "resize_type": "stretch to multiple",
                    "resize_type.multiple": SNAP_MULTIPLE,
                    "scale_method": SNAP_SCALE_METHOD
                }
            }),
        );
        inputs.insert(format!("images.image{i}"), json!([stretched, 0]));
        first.get_or_insert((load, stretched));
    }
    let (picture, stretched) = first.ok_or_else(|| "an edit needs a picture".to_string())?;
    let reference = insert_node(
        obj,
        EDIT_FIRST_NODE,
        json!({ "class_type": "ReferenceMultiLatent", "inputs": inputs }),
    );
    node_inputs(obj, &target)?.insert(input.into(), json!([reference, 0]));
    node_inputs(obj, wiring.sampler_id)?.insert("latent_image".into(), json!([reference, 2]));
    if !is_linked(obj, wiring.latent_id) {
        obj.remove(wiring.latent_id);
    }
    let size = insert_node(
        obj,
        EDIT_FIRST_NODE,
        json!({ "class_type": "GetImageSize", "inputs": { "image": [stretched, 0] } }),
    );
    let (scheduler, _) = link_from_input(obj, wiring.sampler_id, "sigmas")?;
    link_size(obj, &scheduler, &size)?;

    // The decode moves to a new id and the snapback takes its place (same IMAGE at output
    // 0), so everything that read the decode reads the snapped-back image.
    let decode = obj
        .remove(wiring.decode_id)
        .ok_or_else(|| format!("missing decode node {} for an edit", wiring.decode_id))?;
    let decoded = insert_node(obj, EDIT_FIRST_NODE, decode);
    obj.insert(
        wiring.decode_id.to_string(),
        json!({
            "class_type": "Ideogram46Snapback",
            "inputs": {
                "image": [decoded, 0],
                "reference": [picture, 0],
                "change_threshold": SNAPBACK_CHANGE_THRESHOLD,
                "blur": SNAPBACK_BLUR,
                "feather": SNAPBACK_FEATHER,
                "shade_match": SNAPBACK_SHADE_MATCH
            }
        }),
    );
    Ok(())
}

/// Link node `id`'s `width` and `height` to the `GetImageSize` node `size`, when it has
/// both.
fn link_size(obj: &mut Map<String, Value>, id: &str, size: &str) -> Result<(), String> {
    let inputs = node_inputs(obj, id)?;
    if inputs.contains_key("width") && inputs.contains_key("height") {
        inputs.insert("width".into(), json!([size, 0]));
        inputs.insert("height".into(), json!([size, 1]));
    }
    Ok(())
}

/// Qwen-Image-Edit: scale the first picture in `references` (files in ComfyUI's input
/// folder) with `FluxKontextImageScale`, re-encode the `KSampler`'s prompt and negative
/// with the pictures ([`encode_with_pictures`]), start the sampler from the scaled
/// picture's latent and put `CFGNorm` on its model. A zeroed negative (CFG 1) zeroes the
/// new prompt instead. The plain encodes and the empty latent are dropped unless something
/// else (Ultimate SD Upscale) still reads them.
fn qwen_image_edit_plus(
    obj: &mut Map<String, Value>,
    wiring: &RecipeWiring,
    references: &[String],
) -> Result<(), String> {
    if !matches!(wiring.sampling, UsduSampling::KSampler { .. }) {
        return Err("Qwen Image edits need a KSampler graph".into());
    }
    if references.is_empty() {
        return Err("an edit needs a picture".into());
    }
    if references.len() > QWEN_EDIT_MAX_PICTURES {
        return Err(format!(
            "a Qwen Image edit takes at most {QWEN_EDIT_MAX_PICTURES} pictures"
        ));
    }
    let sampler = wiring.sampler_id;
    let mut pictures: Vec<Link> = Vec::new();
    for image in references {
        let load = insert_node(
            obj,
            EDIT_FIRST_NODE,
            json!({ "class_type": "LoadImage", "inputs": { "image": image } }),
        );
        pictures.push((load, 0));
    }
    // The template scales only the first picture; the encode scales each picture itself.
    let scaled = insert_node(
        obj,
        EDIT_FIRST_NODE,
        json!({
            "class_type": "FluxKontextImageScale",
            "inputs": { "image": [pictures[0].0, pictures[0].1] }
        }),
    );
    pictures[0] = (scaled.clone(), 0);

    let (positive, _) = link_from_input(obj, sampler, "positive")?;
    let (negative, _) = link_from_input(obj, sampler, "negative")?;
    let edit_positive = encode_with_pictures(obj, &positive, &pictures, wiring)?;
    let zeroes_positive =
        link_from_input(obj, &negative, "conditioning").ok() == Some((positive.clone(), 0));
    let edit_negative = match class_of(obj, &negative) {
        Some("CLIPTextEncode") => encode_with_pictures(obj, &negative, &pictures, wiring)?,
        Some("ConditioningZeroOut") if zeroes_positive => insert_node(
            obj,
            EDIT_FIRST_NODE,
            json!({
                "class_type": "ConditioningZeroOut",
                "inputs": { "conditioning": [edit_positive, 0] }
            }),
        ),
        _ => {
            return Err(format!(
                "the sampler's negative {negative} is no text encode or zeroed prompt"
            ))
        }
    };
    let encoded = insert_node(
        obj,
        EDIT_FIRST_NODE,
        json!({
            "class_type": "VAEEncode",
            "inputs": { "pixels": [scaled, 0], "vae": [wiring.vae.0, wiring.vae.1] }
        }),
    );
    let (model, model_slot) = link_from_input(obj, sampler, "model")?;
    let norm = insert_node(
        obj,
        EDIT_FIRST_NODE,
        json!({
            "class_type": "CFGNorm",
            "inputs": { "model": [model, model_slot], "strength": QWEN_EDIT_CFG_NORM }
        }),
    );
    let sampler_inputs = node_inputs(obj, sampler)?;
    sampler_inputs.insert("model".into(), json!([norm, 0]));
    sampler_inputs.insert("positive".into(), json!([edit_positive, 0]));
    sampler_inputs.insert("negative".into(), json!([edit_negative, 0]));
    sampler_inputs.insert("latent_image".into(), json!([encoded, 0]));
    // The old negative first: a zeroed one reads the old prompt.
    for id in [negative, positive, wiring.latent_id.to_string()] {
        if !is_linked(obj, &id) {
            obj.remove(&id);
        }
    }
    Ok(())
}

/// Re-encode the text of `CLIPTextEncode` node `encode` with `pictures` through
/// `TextEncodeQwenImageEditPlus` (same CLIP, the graph's VAE) and
/// `FluxKontextMultiReferenceLatentMethod`; returns the method node's id.
fn encode_with_pictures(
    obj: &mut Map<String, Value>,
    encode: &str,
    pictures: &[Link],
    wiring: &RecipeWiring,
) -> Result<String, String> {
    if class_of(obj, encode) != Some("CLIPTextEncode") {
        return Err(format!(
            "the sampler's prompt {encode} is no CLIPTextEncode"
        ));
    }
    let inputs = node_inputs(obj, encode)?;
    let text = inputs.get("text").cloned().unwrap_or(json!(""));
    let clip = inputs
        .get("clip")
        .cloned()
        .ok_or_else(|| format!("text encode {encode} has no clip"))?;
    let mut encode_inputs = Map::new();
    encode_inputs.insert("clip".into(), clip);
    encode_inputs.insert("prompt".into(), text);
    encode_inputs.insert("vae".into(), json!([wiring.vae.0, wiring.vae.1]));
    for (i, (picture, slot)) in pictures.iter().enumerate() {
        encode_inputs.insert(format!("image{}", i + 1), json!([picture, slot]));
    }
    let with_pictures = insert_node(
        obj,
        EDIT_FIRST_NODE,
        json!({ "class_type": "TextEncodeQwenImageEditPlus", "inputs": encode_inputs }),
    );
    Ok(insert_node(
        obj,
        EDIT_FIRST_NODE,
        json!({
            "class_type": "FluxKontextMultiReferenceLatentMethod",
            "inputs": {
                "conditioning": [with_pictures, 0],
                "reference_latents_method": QWEN_EDIT_REFERENCE_METHOD
            }
        }),
    ))
}

/// The `class_type` of node `id`, if it is in the graph.
fn class_of<'a>(obj: &'a Map<String, Value>, id: &str) -> Option<&'a str> {
    obj.get(id)?.get("class_type")?.as_str()
}

/// Load each picture in `references` (files in ComfyUI's input folder) into one
/// `ReferenceMultiLatent`, which scales and encodes them onto the `KSampler`'s positive and
/// negative conditioning, and start the sampler from its `empty_latent` in place of the
/// empty latent, which nothing reads any more and is dropped.
fn reference_multi_latent_edit(
    obj: &mut Map<String, Value>,
    wiring: &RecipeWiring,
    references: &[String],
) -> Result<(), String> {
    if !matches!(wiring.sampling, UsduSampling::KSampler { .. }) {
        return Err("ReferenceMultiLatent edits need a KSampler graph".into());
    }
    if references.is_empty() {
        return Err("an edit needs a picture".into());
    }
    let sampler = wiring.sampler_id;
    let (positive, positive_slot) = link_from_input(obj, sampler, "positive")?;
    let (negative, negative_slot) = link_from_input(obj, sampler, "negative")?;
    let mut inputs = Map::new();
    inputs.insert("positive".into(), json!([positive, positive_slot]));
    inputs.insert("negative".into(), json!([negative, negative_slot]));
    inputs.insert("vae".into(), json!([wiring.vae.0, wiring.vae.1]));
    inputs.insert("resolution".into(), json!(MULTI_LATENT_RESOLUTION));
    inputs.insert(
        "resolution.megapixels".into(),
        json!(EDIT_REFERENCE_MEGAPIXELS),
    );
    for (i, image) in references.iter().enumerate() {
        let load = insert_node(
            obj,
            EDIT_FIRST_NODE,
            json!({ "class_type": "LoadImage", "inputs": { "image": image } }),
        );
        inputs.insert(format!("images.image{i}"), json!([load, 0]));
    }
    let reference = insert_node(
        obj,
        EDIT_FIRST_NODE,
        json!({ "class_type": "ReferenceMultiLatent", "inputs": inputs }),
    );
    let sampler_inputs = node_inputs(obj, sampler)?;
    sampler_inputs.insert("positive".into(), json!([reference, 0]));
    sampler_inputs.insert("negative".into(), json!([reference, 1]));
    sampler_inputs.insert("latent_image".into(), json!([reference, 2]));
    if !is_linked(obj, wiring.latent_id) {
        obj.remove(wiring.latent_id);
    }
    Ok(())
}

/// Chain one `ReferenceLatent` per picture in `references` (files in ComfyUI's input folder)
/// onto the sampler's positive conditioning, each picture `LoadImage` ->
/// `ImageScaleToTotalPixels` -> `VAEEncode`, and size the empty latent and the scheduler to
/// the first picture as scaled (`GetImageSize`).
fn reference_latent_edit(
    obj: &mut Map<String, Value>,
    wiring: &RecipeWiring,
    references: &[String],
) -> Result<(), String> {
    let (target, input) = sampler_conditioning(obj, wiring)?;
    let mut conditioning: Link = link_from_input(obj, &target, input)?;
    let mut size: Option<String> = None;
    for image in references {
        let load = insert_node(
            obj,
            EDIT_FIRST_NODE,
            json!({ "class_type": "LoadImage", "inputs": { "image": image } }),
        );
        let scaled = insert_node(
            obj,
            EDIT_FIRST_NODE,
            json!({
                "class_type": "ImageScaleToTotalPixels",
                "inputs": {
                    "upscale_method": EDIT_SCALE_METHOD,
                    "megapixels": EDIT_REFERENCE_MEGAPIXELS,
                    "resolution_steps": EDIT_RESOLUTION_STEPS,
                    "image": [load, 0]
                }
            }),
        );
        if size.is_none() {
            size = Some(insert_node(
                obj,
                EDIT_FIRST_NODE,
                json!({ "class_type": "GetImageSize", "inputs": { "image": [scaled, 0] } }),
            ));
        }
        let encoded = insert_node(
            obj,
            EDIT_FIRST_NODE,
            json!({
                "class_type": "VAEEncode",
                "inputs": {
                    "pixels": [scaled, 0],
                    "vae": [wiring.vae.0, wiring.vae.1]
                }
            }),
        );
        let reference = insert_node(
            obj,
            EDIT_FIRST_NODE,
            json!({
                "class_type": "ReferenceLatent",
                "inputs": {
                    "conditioning": [conditioning.0, conditioning.1],
                    "latent": [encoded, 0]
                }
            }),
        );
        conditioning = (reference, 0);
    }
    node_inputs(obj, &target)?.insert(input.into(), json!([conditioning.0, conditioning.1]));

    let size = size.ok_or_else(|| "an edit needs a picture".to_string())?;
    let mut sized = vec![wiring.latent_id.to_string()];
    if let Ok((scheduler, _)) = link_from_input(obj, wiring.sampler_id, "sigmas") {
        sized.push(scheduler);
    }
    for id in sized {
        link_size(obj, &id, &size)?;
    }
    Ok(())
}

/// The node and input that hold the positive conditioning the image's sampler reads: a
/// `KSampler`'s `positive`, or its guider's `conditioning` (`positive` on a `CFGGuider`,
/// as Flux.2 [klein] uses, or a two-model guider). A guider the upscale tail also reads is copied for the sampler first, so only
/// the image's own sampling gets what is chained onto it.
fn sampler_conditioning(
    obj: &mut Map<String, Value>,
    wiring: &RecipeWiring,
) -> Result<(String, &'static str), String> {
    if let UsduSampling::KSampler { .. } = wiring.sampling {
        return Ok((wiring.sampler_id.to_string(), "positive"));
    }
    let (mut guider, _) = link_from_input(obj, wiring.sampler_id, "guider")?;
    let shared = obj.iter().any(|(id, node)| {
        id != wiring.sampler_id
            && node
                .get("inputs")
                .and_then(Value::as_object)
                .is_some_and(|inputs| {
                    inputs
                        .values()
                        .any(|v| v.as_array().and_then(|a| a.first()?.as_str()) == Some(&guider))
                })
    });
    if shared {
        let copy = obj
            .get(&guider)
            .cloned()
            .ok_or_else(|| format!("missing guider node {guider} for an edit"))?;
        guider = insert_node(obj, EDIT_FIRST_NODE, copy);
        node_inputs(obj, wiring.sampler_id)?.insert("guider".into(), json!([guider, 0]));
    }
    let input = if node_inputs(obj, &guider)?.contains_key("conditioning") {
        "conditioning"
    } else {
        "positive"
    };
    Ok((guider, input))
}

/// The `inputs` object of node `id`.
fn node_inputs<'a>(
    obj: &'a mut Map<String, Value>,
    id: &str,
) -> Result<&'a mut Map<String, Value>, String> {
    obj.get_mut(id)
        .and_then(|n| n.get_mut("inputs"))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| format!("node {id} has no inputs"))
}

/// The finished image's size for an edit job the run has staged on a Blueprint of
/// `profile`'s arch and `flow_type`: the picture as the arch's graph scales it (to
/// [`EDIT_REFERENCE_MEGAPIXELS`] on the latent's grid, or to the nearest Kontext size), or
/// at its own size where the graph scales the new image back (Ideogram 4.6).
/// `None` for any other job, a Blueprint that can't edit, or when the picture's size was not
/// staged.
pub(crate) fn edit_output_size(
    profile: &ArchProfile,
    flow_type: &str,
    values: &HashMap<String, Value>,
) -> Option<(u32, u32)> {
    let method = check_edit(profile, flow_type, values).ok().flatten()?;
    method.output_size(staged_size(values)?)
}

/// The size ComfyUI's `FluxKontextImageScale` scales a `(width, height)` picture to: the
/// [`KONTEXT_SIZES`] entry nearest its aspect ratio, the first of a tie (Python's `min` over
/// `(distance, width, height)`, and the list runs by width). `None` for an empty picture.
fn kontext_size((width, height): (u32, u32)) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let aspect = f64::from(width) / f64::from(height);
    let distance = |(w, h): (u32, u32)| (aspect - f64::from(w) / f64::from(h)).abs();
    KONTEXT_SIZES.into_iter().reduce(|best, size| {
        if distance(size) < distance(best) {
            size
        } else {
            best
        }
    })
}

/// A picture side as `ResizeImageMaskNode` "stretch to multiple" sets it: down to whole
/// [`SNAP_MULTIPLE`] cells, and at least one cell.
fn stretched_side(side: u32) -> u32 {
    (side / SNAP_MULTIPLE * SNAP_MULTIPLE).max(SNAP_MULTIPLE)
}

/// `(width, height)` as ComfyUI's `ImageScaleToTotalPixels` scales it to
/// [`EDIT_REFERENCE_MEGAPIXELS`] in steps of [`EDIT_RESOLUTION_STEPS`]: Python's `round`,
/// which takes a tie to the even side.
fn scaled_to_total_pixels((width, height): (u32, u32)) -> (u32, u32) {
    let total = EDIT_REFERENCE_MEGAPIXELS * 1024.0 * 1024.0;
    let scale = (total / (f64::from(width) * f64::from(height))).sqrt();
    let steps = f64::from(EDIT_RESOLUTION_STEPS);
    let side = |n: u32| ((f64::from(n) * scale / steps).round_ties_even() * steps) as u32;
    (side(width), side(height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{arch_profile, set_img2img_image, RecipeArch, IMG2IMG_KEY};

    fn edit(request: Value) -> HashMap<String, Value> {
        HashMap::from([(IMG2IMG_KEY.to_string(), request)])
    }

    #[test]
    fn only_archs_that_edit_take_an_edit() {
        let values = edit(json!({ "path": "C:/gallery/a.png", "edit": true }));
        for arch in RecipeArch::ALL {
            let profile = arch_profile(*arch);
            // An edit Blueprint edits wherever its arch can.
            let checked = check_edit(&profile, "edit", &values);
            match profile.edit {
                Some(method) => assert_eq!(checked, Ok(Some(method)), "{arch}"),
                None => {
                    let err = checked.unwrap_err();
                    assert!(err.contains("Edit doesn't work with"), "{arch}: {err}");
                    assert!(err.contains(profile.label), "{arch}: {err}");
                }
            }
            // Any other Blueprint only where the arch's text-to-image models edit too.
            for flow in ["", "txt2img", "img2img"] {
                let checked = check_edit(&profile, flow, &values);
                match profile.edit {
                    Some(method) if !profile.edit_needs_edit_flow => {
                        assert_eq!(checked, Ok(Some(method)), "{arch} {flow}");
                    }
                    Some(_) => {
                        let err = checked.unwrap_err();
                        assert!(err.contains("only one made to edit"), "{arch}: {err}");
                        assert!(err.contains(profile.label), "{arch}: {err}");
                    }
                    None => assert!(checked.is_err(), "{arch} {flow}"),
                }
            }
            // A Vary and a generate from noise are no edit, on any arch.
            for flow in ["txt2img", "edit"] {
                assert_eq!(
                    check_edit(&profile, flow, &HashMap::new()),
                    Ok(None),
                    "{arch}"
                );
                let vary = edit(json!({ "path": "a.png" }));
                assert_eq!(check_edit(&profile, flow, &vary), Ok(None), "{arch}");
            }
        }
    }

    #[test]
    fn an_edit_takes_no_controlnet_image() {
        let mut values = edit(json!({ "path": "a.png", "edit": true }));
        values.insert(
            "controlnet".into(),
            json!({ "path": "c.png", "controlType": "depth", "model": "d.safetensors" }),
        );
        let err = check_edit(&arch_profile(RecipeArch::Flux2), "txt2img", &values).unwrap_err();
        assert!(err.contains("can't use a ControlNet image"), "{err}");
    }

    #[test]
    fn the_size_follows_image_scale_to_total_pixels() {
        // Comfy-Org's template picture: 1248 x 832 is already about a megapixel.
        assert_eq!(scaled_to_total_pixels((1248, 832)), (1254, 836));
        assert_eq!(scaled_to_total_pixels((1024, 1024)), (1024, 1024));
        assert_eq!(scaled_to_total_pixels((4000, 3000)), (1182, 887));
        assert_eq!(scaled_to_total_pixels((512, 512)), (1024, 1024));

        let flux2 = arch_profile(RecipeArch::Flux2);
        let mut values = edit(json!({ "path": "C:/gallery/a.png", "edit": true }));
        // Not staged yet: nothing to measure.
        assert_eq!(edit_output_size(&flux2, "txt2img", &values), None);
        set_img2img_image(&mut values, "oga_img2img_1.png", (4000, 3000)).unwrap();
        // 1182 x 887 on Flux.2's 16-pixel latent grid.
        assert_eq!(
            edit_output_size(&flux2, "txt2img", &values),
            Some((1168, 880))
        );
        // FLUX 3's ReferenceMultiLatent "resize" rounds alike, and its Flux.2 VAE crops the
        // picture it encodes to whole 16-pixel cells.
        assert_eq!(
            edit_output_size(&arch_profile(RecipeArch::Flux3), "txt2img", &values),
            Some((1168, 880))
        );
        // Another arch can't edit; a Vary keeps the job's size.
        assert_eq!(
            edit_output_size(&arch_profile(RecipeArch::Sdxl), "txt2img", &values),
            None
        );
        values.get_mut(IMG2IMG_KEY).unwrap()["edit"] = json!(false);
        assert_eq!(edit_output_size(&flux2, "txt2img", &values), None);
    }

    #[test]
    fn an_ideogram46_edit_keeps_the_picture_size() {
        let method = EditMethod::ReferenceMultiLatentSnapback;
        // Sampled on the 32-pixel grid (800 x 576 here) and scaled back by the snapback.
        assert_eq!(method.output_size((800, 600)), Some((800, 600)));
        assert_eq!(method.output_size((1440, 1440)), Some((1440, 1440)));
        assert_eq!(method.output_size((4000, 3000)), Some((4000, 3000)));
        // A side under one cell is stretched to a whole cell, which no longer matches the
        // picture, so the snapback passes the image through at that size.
        assert_eq!(stretched_side(20), 32);
        assert_eq!(stretched_side(100), 96);
        assert_eq!(method.output_size((20, 100)), Some((32, 96)));
        assert_eq!(method.output_size((0, 100)), None);

        let ideogram46 = arch_profile(RecipeArch::Ideogram46);
        let mut values = edit(json!({ "path": "C:/gallery/a.png", "edit": true }));
        set_img2img_image(&mut values, "oga_img2img_1.png", (1000, 700)).unwrap();
        // Every Ideogram 4.6 Blueprint edits: the same model does.
        for flow in ["", "txt2img", "edit"] {
            assert_eq!(
                edit_output_size(&ideogram46, flow, &values),
                Some((1000, 700)),
                "{flow:?}"
            );
        }
    }

    #[test]
    fn only_the_snapback_restores_untouched_pixels_itself() {
        for arch in RecipeArch::ALL {
            let Some(method) = arch_profile(*arch).edit else {
                continue;
            };
            assert_eq!(
                method.restores_untouched(),
                *arch == RecipeArch::Ideogram46,
                "{arch}"
            );
        }
    }

    #[test]
    fn the_size_follows_flux_kontext_image_scale() {
        // The Kontext size nearest the picture's shape, whatever its own size.
        assert_eq!(kontext_size((1024, 1024)), Some((1024, 1024)));
        assert_eq!(kontext_size((512, 512)), Some((1024, 1024)));
        assert_eq!(kontext_size((4000, 3000)), Some((1184, 880)));
        assert_eq!(kontext_size((3000, 4000)), Some((880, 1184)));
        assert_eq!(kontext_size((800, 600)), Some((1184, 880)));
        assert_eq!(kontext_size((1920, 1080)), Some((1392, 752)));
        // Past the list's ends: its widest and its tallest.
        assert_eq!(kontext_size((4000, 1000)), Some((1568, 672)));
        assert_eq!(kontext_size((1000, 4000)), Some((672, 1568)));
        assert_eq!(kontext_size((0, 600)), None);

        // Only an edit Blueprint measures a Qwen Image edit: its other Blueprints can't edit.
        let qwen = arch_profile(RecipeArch::QwenImage);
        let mut values = edit(json!({ "path": "C:/gallery/a.png", "edit": true }));
        set_img2img_image(&mut values, "oga_img2img_1.png", (4000, 3000)).unwrap();
        assert_eq!(edit_output_size(&qwen, "edit", &values), Some((1184, 880)));
        assert_eq!(edit_output_size(&qwen, "txt2img", &values), None);
    }
}
