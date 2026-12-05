//! ControlNet: steer a generate's composition with a control image (edges, a depth map, a
//! pose, line art, or the picture itself).
//!
//! Every arch compiler builds a graph whose sampler reads a model and a positive and a
//! negative conditioning. For a job that sends `values.controlnet`, [`finish_with_controlnet`]
//! loads the control image, scales and crops it to the job's size (tracing its edges first for
//! [`ControlType::Canny`]) and loads the ControlNet model the arch's way
//! ([`ControlNetMethod`]): most put `ControlNetApplyAdvanced` between the conditioning and the
//! sampler, and Z-Image's Fun ControlNets patch the model the sampler reads
//! (`ZImageFunControlnet`, [`finish_with_control_patch`]). Only archs whose profile names a
//! ControlNet ([`super::ArchProfile::controlnet`]) take one.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::graph::{link_from_input, next_node_id};
use super::upscale_tail::RecipeWiring;
use super::{ArchProfile, RecipeArch};

/// Key of a generate's values that asks for ControlNet ([`ControlNetRequest`]).
pub const CONTROLNET_KEY: &str = "controlnet";

/// ComfyUI models folder ControlNet files live in (shared by every Blueprint).
pub const CONTROLNET_MODELS_DIR: &str = "controlnet";

/// ComfyUI models folder core `ModelPatchLoader` reads: Z-Image's Fun ControlNets, USO's
/// style projector and SUPIR.
pub const MODEL_PATCHES_DIR: &str = "model_patches";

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

/// Smallest side a preprocessor works at (the node's own default).
const PREPROCESS_MIN_SIDE: u64 = 512;
/// Largest side a preprocessor works at: past it, it gets slow for no better map.
const PREPROCESS_MAX_SIDE: u64 = 1536;
/// Side a preprocessor works at when the job's size isn't a plain number.
const PREPROCESS_DEFAULT_SIDE: u64 = 1024;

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

    /// The `comfyui_controlnet_aux` node that makes this type's map from an ordinary picture
    /// (the request's `preprocess`), or `None` for a type that has nothing to make: edges
    /// are always traced by core `Canny`, and tile reads the picture as it is.
    fn preprocessor(self) -> Option<&'static str> {
        match self {
            ControlType::Depth => Some("DepthAnythingV2Preprocessor"),
            ControlType::Pose => Some("OpenposePreprocessor"),
            ControlType::Lineart => Some("LineArtPreprocessor"),
            ControlType::Canny | ControlType::Tile => None,
        }
    }

    /// The `SetUnionControlNetType` type a union ControlNet reads this as (ComfyUI's
    /// `UNION_CONTROLNET_TYPES`).
    fn union_type(self) -> &'static str {
        match self {
            ControlType::Canny | ControlType::Lineart => "canny/lineart/anime_lineart/mlsd",
            ControlType::Depth => "depth",
            ControlType::Pose => "openpose",
            ControlType::Tile => "tile",
        }
    }

    /// True when a preprocessor can make this type's map from a photo, so the Studio offers
    /// to (see [`ControlType::preprocessor`]).
    pub fn can_preprocess(self) -> bool {
        self.preprocessor().is_some()
    }
}

/// How an arch's graph runs a ControlNet, and so which nodes it adds and which models folder
/// its files come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ControlNetMethod {
    /// `ControlNetLoader` + `ControlNetApplyAdvanced` between the sampler and its positive
    /// and negative conditioning. Files in [`CONTROLNET_MODELS_DIR`].
    ApplyAdvanced,
    /// Alibaba PAI's Fun ControlNets for Z-Image: `ModelPatchLoader` + core
    /// `ZImageFunControlnet` (experimental), which patches the model the sampler reads (the
    /// shape of Comfy-Org's `image_z_image_turbo_fun_union_controlnet` template). Files in
    /// [`MODEL_PATCHES_DIR`].
    FunModelPatch,
}

