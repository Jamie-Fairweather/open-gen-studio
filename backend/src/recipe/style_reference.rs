//! Style reference: carry the look of a picture (its colours, light and brushwork) into a
//! generate, where ControlNet carries its layout.
//!
//! Which ways an arch takes one is a fact of its profile
//! ([`super::ArchProfile::style_references`]); a request may pick one of them, else it gets
//! the first. SD 1.5 and SDXL (with Pony and Illustrious) run an IP-Adapter
//! (`ComfyUI_IPAdapter_plus`, installed on first use), which patches the model the sampler
//! reads. Flux.1 runs Flux Redux (core `StyleModelApply`), which adds the picture to the
//! sampler's positive conditioning, or USO (core `USOStyleReference`), which patches the model.
//! Krea 2 runs its style reference LoRA, reading the picture through its Qwen3-VL text encoder
//! (core `TextEncodeQwenImageEditPlus`). The files each loads are pinned in the catalog
//! (`control_models::style_files`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::graph::{is_linked, link_from_input, next_node_id};
use super::upscale_tail::RecipeWiring;
use super::{ArchProfile, MODEL_PATCHES_DIR};
use crate::control_models::{
    ModelFile, CLIP_VISION_MODELS_DIR, IPADAPTER_MODELS_DIR, LORAS_DIR, STYLE_MODELS_DIR,
};

/// Key of a generate's values that asks for a style reference ([`StyleReferenceRequest`]).
pub const STYLE_REFERENCE_KEY: &str = "styleReference";

/// Key under `values.styleReference` naming the picture's copy in ComfyUI's `input` folder.
/// Only the run sets it ([`set_style_reference_image`]); the Studio sends a path.
const STAGED_IMAGE_KEY: &str = "image";

/// Weakest style strength the Studio offers: below it the picture does next to nothing.
pub const STYLE_STRENGTH_MIN: f64 = 0.05;
/// Strongest style strength the Studio offers. Past it the picture drowns out the prompt.
pub const STYLE_STRENGTH_MAX: f64 = 1.5;
/// Strength a style reference starts at: its look, with the prompt still in charge.
pub const STYLE_STRENGTH_DEFAULT: f64 = 0.6;

/// First node id a style reference adds (ControlNet starts at 400).
const STYLE_FIRST_NODE: u64 = 500;

/// `FluxKontextMultiReferenceLatentMethod`'s method for Krea 2's reference picture (the
/// official `image_krea2_turbo_int8_image_style_reference` template's).
const KREA2_REFERENCE_METHOD: &str = "index_timestep_zero";

/// How many nodes [`upstream_of_class`] walks back through at most: a sampler input passes
/// through an inpaint or a ControlNet at most, never anything like this many.
const UPSTREAM_WALK_MAX: usize = 16;

/// How an arch takes a style reference, and so which nodes and files the graph uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum StyleReference {
    /// IP-Adapter Plus for SD 1.5.
    IpAdapterSd15,
    /// IP-Adapter Plus for SDXL (and Pony, Illustrious).
    IpAdapterSdxl,
    /// Flux Redux, for Flux.1.
    FluxRedux,
    /// ByteDance's USO, for Flux.1: its DiT LoRA on the model, and core `USOStyleReference`
    /// feeding the picture (read by the SigLIP encoder Redux also uses) to it through USO's
    /// projector (Comfy-Org's `flux1_dev_uso_reference_image_gen` template, style half).
    FluxUso,
    /// Krea 2's style reference LoRA: the LoRA on the model, and the picture read with the
    /// prompt by core `TextEncodeQwenImageEditPlus` as a reference latent (Comfy-Org's
    /// `image_krea2_turbo_int8_image_style_reference` template).
    Krea2StyleLora,
}

