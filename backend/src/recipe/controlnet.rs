//! ControlNet: steer a generate's composition with a control image (edges, a depth map, a
//! pose, line art, or the picture itself).
//!
//! Every arch compiler builds a graph whose sampler reads a positive and a negative
//! conditioning. For a job that sends `values.controlnet`, [`finish_with_controlnet`] loads
//! the control image, scales and crops it to the job's size (tracing its edges first for
//! [`ControlType::Canny`]), loads the ControlNet model from the shared `controlnet` models
//! folder, and puts `ControlNetApplyAdvanced` between the conditioning and the sampler.
//! Only archs whose profile names a ControlNet family ([`super::ArchProfile::controlnet`])
//! take one.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::graph::{link_from_input, next_node_id};
use super::upscale_tail::RecipeWiring;
use super::ArchProfile;

/// Key of a generate's values that asks for ControlNet ([`ControlNetRequest`]).
pub const CONTROLNET_KEY: &str = "controlnet";

/// ComfyUI models folder ControlNet files live in (shared by every Blueprint).
pub const CONTROLNET_MODELS_DIR: &str = "controlnet";

/// Key under `values.controlnet` naming the control image's copy in ComfyUI's `input`
/// folder. Only the run sets it ([`set_controlnet_image`]); the Studio sends a path.
const STAGED_IMAGE_KEY: &str = "image";

/// Weakest ControlNet strength the Studio offers: below it the control does next to nothing.
pub const CONTROLNET_STRENGTH_MIN: f64 = 0.05;
/// Strongest ControlNet strength the Studio offers. ComfyUI takes more, but past 2 the
/// image breaks up.
pub const CONTROLNET_STRENGTH_MAX: f64 = 2.0;
/// Strength a control image starts at: follows the control closely, with room for the prompt.
pub const CONTROLNET_STRENGTH_DEFAULT: f64 = 0.8;

/// `Canny` thresholds: ComfyUI's own defaults, which suit most pictures.
const CANNY_LOW_THRESHOLD: f64 = 0.4;
const CANNY_HIGH_THRESHOLD: f64 = 0.8;

/// First node id ControlNet adds (LoRAs start at 100, the upscale tail at 200, img2img at 300).
const CONTROLNET_FIRST_NODE: u64 = 400;

/// What the control image shows, which picks how the graph reads it. Only `canny` is
/// worked out from an ordinary picture (ComfyUI's core `Canny` node traces its edges); the
/// others are maps the user already has, used as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ControlType {
    /// Any picture: its outlines are traced and the new image follows them.
    Canny,
    /// A depth map (near is light, far is dark).
    Depth,
    /// An OpenPose skeleton.
    Pose,
    /// Line art or a scribble (light lines on a dark background).
    Lineart,
    /// The picture itself, for tile and blur ControlNets.
    Tile,
}

impl ControlType {
    /// Every control type, in the order the Studio lists them.
    pub const ALL: &'static [ControlType] = &[
        ControlType::Canny,
        ControlType::Depth,
        ControlType::Pose,
        ControlType::Lineart,
        ControlType::Tile,
    ];

    /// The id the Studio sends.
    pub fn as_str(self) -> &'static str {
        match self {
            ControlType::Canny => "canny",
            ControlType::Depth => "depth",
            ControlType::Pose => "pose",
            ControlType::Lineart => "lineart",
            ControlType::Tile => "tile",
        }
    }

    /// The graph traces the image's edges before the ControlNet reads it.
    fn traces_edges(self) -> bool {
        self == ControlType::Canny
    }
}

/// What the Studio sends as `values.controlnet` to steer a generate with a control image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ControlNetRequest {
    /// The control image: a gallery image, or an image the user dropped, pasted or picked
    /// (saved by `save_temp_tool_image`). Nothing else on disk is read.
    pub path: String,
    /// What the image shows.
    pub control_type: ControlType,
    /// The ControlNet model: a file name in the shared `controlnet` models folder.
    pub model: String,
    /// How strongly the image steers the result, from [`CONTROLNET_STRENGTH_MIN`] to
    /// [`CONTROLNET_STRENGTH_MAX`]. Missing means [`CONTROLNET_STRENGTH_DEFAULT`].
    #[serde(default)]
    pub strength: Option<f64>,
}

impl ControlNetRequest {
    /// The strength the job applies: the one sent, else [`CONTROLNET_STRENGTH_DEFAULT`].
    pub fn strength_or_default(&self) -> f64 {
        self.strength.unwrap_or(CONTROLNET_STRENGTH_DEFAULT)
    }
}