impl ControlNetMethod {
    /// Every method, for the generated bindings.
    pub const ALL: &'static [ControlNetMethod] = &[
        ControlNetMethod::ApplyAdvanced,
        ControlNetMethod::FunModelPatch,
    ];

    /// The ComfyUI models folder this method's ControlNet files live in: what the Studio's
    /// model picker lists, and the folder a request's `model` names a file of.
    pub const fn models_dir(self) -> &'static str {
        match self {
            ControlNetMethod::ApplyAdvanced => CONTROLNET_MODELS_DIR,
            ControlNetMethod::FunModelPatch => MODEL_PATCHES_DIR,
        }
    }

    /// The id the bindings name it by.
    fn as_str(self) -> &'static str {
        match self {
            ControlNetMethod::ApplyAdvanced => "applyAdvanced",
            ControlNetMethod::FunModelPatch => "funModelPatch",
        }
    }
}

/// How an arch takes a ControlNet: whose ControlNet models it runs, and the way its graph
/// runs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ArchControlNet {
    /// The arch whose ControlNet models this one runs. Like LoRAs, Pony and Illustrious run
    /// SDXL ControlNets.
    pub family: RecipeArch,
    /// The nodes the graph runs them with, and the folder their files are in.
    pub method: ControlNetMethod,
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
    /// The ControlNet model: a file name in the models folder of the arch's
    /// [`ControlNetMethod`] (the shared `controlnet` folder, or `model_patches` for Z-Image).
    pub model: String,
    /// How strongly the image steers the result, from [`CONTROLNET_STRENGTH_MIN`] to
    /// [`CONTROLNET_STRENGTH_MAX`]. Missing means [`CONTROLNET_STRENGTH_DEFAULT`].
    #[serde(default)]
    pub strength: Option<f64>,
    /// The image is an ordinary picture: make the depth map, pose or line art from it first
    /// (`comfyui_controlnet_aux`, installed on first use). Missing or false uses it as the
    /// map it already is. Edges are always traced and tile needs no map, so it does nothing
    /// for those.
    #[serde(default)]
    pub preprocess: bool,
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

/// Read `values.controlnet` (see [`read_controlnet`]) and the way the Blueprint's arch takes
/// it: its profile names a ControlNet.
///
/// # Errors
/// When the request is not valid, or the arch has no ControlNet support.
pub(crate) fn check_controlnet(
    profile: &ArchProfile,
    values: &HashMap<String, Value>,
) -> Result<Option<(ControlNetRequest, ArchControlNet)>, String> {
    let Some(request) = read_controlnet(values)? else {
        return Ok(None);
    };
    let support = profile.controlnet.ok_or_else(|| {
        format!(
            "ControlNet doesn't work with {} models yet. Remove the control image, or pick another Blueprint.",
            profile.label
        )
    })?;
    Ok(Some((request, support)))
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

/// A Fun ControlNet [`finish_with_controlnet`] has prepared the control image for, waiting
/// for [`finish_with_control_patch`] to patch the sampler's model with it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PendingControlPatch {
    /// Key of the node whose output 0 is the control image, scaled to the job's size.
    image: String,
    /// The Fun ControlNet's file in `model_patches`.
    model: String,
    strength: f64,
}

/// Steer the sampler with the job's control image, when it has one: `LoadImage` ->
/// `ImageScale` (to the empty latent's size, centre-cropped to its shape, the same crop a
/// Vary's start image gets) -> `Canny` (edges only) or a preprocessor, then the arch's
/// [`ControlNetMethod`]. `ControlNetApplyAdvanced`, which takes the sampler's positive and
/// negative conditioning and hands both on, goes in here. A Fun ControlNet patches the
/// sampler's model, which Ultimate SD Upscale reads too, so it is returned for
/// [`finish_with_control_patch`] to add after the upscale tail. A job without a control image
/// is returned unchanged.
///
/// Runs before img2img, which replaces the empty latent this reads the size from. Ultimate
/// SD Upscale keeps the plain conditioning and model: the control image is the base image's
/// size, not a tile's.
///
/// # Errors
/// When `values.controlnet` is not valid or not staged, the arch takes no ControlNet, or the
/// wiring names a missing node.
pub(crate) fn finish_with_controlnet(
    mut graph: Value,
    values: &HashMap<String, Value>,
    profile: &ArchProfile,
    wiring: &RecipeWiring,
) -> Result<(Value, Option<PendingControlPatch>), String> {
    let Some((request, image)) = staged_controlnet(values)? else {
        return Ok((graph, None));
    };
    let Some((_, support)) = check_controlnet(profile, values)? else {
        return Ok((graph, None));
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
    let union = crate::control_models::is_union_controlnet(&request.model);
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
    } else if let Some(node) = preprocessor_node(&request, &image_key, &width, &height, union) {
        image_key = insert_node(obj, node);
    }
    match support.method {
        ControlNetMethod::ApplyAdvanced => {
            apply_advanced(obj, &request, &image_key, union, wiring)?;
            Ok((graph, None))
        }
        ControlNetMethod::FunModelPatch => {
            let pending = PendingControlPatch {
                image: image_key,
                strength: request.strength_or_default(),
                model: request.model,
            };
            Ok((graph, Some(pending)))
        }
    }
}

