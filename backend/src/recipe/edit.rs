//! Edit ("edit with words"): make a new picture from a source picture and an instruction in
//! the prompt ("make the sky purple"), keeping what the instruction doesn't touch.
//!
//! An edit is not a Vary: the source picture is not encoded as a start latent and partly
//! redrawn. The new picture is sampled from noise at the source's own shape, and the source
//! goes into the conditioning as a reference the model edits from. Which way an arch takes a
//! reference is a fact of its profile ([`super::ArchProfile::edit`]); archs without one
//! refuse an edit job. The Studio sends the source as a Vary start image with `edit` set
//! ([`super::Img2ImgRequest::edit`]), so it is picked, staged into ComfyUI and recorded on
//! the new image the same way.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::controlnet::read_controlnet;
use super::graph::link_from_input;
use super::img2img::{read_img2img, staged_size, staged_start_image};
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
}

impl EditMethod {
    /// Pixel grid the method's latent rounds the new image down to: `EmptyFlux2LatentImage`
    /// makes a latent of `width // 16` by `height // 16`, and the Flux.2 VAE that
    /// `ReferenceMultiLatent` encodes with crops a picture to whole 16-pixel cells.
    fn latent_grid(self) -> u32 {
        match self {
            EditMethod::ReferenceLatent | EditMethod::ReferenceMultiLatent => 16,
        }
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

/// First node id an edit adds (style references start at 500).
const EDIT_FIRST_NODE: u64 = 600;

/// The way `profile`'s arch edits, when `values` asks for an edit; `None` when it doesn't.
///
/// # Errors
/// When `values.img2img` is not valid, the arch can't edit, or the job also sends a
/// ControlNet image (which is scaled to the job's size, not the edited picture's).
pub(crate) fn check_edit(
    profile: &ArchProfile,
    values: &HashMap<String, Value>,
) -> Result<Option<EditMethod>, String> {
    if !read_img2img(values)?.is_some_and(|r| r.edit) {
        return Ok(None);
    }
    let method = profile.edit.ok_or_else(|| {
        format!(
            "Edit doesn't work with {} models yet. Switch the picture back to Vary, or pick a Blueprint that can edit.",
            profile.label
        )
    })?;
    if read_controlnet(values)?.is_some() {
        return Err(
            "Edit can't use a ControlNet image yet. Remove it, or switch the picture back to Vary."
                .into(),
        );
    }
    Ok(Some(method))
}

/// Make the graph edit the job's picture, when it is an edit: load each reference picture
/// (one for now) and add it to the conditioning the sampler reads, the arch's way
/// ([`EditMethod`]), and sample the new image at the first picture's scaled size. Any other
/// job's graph is returned unchanged.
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
    profile: &ArchProfile,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    let Some(method) = check_edit(profile, values)? else {
        return Ok(graph);
    };
    let references = [staged_start_image(values)?];
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;
    match method {
        EditMethod::ReferenceLatent => reference_latent_edit(obj, wiring, &references)?,
        EditMethod::ReferenceMultiLatent => reference_multi_latent_edit(obj, wiring, &references)?,
    }
    Ok(graph)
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

/// Whether any node in `obj` links to node `id`.
fn is_linked(obj: &Map<String, Value>, id: &str) -> bool {
    obj.values()
        .filter_map(|node| node.get("inputs").and_then(Value::as_object))
        .flat_map(|inputs| inputs.values())
        .any(|v| v.as_array().and_then(|a| a.first()?.as_str()) == Some(id))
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
        let inputs = node_inputs(obj, &id)?;
        if inputs.contains_key("width") && inputs.contains_key("height") {
            inputs.insert("width".into(), json!([size, 0]));
            inputs.insert("height".into(), json!([size, 1]));
        }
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

/// The finished image's size for an edit job the run has staged on `profile`'s arch: the
/// picture scaled to [`EDIT_REFERENCE_MEGAPIXELS`] as `ImageScaleToTotalPixels` scales it,
/// rounded down to the latent's grid. `None` for any other job, an arch that can't edit, or
/// when the picture's size was not staged.
pub(crate) fn edit_output_size(
    profile: &ArchProfile,
    values: &HashMap<String, Value>,
) -> Option<(u32, u32)> {
    let method = check_edit(profile, values).ok().flatten()?;
    let (width, height) = staged_size(values)?;
    let (width, height) = scaled_to_total_pixels((width, height));
    let grid = method.latent_grid();
    let snap = |side: u32| Some(side / grid * grid).filter(|s| *s > 0);
    Some((snap(width)?, snap(height)?))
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
            let checked = check_edit(&profile, &values);
            match profile.edit {
                Some(method) => assert_eq!(checked, Ok(Some(method)), "{arch}"),
                None => {
                    let err = checked.unwrap_err();
                    assert!(err.contains("Edit doesn't work with"), "{arch}: {err}");
                    assert!(err.contains(profile.label), "{arch}: {err}");
                }
            }
            // A Vary and a generate from noise are no edit, on any arch.
            assert_eq!(check_edit(&profile, &HashMap::new()), Ok(None), "{arch}");
            let vary = edit(json!({ "path": "a.png" }));
            assert_eq!(check_edit(&profile, &vary), Ok(None), "{arch}");
        }
    }

    #[test]
    fn an_edit_takes_no_controlnet_image() {
        let mut values = edit(json!({ "path": "a.png", "edit": true }));
        values.insert(
            "controlnet".into(),
            json!({ "path": "c.png", "controlType": "depth", "model": "d.safetensors" }),
        );
        let err = check_edit(&arch_profile(RecipeArch::Flux2), &values).unwrap_err();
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
        assert_eq!(edit_output_size(&flux2, &values), None);
        set_img2img_image(&mut values, "oga_img2img_1.png", (4000, 3000)).unwrap();
        // 1182 x 887 on Flux.2's 16-pixel latent grid.
        assert_eq!(edit_output_size(&flux2, &values), Some((1168, 880)));
        // FLUX 3's ReferenceMultiLatent "resize" rounds alike, and its Flux.2 VAE crops the
        // picture it encodes to whole 16-pixel cells.
        assert_eq!(
            edit_output_size(&arch_profile(RecipeArch::Flux3), &values),
            Some((1168, 880))
        );
        // Another arch can't edit; a Vary keeps the job's size.
        assert_eq!(
            edit_output_size(&arch_profile(RecipeArch::Sdxl), &values),
            None
        );
        values.get_mut(IMG2IMG_KEY).unwrap()["edit"] = json!(false);
        assert_eq!(edit_output_size(&flux2, &values), None);
    }
}