/// Read and check `values.controlnet`: `None` when the job has no control image.
///
/// # Errors
/// When it is not a request, names no image or no model (or a model outside its folder),
/// or its strength is out of range.
pub fn read_controlnet(
    values: &HashMap<String, Value>,
) -> Result<Option<ControlNetRequest>, String> {
    let Some(raw) = values.get(CONTROLNET_KEY).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let request: ControlNetRequest = serde_json::from_value(raw.clone())
        .map_err(|e| format!("The ControlNet settings are not valid: {e}"))?;
    if request.path.trim().is_empty() {
        return Err("No control image. Pick one first.".into());
    }
    if request.model.trim().is_empty() {
        return Err("Pick a ControlNet model for the control image.".into());
    }
    crate::safe_path::model_file(CONTROLNET_MODELS_DIR, &request.model)
        .map_err(|_| format!("'{}' is not a ControlNet model file name", request.model))?;
    let s = request.strength_or_default();
    if !s.is_finite() || !(CONTROLNET_STRENGTH_MIN..=CONTROLNET_STRENGTH_MAX).contains(&s) {
        return Err(format!(
            "ControlNet strength must be between {CONTROLNET_STRENGTH_MIN} and {CONTROLNET_STRENGTH_MAX}, not {s}"
        ));
    }
    Ok(Some(request))
}

/// Read `values.controlnet` (see [`read_controlnet`]) and check the Blueprint's arch can
/// take it: its profile names a ControlNet family.
///
/// # Errors
/// When the request is not valid, or the arch has no ControlNet support.
pub(crate) fn check_controlnet(
    profile: &ArchProfile,
    values: &HashMap<String, Value>,
) -> Result<Option<ControlNetRequest>, String> {
    let request = read_controlnet(values)?;
    if request.is_some() && profile.controlnet.is_none() {
        return Err(format!(
            "ControlNet doesn't work with {} models yet. Remove the control image, or pick another Blueprint.",
            profile.label
        ));
    }
    Ok(request)
}

/// Name `filename` (the control image's copy in ComfyUI's `input` folder) as the image the
/// job's ControlNet reads. Only a generate's run calls this, after staging the image.
///
/// # Errors
/// When `values.controlnet` is missing or not an object.
pub fn set_controlnet_image(
    values: &mut HashMap<String, Value>,
    filename: &str,
) -> Result<(), String> {
    let request = values
        .get_mut(CONTROLNET_KEY)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "no control image".to_string())?;
    request.insert(STAGED_IMAGE_KEY.into(), json!(filename));
    Ok(())
}

/// The request and its staged image a ControlNet job compiles with; `None` without one.
fn staged_controlnet(
    values: &HashMap<String, Value>,
) -> Result<Option<(ControlNetRequest, String)>, String> {
    let Some(request) = read_controlnet(values)? else {
        return Ok(None);
    };
    let image = values
        .get(CONTROLNET_KEY)
        .and_then(|v| v.get(STAGED_IMAGE_KEY))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "The control image was not loaded into ComfyUI.".to_string())?;
    Ok(Some((request, image.to_string())))
}