/// `ControlNetLoader` (then `SetUnionControlNetType` for a catalog union model) ->
/// `ControlNetApplyAdvanced` reading the control image at `image`, between the sampler and
/// its positive and negative conditioning.
fn apply_advanced(
    obj: &mut Map<String, Value>,
    request: &ControlNetRequest,
    image: &str,
    union: bool,
    wiring: &RecipeWiring,
) -> Result<(), String> {
    let positive = link_from_input(obj, wiring.sampler_id, "positive")?;
    let negative = link_from_input(obj, wiring.sampler_id, "negative")?;
    let mut control_net_key = insert_node(
        obj,
        json!({
            "class_type": "ControlNetLoader",
            "inputs": { "control_net_name": request.model }
        }),
    );
    // A union ControlNet from the catalog is told what it reads; any other file stays as it
    // loads (a single-type ControlNet has no type to set, and a union one the user added
    // keeps its auto mode).
    if union {
        control_net_key = insert_node(
            obj,
            json!({
                "class_type": "SetUnionControlNetType",
                "inputs": {
                    "control_net": [control_net_key, 0],
                    "type": request.control_type.union_type()
                }
            }),
        );
    }
    // The VAE is optional for SD 1.5 / SDXL ControlNets and needed by Flux, SD 3.5 and
    // Qwen Image ones; passing it always is what ComfyUI's templates do.
    let apply_key = insert_node(
        obj,
        json!({
            "class_type": "ControlNetApplyAdvanced",
            "inputs": {
                "positive": [positive.0, positive.1],
                "negative": [negative.0, negative.1],
                "control_net": [control_net_key, 0],
                "image": [image, 0],
                "strength": request.strength_or_default(),
                "start_percent": 0.0,
                "end_percent": 1.0,
                "vae": [wiring.vae.0, wiring.vae.1]
            }
        }),
    );
    let sampler = sampler_inputs(obj, wiring)?;
    sampler.insert("positive".into(), json!([apply_key, 0]));
    sampler.insert("negative".into(), json!([apply_key, 1]));
    Ok(())
}

/// Patch the sampler's model with the Fun ControlNet [`finish_with_controlnet`] prepared, if
/// any: `ModelPatchLoader` -> `ZImageFunControlnet` (which VAE-encodes the control image with
/// the graph's VAE) between the model and the sampler. With nothing pending the graph is
/// returned unchanged.
///
/// Runs after the LoRAs (it patches the LoRA'd model) and the upscale tail, so Ultimate SD
/// Upscale has already read the plain model: its tiles are refined without the control
/// image, as they are with a `ControlNetApplyAdvanced` one.
///
/// # Errors
/// When the sampler has no model input.
pub(crate) fn finish_with_control_patch(
    mut graph: Value,
    pending: Option<PendingControlPatch>,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    let Some(pending) = pending else {
        return Ok(graph);
    };
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;
    let model = link_from_input(obj, wiring.sampler_id, "model")?;
    let patch_key = insert_node(
        obj,
        json!({
            "class_type": "ModelPatchLoader",
            "inputs": { "name": pending.model }
        }),
    );
    let apply_key = insert_node(
        obj,
        json!({
            "class_type": "ZImageFunControlnet",
            "inputs": {
                "model": [model.0, model.1],
                "model_patch": [patch_key, 0],
                "vae": [wiring.vae.0, wiring.vae.1],
                "image": [pending.image, 0],
                "strength": pending.strength,
                "start_percent": 0.0,
                "end_percent": 1.0
            }
        }),
    );
    sampler_inputs(obj, wiring)?.insert("model".into(), json!([apply_key, 0]));
    Ok(graph)
}