impl StyleReference {
    /// What runs it, as an error names it.
    fn label(self) -> &'static str {
        match self {
            StyleReference::IpAdapterSd15 | StyleReference::IpAdapterSdxl => "IP-Adapter",
            StyleReference::FluxRedux => "Flux Redux",
            StyleReference::FluxUso => "USO",
            StyleReference::Krea2StyleLora => "the Krea 2 style reference",
        }
    }

    /// IP-Adapter's `weight_type`: SDXL's "style transfer" reads only the picture's look,
    /// not what it shows. SD 1.5 has no such split, so it takes the whole picture.
    fn ipadapter_weight_type(self) -> &'static str {
        match self {
            StyleReference::IpAdapterSdxl => "style transfer",
            StyleReference::IpAdapterSd15
            | StyleReference::FluxRedux
            | StyleReference::FluxUso
            | StyleReference::Krea2StyleLora => "linear",
        }
    }
}

/// What the Studio sends as `values.styleReference` to carry a picture's look into a generate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StyleReferenceRequest {
    /// The picture: a gallery image, or an image the user dropped or picked (saved by
    /// `save_temp_tool_image`). Nothing else on disk is read.
    pub path: String,
    /// How strongly its look is followed, from [`STYLE_STRENGTH_MIN`] to
    /// [`STYLE_STRENGTH_MAX`]. Missing means [`STYLE_STRENGTH_DEFAULT`].
    #[serde(default)]
    pub strength: Option<f64>,
    /// Which of the arch's ways runs it (Flux.1 takes Flux Redux or USO). Missing means the
    /// arch's first (`ArchProfile::style_references`).
    #[serde(default)]
    pub method: Option<StyleReference>,
}

impl StyleReferenceRequest {
    /// The strength the job applies: the one sent, else [`STYLE_STRENGTH_DEFAULT`].
    pub fn strength_or_default(&self) -> f64 {
        self.strength.unwrap_or(STYLE_STRENGTH_DEFAULT)
    }
}

/// Read and check `values.styleReference`: `None` when the job has none.
///
/// # Errors
/// When it is not a request, names no picture, or its strength is out of range.
pub fn read_style_reference(
    values: &HashMap<String, Value>,
) -> Result<Option<StyleReferenceRequest>, String> {
    let Some(raw) = values.get(STYLE_REFERENCE_KEY).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let request: StyleReferenceRequest = serde_json::from_value(raw.clone())
        .map_err(|e| format!("The style reference settings are not valid: {e}"))?;
    if request.path.trim().is_empty() {
        return Err("No style reference picture. Pick one first.".into());
    }
    let s = request.strength_or_default();
    if !s.is_finite() || !(STYLE_STRENGTH_MIN..=STYLE_STRENGTH_MAX).contains(&s) {
        return Err(format!(
            "Style strength must be between {STYLE_STRENGTH_MIN} and {STYLE_STRENGTH_MAX}, not {s}"
        ));
    }
    Ok(Some(request))
}

/// Read `values.styleReference` (see [`read_style_reference`]) and the way the Blueprint's
/// arch runs it: the one the request picks, else the arch's first.
///
/// # Errors
/// When the request is not valid, the arch takes no style reference, or it picks one the
/// arch doesn't take.
pub(crate) fn check_style_reference(
    profile: &ArchProfile,
    values: &HashMap<String, Value>,
) -> Result<Option<(StyleReferenceRequest, StyleReference)>, String> {
    let Some(request) = read_style_reference(values)? else {
        return Ok(None);
    };
    let Some(first) = profile.style_references.first().copied() else {
        return Err(format!(
            "A style reference doesn't work with {} models yet. Remove it, or pick another Blueprint.",
            profile.label
        ));
    };
    let style = match request.method {
        None => first,
        Some(picked) if profile.style_references.contains(&picked) => picked,
        Some(picked) => {
            return Err(format!(
            "{} models can't run {} as a style reference. Pick {} in the Style reference panel.",
            profile.label,
            picked.label(),
            first.label()
        ))
        }
    };
    Ok(Some((request, style)))
}

/// Name `filename` (the picture's copy in ComfyUI's `input` folder) as the image the job's
/// style reference reads. Only a generate's run calls this, after staging the picture.
///
/// # Errors
/// When `values.styleReference` is missing or not an object.
pub fn set_style_reference_image(
    values: &mut HashMap<String, Value>,
    filename: &str,
) -> Result<(), String> {
    let request = values
        .get_mut(STYLE_REFERENCE_KEY)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "no style reference".to_string())?;
    request.insert(STAGED_IMAGE_KEY.into(), json!(filename));
    Ok(())
}