/// Steer the sampler with the job's control image, when it has one: `LoadImage` ->
/// `ImageScale` (to the empty latent's size, centre-cropped to its shape, the same crop a
/// Vary's start image gets) -> `Canny` (edges only) -> `ControlNetApplyAdvanced`, which
/// takes the sampler's positive and negative conditioning and hands both on. A job without
/// one is returned unchanged.
///
/// Runs before img2img, which replaces the empty latent this reads the size from. Ultimate
/// SD Upscale keeps the plain conditioning: the control image is the base image's size, not
/// a tile's.
///
/// # Errors
/// When `values.controlnet` is not valid or not staged, or the wiring names a missing node.
pub(crate) fn finish_with_controlnet(
    mut graph: Value,
    values: &HashMap<String, Value>,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    let Some((request, image)) = staged_controlnet(values)? else {
        return Ok(graph);
    };
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;

    let latent = obj
        .get(wiring.latent_id)
        .ok_or_else(|| format!("missing latent node {} for ControlNet", wiring.latent_id))?;
    let size = |side: &str| {
        latent
            .get("inputs")
            .and_then(|i| i.get(side))
            .cloned()
            .ok_or_else(|| format!("latent node {} has no {side}", wiring.latent_id))
    };
    let (width, height) = (size("width")?, size("height")?);
    let positive = link_from_input(obj, wiring.sampler_id, "positive")?;
    let negative = link_from_input(obj, wiring.sampler_id, "negative")?;

    let load_key = insert_node(
        obj,
        json!({ "class_type": "LoadImage", "inputs": { "image": image } }),
    );
    let mut image_key = insert_node(
        obj,
        json!({
            "class_type": "ImageScale",
            "inputs": {
                "upscale_method": "lanczos",
                "width": width,
                "height": height,
                "crop": "center",
                "image": [load_key, 0]
            }
        }),
    );
    if request.control_type.traces_edges() {
        image_key = insert_node(
            obj,
            json!({
                "class_type": "Canny",
                "inputs": {
                    "low_threshold": CANNY_LOW_THRESHOLD,
                    "high_threshold": CANNY_HIGH_THRESHOLD,
                    "image": [image_key, 0]
                }
            }),
        );
    }
    let loader_key = insert_node(
        obj,
        json!({
            "class_type": "ControlNetLoader",
            "inputs": { "control_net_name": request.model }
        }),
    );
    // The VAE is optional for SD 1.5 / SDXL ControlNets and needed by Flux, SD 3.5 and
    // Qwen Image ones; passing it always is what ComfyUI's templates do.
    let apply_key = insert_node(
        obj,
        json!({
            "class_type": "ControlNetApplyAdvanced",
            "inputs": {
                "positive": [positive.0, positive.1],
                "negative": [negative.0, negative.1],
                "control_net": [loader_key, 0],
                "image": [image_key, 0],
                "strength": request.strength_or_default(),
                "start_percent": 0.0,
                "end_percent": 1.0,
                "vae": [wiring.vae.0, wiring.vae.1]
            }
        }),
    );

    let sampler = obj
        .get_mut(wiring.sampler_id)
        .and_then(|n| n.get_mut("inputs"))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| format!("sampler {} has no inputs", wiring.sampler_id))?;
    sampler.insert("positive".into(), json!([apply_key, 0]));
    sampler.insert("negative".into(), json!([apply_key, 1]));
    Ok(graph)
}

/// Insert `node` at the next free id from [`CONTROLNET_FIRST_NODE`]; returns its key.
fn insert_node(obj: &mut Map<String, Value>, node: Value) -> String {
    let key = next_node_id(obj, CONTROLNET_FIRST_NODE).to_string();
    obj.insert(key.clone(), node);
    key
}