/// The `inputs` of the wiring's sampler node.
fn sampler_inputs<'a>(
    obj: &'a mut Map<String, Value>,
    wiring: &RecipeWiring,
) -> Result<&'a mut Map<String, Value>, String> {
    obj.get_mut(wiring.sampler_id)
        .and_then(|n| n.get_mut("inputs"))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| format!("sampler {} has no inputs", wiring.sampler_id))
}

/// The node that makes `request`'s map from the scaled picture at `image`, when it asks for
/// one and its type has a preprocessor. It works at the job's shorter side (in steps of
/// 64, as the node takes it); the ControlNet scales its output to the latent anyway. A pose
/// for a union (xinsir) ControlNet is drawn with the thicker sticks it was trained on.
fn preprocessor_node(
    request: &ControlNetRequest,
    image: &str,
    width: &Value,
    height: &Value,
    union: bool,
) -> Option<Value> {
    if !request.preprocess {
        return None;
    }
    let class_type = request.control_type.preprocessor()?;
    let resolution = match (width.as_u64(), height.as_u64()) {
        (Some(w), Some(h)) => (w.min(h) / 64 * 64).clamp(PREPROCESS_MIN_SIDE, PREPROCESS_MAX_SIDE),
        _ => PREPROCESS_DEFAULT_SIDE,
    };
    let enable = |on: bool| if on { "enable" } else { "disable" };
    let inputs = match request.control_type {
        ControlType::Depth => json!({
            "image": [image, 0],
            "ckpt_name": crate::control_models::DEPTH_PREPROCESSOR_CKPT,
            "resolution": resolution
        }),
        ControlType::Pose => json!({
            "image": [image, 0],
            "detect_hand": "enable",
            "detect_body": "enable",
            "detect_face": "enable",
            "resolution": resolution,
            "scale_stick_for_xinsr_cn": enable(union)
        }),
        ControlType::Lineart => json!({
            "image": [image, 0],
            "coarse": "disable",
            "resolution": resolution
        }),
        ControlType::Canny | ControlType::Tile => return None,
    };
    Some(json!({ "class_type": class_type, "inputs": inputs }))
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
         /** The models folder each ControlNet method's files live in - generated from `ControlNetMethod::models_dir`. */\n\
         export const CONTROLNET_METHOD_MODELS_DIRS = {} as const satisfies Record<ControlNetMethod, string>\n\n\
         /** Every control type, in the order the Studio lists them - generated from `ControlType::ALL`. */\n\
         export const CONTROL_TYPES = {} as const satisfies readonly ControlType[]\n\n\
         /** Control types a preprocessor can make from a photo - generated from `ControlType::can_preprocess`. */\n\
         export const PREPROCESSED_CONTROL_TYPES = {} as const satisfies readonly ControlType[]\n",
        Value::from(CONTROLNET_MODELS_DIR),
        Value::Object(
            ControlNetMethod::ALL
                .iter()
                .map(|m| (m.as_str().to_string(), Value::from(m.models_dir())))
                .collect()
        ),
        serde_json::to_string(ControlType::ALL).unwrap_or_default(),
        serde_json::to_string(
            &ControlType::ALL
                .iter()
                .filter(|t| t.can_preprocess())
                .collect::<Vec<_>>()
        )
        .unwrap_or_default()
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
            preprocess: true,
        };
        let sent = serde_json::to_value(&request).unwrap();
        assert_eq!(
            sent,
            json!({
                "path": "C:/gallery/a.png",
                "controlType": "lineart",
                "model": "lineart.safetensors",
                "strength": 1.2,
                "preprocess": true
            })
        );
        assert_eq!(read_controlnet(&with(sent)), Ok(Some(request)));
        // A request from before preprocessors (a queued job, a gallery image's values) uses
        // its image as the map it is.
        let old = read_controlnet(&with(json!({
            "path": "a.png", "controlType": "depth", "model": "d.safetensors"
        })))
        .unwrap()
        .unwrap();
        assert!(!old.preprocess);
        for t in ControlType::ALL {
            assert_eq!(serde_json::to_value(t).unwrap(), json!(t.as_str()));
        }
    }

    #[test]
    fn a_preprocessor_makes_the_map_only_when_asked_and_only_for_a_map_type() {
        let request = |control_type, preprocess| ControlNetRequest {
            path: "a.png".into(),
            control_type,
            model: "m.safetensors".into(),
            strength: None,
            preprocess,
        };
        let (w, h) = (json!(1216), json!(832));
        for t in ControlType::ALL {
            assert_eq!(
                preprocessor_node(&request(*t, false), "9", &w, &h, false),
                None
            );
        }
        assert_eq!(
            preprocessor_node(&request(ControlType::Canny, true), "9", &w, &h, false),
            None
        );
        assert_eq!(
            preprocessor_node(&request(ControlType::Tile, true), "9", &w, &h, false),
            None
        );

        let depth =
            preprocessor_node(&request(ControlType::Depth, true), "9", &w, &h, false).unwrap();
        assert_eq!(depth["class_type"], "DepthAnythingV2Preprocessor");
        assert_eq!(depth["inputs"]["image"], json!(["9", 0]));
        assert_eq!(depth["inputs"]["ckpt_name"], "depth_anything_v2_vits.pth");
        // The shorter side, in steps of 64.
        assert_eq!(depth["inputs"]["resolution"], 832);

        let pose = preprocessor_node(&request(ControlType::Pose, true), "9", &w, &h, true).unwrap();
        assert_eq!(pose["class_type"], "OpenposePreprocessor");
        assert_eq!(pose["inputs"]["scale_stick_for_xinsr_cn"], "enable");
        let pose =
            preprocessor_node(&request(ControlType::Pose, true), "9", &w, &h, false).unwrap();
        assert_eq!(pose["inputs"]["scale_stick_for_xinsr_cn"], "disable");

        let lineart = preprocessor_node(
            &request(ControlType::Lineart, true),
            "9",
            &json!(4000),
            &json!(300),
            false,
        )
        .unwrap();
        assert_eq!(lineart["class_type"], "LineArtPreprocessor");
        assert_eq!(lineart["inputs"]["coarse"], "disable");
        assert_eq!(lineart["inputs"]["resolution"], PREPROCESS_MIN_SIDE);
        let big = preprocessor_node(
            &request(ControlType::Depth, true),
            "9",
            &json!(4096),
            &json!(4096),
            false,
        )
        .unwrap();
        assert_eq!(big["inputs"]["resolution"], PREPROCESS_MAX_SIDE);
        let linked = preprocessor_node(
            &request(ControlType::Depth, true),
            "9",
            &json!(["5", 0]),
            &h,
            false,
        )
        .unwrap();
        assert_eq!(linked["inputs"]["resolution"], PREPROCESS_DEFAULT_SIDE);

        // Every preprocessor class is a pinned custom node the run installs.
        for t in ControlType::ALL.iter().filter(|t| t.can_preprocess()) {
            let class = t.preprocessor().unwrap();
            assert_eq!(
                crate::pins::pin_id_for_class(class),
                Some(crate::pins::CONTROLNET_AUX_NODE_ID),
                "{class}"
            );
        }
    }

    #[test]
    fn every_type_names_a_union_type_comfyui_knows() {
        // ComfyUI's `UNION_CONTROLNET_TYPES` keys.
        let known = [
            "openpose",
            "depth",
            "hed/pidi/scribble/ted",
            "canny/lineart/anime_lineart/mlsd",
            "normal",
            "segment",
            "tile",
            "repaint",
        ];
        for t in ControlType::ALL {
            assert!(known.contains(&t.union_type()), "{t:?}");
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
            "export const PREPROCESSED_CONTROL_TYPES = [\"depth\",\"pose\",\"lineart\"] as const",
        ] {
            assert!(ts.contains(want), "{ts}");
        }
    }
}