/// The staged picture's name in ComfyUI's `input` folder.
fn staged_image(values: &HashMap<String, Value>) -> Result<String, String> {
    values
        .get(STYLE_REFERENCE_KEY)
        .and_then(|v| v.get(STAGED_IMAGE_KEY))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| "The style reference picture was not loaded into ComfyUI.".to_string())
}

/// `style`'s catalog file in the models folder `folder`.
fn style_file(style: StyleReference, folder: &str) -> Result<ModelFile, String> {
    crate::control_models::style_files(style)
        .iter()
        .find(|f| f.folder == folder)
        .copied()
        .ok_or_else(|| format!("the {style:?} style reference has no file in {folder}"))
}

/// Carry the job's style reference into the graph, when it has one, the way it runs
/// ([`StyleReference`]):
/// - IP-Adapter: `IPAdapterModelLoader` + `CLIPVisionLoader` -> `IPAdapterAdvanced` between
///   the model and the sampler.
/// - Flux Redux: `CLIPVisionLoader` -> `CLIPVisionEncode` -> `StyleModelLoader` ->
///   `StyleModelApply` between the positive conditioning and the sampler.
/// - USO: `LoraLoaderModelOnly` (its DiT LoRA) -> `USOStyleReference` (the picture through
///   `CLIPVisionEncode` and USO's projector, `ModelPatchLoader`) between the model and the
///   sampler.
/// - Krea 2: `LoraLoaderModelOnly` (its style reference LoRA) between the model and the
///   sampler, and the prompt re-encoded with the picture (`TextEncodeQwenImageEditPlus` ->
///   `FluxKontextMultiReferenceLatentMethod`) in the place of its plain text encode, the
///   zeroed negative zeroing that.
///
/// A job without one is returned unchanged. Strength is the IP-Adapter's weight, Redux's
/// strength, or the LoRA's strength (USO, Krea 2).
///
/// Runs last, after the LoRAs (an IP-Adapter patches the LoRA'd model) and the upscale tail:
/// Ultimate SD Upscale has already read the plain model and conditioning, so its tiles are
/// refined without the picture, as they are without a ControlNet's control image.
///
/// # Errors
/// When `values.styleReference` is not valid or not staged, the arch takes none (or not the
/// one picked), or the sampler has no model or positive input.
pub(crate) fn finish_with_style_reference(
    mut graph: Value,
    values: &HashMap<String, Value>,
    profile: &ArchProfile,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    let Some((request, style)) = check_style_reference(profile, values)? else {
        return Ok(graph);
    };
    let image = staged_image(values)?;
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;
    let strength = request.strength_or_default();
    let sampler_id = wiring.sampler_id;

    let load_key = insert_node(
        obj,
        json!({ "class_type": "LoadImage", "inputs": { "image": image } }),
    );
    match style {
        StyleReference::IpAdapterSd15 | StyleReference::IpAdapterSdxl => {
            let adapter = style_file(style, IPADAPTER_MODELS_DIR)?;
            let vision_key = vision_loader(obj, style)?;
            let model = link_from_input(obj, sampler_id, "model")?;
            let adapter_key = insert_node(
                obj,
                json!({
                    "class_type": "IPAdapterModelLoader",
                    "inputs": { "ipadapter_file": adapter.filename }
                }),
            );
            let apply_key = insert_node(
                obj,
                json!({
                    "class_type": "IPAdapterAdvanced",
                    "inputs": {
                        "model": [model.0, model.1],
                        "ipadapter": [adapter_key, 0],
                        "image": [load_key, 0],
                        "clip_vision": [vision_key, 0],
                        "weight": strength,
                        "weight_type": style.ipadapter_weight_type(),
                        "combine_embeds": "concat",
                        "start_at": 0.0,
                        "end_at": 1.0,
                        "embeds_scaling": "V only"
                    }
                }),
            );
            set_link(obj, sampler_id, "model", &apply_key)?;
        }
        StyleReference::FluxRedux => {
            let redux = style_file(style, STYLE_MODELS_DIR)?;
            let vision_key = vision_loader(obj, style)?;
            let positive = link_from_input(obj, sampler_id, "positive")?;
            let encode_key = vision_encode(obj, &vision_key, &load_key);
            let style_key = insert_node(
                obj,
                json!({
                    "class_type": "StyleModelLoader",
                    "inputs": { "style_model_name": redux.filename }
                }),
            );
            let apply_key = insert_node(
                obj,
                json!({
                    "class_type": "StyleModelApply",
                    "inputs": {
                        "conditioning": [positive.0, positive.1],
                        "style_model": [style_key, 0],
                        "clip_vision_output": [encode_key, 0],
                        "strength": strength,
                        "strength_type": "multiply"
                    }
                }),
            );
            set_link(obj, sampler_id, "positive", &apply_key)?;
        }
        StyleReference::FluxUso => {
            let projector = style_file(style, MODEL_PATCHES_DIR)?;
            let lora_key = model_lora(obj, style, sampler_id, strength)?;
            let vision_key = vision_loader(obj, style)?;
            let encode_key = vision_encode(obj, &vision_key, &load_key);
            let patch_key = insert_node(
                obj,
                json!({
                    "class_type": "ModelPatchLoader",
                    "inputs": { "name": projector.filename }
                }),
            );
            let apply_key = insert_node(
                obj,
                json!({
                    "class_type": "USOStyleReference",
                    "inputs": {
                        "model": [lora_key, 0],
                        "model_patch": [patch_key, 0],
                        "clip_vision_output": [encode_key, 0]
                    }
                }),
            );
            set_link(obj, sampler_id, "model", &apply_key)?;
        }
        StyleReference::Krea2StyleLora => {
            let lora_key = model_lora(obj, style, sampler_id, strength)?;
            set_link(obj, sampler_id, "model", &lora_key)?;
            encode_prompt_with_reference(obj, wiring, &load_key)?;
        }
    }
    Ok(graph)
}

