//! Style reference: carry the look of a picture (its colours, light and brushwork) into a
//! generate, where ControlNet carries its layout.
//!
//! Which way an arch takes one is a fact of its profile ([`super::ArchProfile::style_reference`]):
//! SD 1.5 and SDXL (with Pony and Illustrious) run an IP-Adapter (`ComfyUI_IPAdapter_plus`,
//! installed on first use), which patches the model the sampler reads; Flux.1 runs Flux Redux
//! (core `StyleModelApply`), which adds the picture to the sampler's positive conditioning.
//! The files each loads are pinned in the catalog (`control_models::style_files`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::graph::{link_from_input, next_node_id};
use super::ArchProfile;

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
}

impl StyleReference {
    /// IP-Adapter's `weight_type`: SDXL's "style transfer" reads only the picture's look,
    /// not what it shows. SD 1.5 has no such split, so it takes the whole picture.
    fn ipadapter_weight_type(self) -> &'static str {
        match self {
            StyleReference::IpAdapterSdxl => "style transfer",
            StyleReference::IpAdapterSd15 | StyleReference::FluxRedux => "linear",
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
/// arch takes it.
///
/// # Errors
/// When the request is not valid, or the arch takes no style reference.
pub(crate) fn check_style_reference(
    profile: &ArchProfile,
    values: &HashMap<String, Value>,
) -> Result<Option<(StyleReferenceRequest, StyleReference)>, String> {
    let Some(request) = read_style_reference(values)? else {
        return Ok(None);
    };
    let style = profile.style_reference.ok_or_else(|| {
        format!(
            "A style reference doesn't work with {} models yet. Remove it, or pick another Blueprint.",
            profile.label
        )
    })?;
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

/// Carry the job's style reference into the graph, when it has one: an IP-Adapter between
/// the model and `sampler_id` (`IPAdapterModelLoader` + `CLIPVisionLoader` ->
/// `IPAdapterAdvanced`), or Flux Redux between the positive conditioning and it
/// (`CLIPVisionLoader` -> `CLIPVisionEncode` -> `StyleModelLoader` -> `StyleModelApply`).
/// A job without one is returned unchanged.
///
/// Runs last, after the LoRAs (an IP-Adapter patches the LoRA'd model) and the upscale tail:
/// Ultimate SD Upscale has already read the plain model and conditioning, so its tiles are
/// refined without the picture, as they are without a ControlNet's control image.
///
/// # Errors
/// When `values.styleReference` is not valid or not staged, the arch takes none, or the
/// sampler has no model or positive input.
pub(crate) fn finish_with_style_reference(
    mut graph: Value,
    values: &HashMap<String, Value>,
    profile: &ArchProfile,
    sampler_id: &str,
) -> Result<Value, String> {
    let Some((request, style)) = check_style_reference(profile, values)? else {
        return Ok(graph);
    };
    let image = staged_image(values)?;
    let (adapter, encoder) = crate::control_models::style_files(style);
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;
    let strength = request.strength_or_default();

    let load_key = insert_node(
        obj,
        json!({ "class_type": "LoadImage", "inputs": { "image": image } }),
    );
    let vision_key = insert_node(
        obj,
        json!({ "class_type": "CLIPVisionLoader", "inputs": { "clip_name": encoder.filename } }),
    );
    let (input, output) = match style {
        StyleReference::IpAdapterSd15 | StyleReference::IpAdapterSdxl => {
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
            ("model", apply_key)
        }
        StyleReference::FluxRedux => {
            let positive = link_from_input(obj, sampler_id, "positive")?;
            let encode_key = insert_node(
                obj,
                json!({
                    "class_type": "CLIPVisionEncode",
                    "inputs": {
                        "clip_vision": [vision_key, 0],
                        "image": [load_key, 0],
                        "crop": "center"
                    }
                }),
            );
            let style_key = insert_node(
                obj,
                json!({
                    "class_type": "StyleModelLoader",
                    "inputs": { "style_model_name": adapter.filename }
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
            ("positive", apply_key)
        }
    };
    let sampler = obj
        .get_mut(sampler_id)
        .and_then(|n| n.get_mut("inputs"))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| format!("sampler {sampler_id} has no inputs"))?;
    sampler.insert(input.into(), json!([output, 0]));
    Ok(graph)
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
        for (bad, want) in [
            (json!({ "path": " " }), "No style reference picture"),
            (json!({ "strength": 1 }), "settings are not valid"),
            (json!("a.png"), "settings are not valid"),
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
            match profile.style_reference {
                Some(style) => assert_eq!(checked.unwrap().unwrap().1, style, "{arch}"),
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
        };
        let sent = serde_json::to_value(&request).unwrap();
        assert_eq!(sent, json!({ "path": "C:/gallery/a.png", "strength": 0.9 }));
        assert_eq!(read_style_reference(&with(sent)), Ok(Some(request)));
        assert_eq!(
            serde_json::to_value(StyleReference::IpAdapterSdxl).unwrap(),
            json!("ipAdapterSdxl")
        );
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