/// The ControlNet strength range and default as TypeScript consts, for the generated
/// bindings.
pub fn typescript_controlnet_consts() -> String {
    format!(
        "/** Weakest ControlNet strength - generated from `recipe::CONTROLNET_STRENGTH_MIN`. */\n\
         export const CONTROLNET_STRENGTH_MIN = {CONTROLNET_STRENGTH_MIN}\n\n\
         /** Strongest ControlNet strength - generated from `recipe::CONTROLNET_STRENGTH_MAX`. */\n\
         export const CONTROLNET_STRENGTH_MAX = {CONTROLNET_STRENGTH_MAX:.1}\n\n\
         /** ControlNet strength a control image begins at - generated from `recipe::CONTROLNET_STRENGTH_DEFAULT`. */\n\
         export const CONTROLNET_STRENGTH_DEFAULT = {CONTROLNET_STRENGTH_DEFAULT}\n\n\
         /** Shared models folder ControlNet files live in - generated from `recipe::CONTROLNET_MODELS_DIR`. */\n\
         export const CONTROLNET_MODELS_DIR = {}\n\n\
         /** Every control type, in the order the Studio lists them - generated from `ControlType::ALL`. */\n\
         export const CONTROL_TYPES = {} as const satisfies readonly ControlType[]\n",
        Value::from(CONTROLNET_MODELS_DIR),
        serde_json::to_string(ControlType::ALL).unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{arch_profile, RecipeArch};

    fn with(controlnet: Value) -> HashMap<String, Value> {
        HashMap::from([(CONTROLNET_KEY.to_string(), controlnet)])
    }

    #[test]
    fn a_request_is_read_with_its_default_and_checked() {
        assert_eq!(read_controlnet(&HashMap::new()), Ok(None));
        assert_eq!(read_controlnet(&with(Value::Null)), Ok(None));

        let read = read_controlnet(&with(json!({
            "path": "C:/gallery/a.png",
            "controlType": "depth",
            "model": "depth.safetensors"
        })))
        .unwrap()
        .unwrap();
        assert_eq!(read.control_type, ControlType::Depth);
        assert_eq!(read.strength_or_default(), CONTROLNET_STRENGTH_DEFAULT);

        let ok = json!({ "path": "a.png", "controlType": "canny", "model": "c.safetensors" });
        for (patch, want) in [
            (json!({ "path": " " }), "No control image"),
            (json!({ "model": "" }), "Pick a ControlNet model"),
            (
                json!({ "model": "../x.safetensors" }),
                "not a ControlNet model",
            ),
            (
                json!({ "model": "sub/x.safetensors" }),
                "not a ControlNet model",
            ),
            (
                json!({ "model": "C:x.safetensors" }),
                "not a ControlNet model",
            ),
            (
                json!({ "controlType": "segment" }),
                "settings are not valid",
            ),
            (json!({ "strength": "lots" }), "settings are not valid"),
            (
                json!({ "strength": 0.0 }),
                "ControlNet strength must be between 0.05 and 2, not 0",
            ),
            (
                json!({ "strength": 2.5 }),
                "ControlNet strength must be between 0.05 and 2, not 2.5",
            ),
        ] {
            let mut bad = ok.clone();
            for (k, v) in patch.as_object().unwrap() {
                bad[k] = v.clone();
            }
            let err = read_controlnet(&with(bad.clone())).unwrap_err();
            assert!(err.contains(want), "{bad}: {err}");
        }
        let mut missing_type = ok.clone();
        missing_type.as_object_mut().unwrap().remove("controlType");
        assert!(read_controlnet(&with(missing_type)).is_err());
        assert!(read_controlnet(&with(json!("a.png"))).is_err());
        // Both ends are allowed.
        for s in [CONTROLNET_STRENGTH_MIN, CONTROLNET_STRENGTH_MAX] {
            let mut edge = ok.clone();
            edge["strength"] = json!(s);
            assert!(read_controlnet(&with(edge)).is_ok());
        }
    }

    #[test]
    fn only_archs_with_a_controlnet_family_take_one() {
        let values = with(json!({ "path": "a.png", "controlType": "pose", "model": "p.pth" }));
        for arch in RecipeArch::ALL {
            let profile = arch_profile(*arch);
            let checked = check_controlnet(&profile, &values);
            match profile.controlnet {
                Some(_) => assert!(checked.unwrap().is_some(), "{arch}"),
                None => {
                    let err = checked.unwrap_err();
                    assert!(err.contains("doesn't work with"), "{arch}: {err}");
                    assert!(err.contains(profile.label), "{arch}: {err}");
                }
            }
            // No control image: every arch is fine.
            assert_eq!(check_controlnet(&profile, &HashMap::new()), Ok(None));
        }
    }

    #[test]
    fn the_run_names_the_staged_copy() {
        let mut values = with(json!({
            "path": "C:/gallery/a.png",
            "controlType": "canny",
            "model": "c.safetensors",
            "strength": 0.5
        }));
        let err = staged_controlnet(&values).unwrap_err();
        assert!(err.contains("not loaded into ComfyUI"), "{err}");
        set_controlnet_image(&mut values, "oga_control_1.png").unwrap();
        let (request, image) = staged_controlnet(&values).unwrap().unwrap();
        assert_eq!(image, "oga_control_1.png");
        assert_eq!(request.strength, Some(0.5));
        assert_eq!(staged_controlnet(&HashMap::new()), Ok(None));
        assert!(set_controlnet_image(&mut HashMap::new(), "a.png").is_err());
    }

    #[test]
    fn the_request_round_trips_as_the_studio_sends_it() {
        let request = ControlNetRequest {
            path: "C:/gallery/a.png".into(),
            control_type: ControlType::Lineart,
            model: "lineart.safetensors".into(),
            strength: Some(1.2),
        };
        let sent = serde_json::to_value(&request).unwrap();
        assert_eq!(
            sent,
            json!({
                "path": "C:/gallery/a.png",
                "controlType": "lineart",
                "model": "lineart.safetensors",
                "strength": 1.2
            })
        );
        assert_eq!(read_controlnet(&with(sent)), Ok(Some(request)));
        for t in ControlType::ALL {
            assert_eq!(serde_json::to_value(t).unwrap(), json!(t.as_str()));
        }
    }

    #[test]
    fn the_typescript_consts_match_the_range() {
        let ts = typescript_controlnet_consts();
        for want in [
            "export const CONTROLNET_STRENGTH_MIN = 0.05\n",
            "export const CONTROLNET_STRENGTH_MAX = 2.0\n",
            "export const CONTROLNET_STRENGTH_DEFAULT = 0.8\n",
            "export const CONTROLNET_MODELS_DIR = \"controlnet\"\n",
            "export const CONTROL_TYPES = [\"canny\",\"depth\",\"pose\",\"lineart\",\"tile\"] as const",
        ] {
            assert!(ts.contains(want), "{ts}");
        }
    }
}