/// `CLIPVisionLoader` for `style`'s image encoder; returns its key.
fn vision_loader(obj: &mut Map<String, Value>, style: StyleReference) -> Result<String, String> {
    let encoder = style_file(style, CLIP_VISION_MODELS_DIR)?;
    Ok(insert_node(
        obj,
        json!({ "class_type": "CLIPVisionLoader", "inputs": { "clip_name": encoder.filename } }),
    ))
}

/// `CLIPVisionEncode` of the picture at `image` with the encoder at `vision`, centre-cropped
/// to the encoder's square; returns its key.
fn vision_encode(obj: &mut Map<String, Value>, vision: &str, image: &str) -> String {
    insert_node(
        obj,
        json!({
            "class_type": "CLIPVisionEncode",
            "inputs": {
                "clip_vision": [vision, 0],
                "image": [image, 0],
                "crop": "center"
            }
        }),
    )
}

/// `LoraLoaderModelOnly` of `style`'s LoRA at `strength` on the model the sampler reads;
/// returns its key (the caller wires it on).
fn model_lora(
    obj: &mut Map<String, Value>,
    style: StyleReference,
    sampler_id: &str,
    strength: f64,
) -> Result<String, String> {
    let lora = style_file(style, LORAS_DIR)?;
    let model = link_from_input(obj, sampler_id, "model")?;
    Ok(insert_node(
        obj,
        json!({
            "class_type": "LoraLoaderModelOnly",
            "inputs": {
                "model": [model.0, model.1],
                "lora_name": lora.filename,
                "strength_model": strength
            }
        }),
    ))
}

/// Krea 2: re-encode the sampler's prompt with the picture at `image` as a reference
/// (`TextEncodeQwenImageEditPlus`, with the graph's VAE, -> `FluxKontextMultiReferenceLatentMethod`)
/// and read it in the place of the plain `CLIPTextEncode` on the sampler's positive path.
/// A `ConditioningZeroOut` of that encode on the negative path zeroes the new conditioning
/// instead, as the template's does, so CFG above 1 doesn't steer away from the picture.
/// Whatever reads the plain encode elsewhere (Ultimate SD Upscale) keeps it; nodes nothing
/// reads any more are dropped.
fn encode_prompt_with_reference(
    obj: &mut Map<String, Value>,
    wiring: &RecipeWiring,
    image: &str,
) -> Result<(), String> {
    let sampler_id = wiring.sampler_id;
    let (consumer, input, encode) =
        upstream_of_class(obj, sampler_id, "positive", "CLIPTextEncode")?
            .ok_or_else(|| "the sampler's positive comes from no CLIPTextEncode".to_string())?;
    let encode_inputs = obj
        .get(&encode)
        .and_then(|n| n.get("inputs"))
        .ok_or_else(|| format!("text encode {encode} has no inputs"))?;
    let prompt = encode_inputs.get("text").cloned().unwrap_or(json!(""));
    let clip = encode_inputs
        .get("clip")
        .cloned()
        .ok_or_else(|| format!("text encode {encode} has no clip"))?;
    let reference_key = insert_node(
        obj,
        json!({
            "class_type": "TextEncodeQwenImageEditPlus",
            "inputs": {
                "clip": clip,
                "prompt": prompt,
                "vae": [wiring.vae.0, wiring.vae.1],
                "image1": [image, 0]
            }
        }),
    );
    let method_key = insert_node(
        obj,
        json!({
            "class_type": "FluxKontextMultiReferenceLatentMethod",
            "inputs": {
                "conditioning": [reference_key, 0],
                "reference_latents_method": KREA2_REFERENCE_METHOD
            }
        }),
    );
    set_link(obj, &consumer, &input, &method_key)?;

    let mut dropped = vec![encode.clone()];
    if let Some((consumer, input, zero)) =
        upstream_of_class(obj, sampler_id, "negative", "ConditioningZeroOut")?
    {
        if link_from_input(obj, &zero, "conditioning").ok() == Some((encode.clone(), 0)) {
            let zero_key = insert_node(
                obj,
                json!({
                    "class_type": "ConditioningZeroOut",
                    "inputs": { "conditioning": [method_key, 0] }
                }),
            );
            set_link(obj, &consumer, &input, &zero_key)?;
            dropped.insert(0, zero);
        }
    }
    // The old zero-out first: it reads the old encode.
    for id in dropped {
        if !is_linked(obj, &id) {
            obj.remove(&id);
        }
    }
    Ok(())
}

/// Walk back from `node`'s link input `input` to the first node of `class`: through nodes
/// that hand a conditioning on (an inpaint's `InpaintModelConditioning`, a ControlNet's
/// apply), by their input of the same name, else their `conditioning`. Returns the node that
/// reads it and through which input, and its id; `None` when the walk ends elsewhere.
fn upstream_of_class(
    obj: &Map<String, Value>,
    node: &str,
    input: &str,
    class: &str,
) -> Result<Option<(String, String, String)>, String> {
    let (mut node, mut input) = (node.to_string(), input.to_string());
    for _ in 0..UPSTREAM_WALK_MAX {
        let (from, _) = link_from_input(obj, &node, &input)?;
        let Some(source) = obj.get(&from) else {
            return Ok(None);
        };
        if source.get("class_type").and_then(Value::as_str) == Some(class) {
            return Ok(Some((node, input, from)));
        }
        let is_link = |name: &str| {
            source
                .get("inputs")
                .and_then(|i| i.get(name))
                .is_some_and(Value::is_array)
        };
        let Some(next) = [input.as_str(), "conditioning"]
            .into_iter()
            .find(|name| is_link(name))
            .map(str::to_string)
        else {
            return Ok(None);
        };
        (node, input) = (from, next);
    }
    Ok(None)
}

/// Point `node`'s link input `input` at output 0 of `from`.
fn set_link(
    obj: &mut Map<String, Value>,
    node: &str,
    input: &str,
    from: &str,
) -> Result<(), String> {
    obj.get_mut(node)
        .and_then(|n| n.get_mut("inputs"))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| format!("node {node} has no inputs"))?
        .insert(input.into(), json!([from, 0]));
    Ok(())
}

/// Insert `node` at the next free id from [`STYLE_FIRST_NODE`]; returns its key.
fn insert_node(obj: &mut Map<String, Value>, node: Value) -> String {
    let key = next_node_id(obj, STYLE_FIRST_NODE).to_string();
    obj.insert(key.clone(), node);
    key
}

/// The style strength range and default as TypeScript consts, for the generated bindings.
pub fn typescript_style_reference_consts() -> String {
    format!(
        "/** Weakest style reference strength - generated from `recipe::STYLE_STRENGTH_MIN`. */\n\
         export const STYLE_STRENGTH_MIN = {STYLE_STRENGTH_MIN}\n\n\
         /** Strongest style reference strength - generated from `recipe::STYLE_STRENGTH_MAX`. */\n\
         export const STYLE_STRENGTH_MAX = {STYLE_STRENGTH_MAX}\n\n\
         /** Style reference strength a picture begins at - generated from `recipe::STYLE_STRENGTH_DEFAULT`. */\n\
         export const STYLE_STRENGTH_DEFAULT = {STYLE_STRENGTH_DEFAULT}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{arch_profile, RecipeArch};

    fn with(style: Value) -> HashMap<String, Value> {
        HashMap::from([(STYLE_REFERENCE_KEY.to_string(), style)])
    }

    #[test]
    fn a_request_is_read_with_its_default_and_checked() {
        assert_eq!(read_style_reference(&HashMap::new()), Ok(None));
        assert_eq!(read_style_reference(&with(Value::Null)), Ok(None));
        let read = read_style_reference(&with(json!({ "path": "C:/gallery/a.png" })))
            .unwrap()
            .unwrap();
        assert_eq!(read.strength_or_default(), STYLE_STRENGTH_DEFAULT);
        assert_eq!(read.method, None);
        for (bad, want) in [
            (json!({ "path": " " }), "No style reference picture"),
            (json!({ "strength": 1 }), "settings are not valid"),
            (json!("a.png"), "settings are not valid"),
            (
                json!({ "path": "a.png", "method": "mystery" }),
                "settings are not valid",
            ),
            (
                json!({ "path": "a.png", "strength": 0.0 }),
                "Style strength must be between 0.05 and 1.5, not 0",
            ),
            (
                json!({ "path": "a.png", "strength": 2.0 }),
                "Style strength must be between 0.05 and 1.5, not 2",
            ),
        ] {
            let err = read_style_reference(&with(bad.clone())).unwrap_err();
            assert!(err.contains(want), "{bad}: {err}");
        }
        for s in [STYLE_STRENGTH_MIN, STYLE_STRENGTH_MAX] {
            let ok = with(json!({ "path": "a.png", "strength": s }));
            assert!(read_style_reference(&ok).is_ok());
        }
    }

    #[test]
    fn only_archs_with_a_style_reference_take_one() {
        let values = with(json!({ "path": "a.png" }));
        for arch in RecipeArch::ALL {
            let profile = arch_profile(*arch);
            let checked = check_style_reference(&profile, &values);
            match profile.style_references.first() {
                Some(style) => assert_eq!(checked.unwrap().unwrap().1, *style, "{arch}"),
                None => {
                    let err = checked.unwrap_err();
                    assert!(err.contains("doesn't work with"), "{arch}: {err}");
                    assert!(err.contains(profile.label), "{arch}: {err}");
                }
            }
            assert_eq!(check_style_reference(&profile, &HashMap::new()), Ok(None));
        }
    }

    #[test]
    fn a_request_picks_one_of_its_archs_ways_or_gets_the_first() {
        let flux = arch_profile(RecipeArch::Flux);
        let picked = |method: Value| {
            check_style_reference(&flux, &with(json!({ "path": "a.png", "method": method })))
                .map(|c| c.unwrap().1)
        };
        assert_eq!(picked(json!("fluxUso")), Ok(StyleReference::FluxUso));
        assert_eq!(picked(json!("fluxRedux")), Ok(StyleReference::FluxRedux));
        // None picked: Redux, as before USO.
        assert_eq!(picked(Value::Null), Ok(StyleReference::FluxRedux));
        // One the arch doesn't run is refused, naming the one it does.
        let err = picked(json!("ipAdapterSdxl")).unwrap_err();
        assert!(err.contains("Flux.1 models can't run IP-Adapter"), "{err}");
        assert!(err.contains("Pick Flux Redux"), "{err}");
        let sdxl = arch_profile(RecipeArch::Sdxl);
        let err = check_style_reference(
            &sdxl,
            &with(json!({ "path": "a.png", "method": "fluxUso" })),
        )
        .unwrap_err();
        assert!(err.contains("SDXL models can't run USO"), "{err}");
    }

    #[test]
    fn the_run_names_the_staged_copy() {
        let mut values = with(json!({ "path": "C:/gallery/a.png", "strength": 0.5 }));
        assert!(staged_image(&values)
            .unwrap_err()
            .contains("not loaded into ComfyUI"));
        set_style_reference_image(&mut values, "oga_style_1.png").unwrap();
        assert_eq!(staged_image(&values).unwrap(), "oga_style_1.png");
        // The run's copy name never makes the request invalid.
        assert!(read_style_reference(&values).unwrap().is_some());
        assert!(set_style_reference_image(&mut HashMap::new(), "a.png").is_err());
    }

    #[test]
    fn the_request_round_trips_as_the_studio_sends_it() {
        let request = StyleReferenceRequest {
            path: "C:/gallery/a.png".into(),
            strength: Some(0.9),
            method: None,
        };
        let sent = serde_json::to_value(&request).unwrap();
        assert_eq!(
            sent,
            json!({ "path": "C:/gallery/a.png", "strength": 0.9, "method": null })
        );
        assert_eq!(read_style_reference(&with(sent)), Ok(Some(request.clone())));
        // A request from before there was a choice (a queued job, a gallery image's values)
        // reads as one that picks none.
        let old = with(json!({ "path": "C:/gallery/a.png", "strength": 0.9 }));
        assert_eq!(read_style_reference(&old), Ok(Some(request)));
        let uso = StyleReferenceRequest {
            path: "C:/gallery/a.png".into(),
            strength: None,
            method: Some(StyleReference::FluxUso),
        };
        let sent = serde_json::to_value(&uso).unwrap();
        assert_eq!(sent["method"], json!("fluxUso"));
        assert_eq!(read_style_reference(&with(sent)), Ok(Some(uso)));
        for (style, id) in [
            (StyleReference::IpAdapterSdxl, "ipAdapterSdxl"),
            (StyleReference::FluxUso, "fluxUso"),
            (StyleReference::Krea2StyleLora, "krea2StyleLora"),
        ] {
            assert_eq!(serde_json::to_value(style).unwrap(), json!(id));
        }
    }

    #[test]
    fn the_upstream_walk_passes_through_conditioning_nodes() {
        let graph = json!({
            "4": { "class_type": "CLIPTextEncode", "inputs": { "text": "a", "clip": ["2", 0] } },
            "5": { "class_type": "ConditioningZeroOut", "inputs": { "conditioning": ["4", 0] } },
            "6": { "class_type": "InpaintModelConditioning", "inputs": {
                "positive": ["4", 0], "negative": ["5", 0]
            } },
            "7": { "class_type": "KSampler", "inputs": {
                "positive": ["6", 0], "negative": ["6", 1], "model": ["1", 0]
            } }
        });
        let obj = graph.as_object().unwrap();
        let found = |input: &str, class: &str| upstream_of_class(obj, "7", input, class).unwrap();
        assert_eq!(
            found("positive", "CLIPTextEncode"),
            Some(("6".into(), "positive".into(), "4".into()))
        );
        assert_eq!(
            found("negative", "ConditioningZeroOut"),
            Some(("6".into(), "negative".into(), "5".into()))
        );
        // Through the zero-out's `conditioning` to the encode.
        assert_eq!(
            found("negative", "CLIPTextEncode"),
            Some(("5".into(), "conditioning".into(), "4".into()))
        );
        assert_eq!(found("positive", "StyleModelApply"), None);
        // A link to a node that isn't there ends the walk.
        assert_eq!(found("model", "UNETLoader"), None);
    }

    #[test]
    fn the_typescript_consts_match_the_range() {
        let ts = typescript_style_reference_consts();
        for want in [
            "export const STYLE_STRENGTH_MIN = 0.05\n",
            "export const STYLE_STRENGTH_MAX = 1.5\n",
            "export const STYLE_STRENGTH_DEFAULT = 0.6\n",
        ] {
            assert!(ts.contains(want), "{ts}");
        }
    }
}
