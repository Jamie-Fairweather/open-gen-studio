//! Img2img ("Vary"): start sampling from an existing image instead of empty noise.
//!
//! Every arch compiler builds a txt2img graph whose sampler starts from an empty latent.
//! For an img2img job, [`finish_with_img2img`] loads the start image, scales and crops it to
//! the job's size, and encodes it in that latent's place. The sampler then only redraws the
//! last `denoise` part of its schedule, so the result keeps the start image's layout and
//! colours; at denoise 1 it is a new image. A Vary with a painted mask or an outpaint
//! repaints only part of the image ([`super::inpaint`]). An Edit sends its picture the same
//! way, but the picture goes into the conditioning instead ([`super::edit`]).

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::controlnet::read_controlnet;
use super::graph::{link_from_input, next_node_id};
use super::inpaint::{
    finish_with_repaint, insert_node, InpaintArea, InpaintPlan, OutpaintRequest, PixelBox,
};
use super::layout::read_layout;
use super::upscale_tail::{denoise_schedule_steps, RecipeWiring};
use super::values::value_i64;

/// Key of a generate's values that asks for img2img ([`Img2ImgRequest`]).
pub const IMG2IMG_KEY: &str = "img2img";

/// Key under `values.img2img` naming the start image's copy in ComfyUI's `input` folder.
/// Only the run sets it ([`set_img2img_image`]); the Studio sends a path.
const STAGED_IMAGE_KEY: &str = "image";

/// Key under `values.img2img` naming the painted mask's copy in ComfyUI's `input` folder.
/// Only the run sets it ([`set_img2img_mask`]); the Studio sends `maskPath`.
const STAGED_MASK_KEY: &str = "maskImage";

/// Key under `values.img2img` holding the start image's size as ComfyUI loads it
/// (`{ "width", "height" }`). Only the run sets it ([`set_img2img_image`]); an inpaint pastes
/// its result back onto an image of that size.
const STAGED_SIZE_KEY: &str = "imageSize";

/// Key under `values.img2img` holding the painted mask's bounding box in the start image's
/// pixels ([`PixelBox`]), missing when nothing is painted. Only the run sets it
/// ([`set_img2img_mask`]).
const STAGED_MASK_BOX_KEY: &str = "maskBox";

/// Lowest denoise a Vary takes: below it the sampler changes next to nothing.
pub const IMG2IMG_DENOISE_MIN: f64 = 0.05;
/// Highest denoise a Vary takes: 1 redraws the whole image.
pub const IMG2IMG_DENOISE_MAX: f64 = 1.0;
/// Denoise a Vary starts at: keeps the layout and colours, redraws the details.
pub const IMG2IMG_DENOISE_DEFAULT: f64 = 0.6;

/// First node id img2img adds (LoRAs start at 100, the upscale tail at 200).
const IMG2IMG_FIRST_NODE: u64 = 300;

/// What a recipe graph starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecipeFlow {
    /// A new image from empty noise.
    Txt2Img,
    /// An existing image, partly redrawn ([`Img2ImgRequest`]).
    Img2Img,
    /// An existing image, redrawn only under a painted mask or in an outpaint's new border
    /// ([`Img2ImgRequest::repaints`]).
    Inpaint,
    /// A new image made from an existing one and an instruction in the prompt ("make the
    /// sky purple"), on archs whose profile edits ([`Img2ImgRequest::edit`],
    /// [`super::edit`]).
    Edit,
}

impl RecipeFlow {
    /// Every flow a Blueprint's `flowType` may name.
    pub const ALL: &'static [RecipeFlow] = &[
        RecipeFlow::Txt2Img,
        RecipeFlow::Img2Img,
        RecipeFlow::Inpaint,
        RecipeFlow::Edit,
    ];

    /// The `flowType` id.
    pub fn as_str(self) -> &'static str {
        match self {
            RecipeFlow::Txt2Img => "txt2img",
            RecipeFlow::Img2Img => "img2img",
            RecipeFlow::Inpaint => "inpaint",
            RecipeFlow::Edit => "edit",
        }
    }

    /// A Blueprint's `flowType`; empty means `txt2img` (manifests older than the field).
    pub fn parse(flow_type: &str) -> Option<Self> {
        match flow_type.trim() {
            "" | "txt2img" => Some(RecipeFlow::Txt2Img),
            "img2img" => Some(RecipeFlow::Img2Img),
            "inpaint" => Some(RecipeFlow::Inpaint),
            "edit" => Some(RecipeFlow::Edit),
            _ => None,
        }
    }

    /// Comma-separated flow ids, for messages.
    pub fn supported_list() -> String {
        Self::ALL
            .iter()
            .map(|f| f.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The flow a job compiles as. Any recipe can start from an image, so a job that sends
    /// `values.img2img` is img2img whatever its Blueprint's `flowType`, inpaint when that
    /// image has a mask or an outpaint, and edit when it is sent to edit. A Blueprint whose
    /// `flowType` is `img2img` needs an image; one whose `flowType` is `inpaint` needs an
    /// image with a mask or an outpaint; one whose `flowType` is `edit` needs an image to
    /// edit. Whether the Blueprint's arch can edit is checked with it ([`super::check_flow`]).
    ///
    /// # Errors
    /// When `flow_type` is not a supported flow, `values.img2img` is not valid, or the
    /// Blueprint's flow gets less than it needs.
    pub fn of_job(flow_type: &str, values: &HashMap<String, Value>) -> Result<Self, String> {
        let declared = Self::parse(flow_type).ok_or_else(|| {
            format!(
                "unsupported flowType '{}' (supported: {})",
                flow_type.trim(),
                Self::supported_list()
            )
        })?;
        let flow = match read_img2img(values)? {
            Some(request) if request.edit => RecipeFlow::Edit,
            Some(request) if request.repaints() => RecipeFlow::Inpaint,
            Some(_) => RecipeFlow::Img2Img,
            None => RecipeFlow::Txt2Img,
        };
        match (declared, flow) {
            (RecipeFlow::Edit, RecipeFlow::Txt2Img) => {
                Err("This Blueprint edits a picture. Pick one to edit first.".into())
            }
            (RecipeFlow::Img2Img | RecipeFlow::Inpaint, RecipeFlow::Txt2Img) => Err(
                "This Blueprint starts from an image. Pick one to start from first.".into(),
            ),
            (RecipeFlow::Inpaint, RecipeFlow::Img2Img | RecipeFlow::Edit) => Err(
                "This Blueprint repaints part of an image. Paint a mask or extend the canvas first."
                    .into(),
            ),
            (RecipeFlow::Edit, RecipeFlow::Img2Img | RecipeFlow::Inpaint) => Err(
                "This Blueprint edits a picture from your words. Switch the picture to Edit first."
                    .into(),
            ),
            _ => Ok(flow),
        }
    }
}

/// What the Studio sends as `values.img2img` to start a generate from an image ("Vary"), or
/// to edit one ("Edit", with [`Img2ImgRequest::edit`] set).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Img2ImgRequest {
    /// The image to start from: a gallery image, or an image the user dropped, pasted or
    /// picked (saved by `save_temp_tool_image`). Nothing else on disk is read.
    pub path: String,
    /// How much of the image is redrawn, from [`IMG2IMG_DENOISE_MIN`] to
    /// [`IMG2IMG_DENOISE_MAX`]. Missing means [`IMG2IMG_DENOISE_DEFAULT`].
    #[serde(default)]
    pub denoise: Option<f64>,
    /// The gallery row of the image, when it came from the gallery. The new image's record
    /// links back to it.
    #[serde(default)]
    pub source_id: Option<String>,
    /// Inpaint: a mask the user painted over the image (white is repainted, black is kept),
    /// saved by `save_temp_tool_image`. It may be any size; the run scales it to the image.
    /// Missing or empty repaints the whole image (a plain Vary).
    #[serde(default)]
    pub mask_path: Option<String>,
    /// Outpaint: grow the canvas around the image and paint the new border. An outpaint
    /// that adds nothing is none.
    #[serde(default)]
    pub outpaint: Option<OutpaintRequest>,
    /// Inpaint: how much of the picture is sampled. Missing means [`InpaintArea::Mask`]. An
    /// outpaint always samples the whole canvas.
    #[serde(default)]
    pub inpaint_area: Option<InpaintArea>,
    /// Edit: make a new image from this one as the prompt says ("make the sky purple")
    /// rather than redraw it ([`RecipeFlow::Edit`]). The image goes into the conditioning as
    /// a reference and the new image is sampled from noise at its shape, so `denoise` is not
    /// used and a mask or an outpaint is refused. Missing or false is a Vary. Only archs
    /// whose profile edits take it ([`super::ArchProfile::edit`]).
    #[serde(default)]
    pub edit: bool,
}

impl Img2ImgRequest {
    /// The denoise the job samples with: the one sent, else [`IMG2IMG_DENOISE_DEFAULT`].
    pub fn denoise_or_default(&self) -> f64 {
        self.denoise.unwrap_or(IMG2IMG_DENOISE_DEFAULT)
    }

    /// The painted mask's path, when there is one.
    pub fn mask(&self) -> Option<&str> {
        self.mask_path.as_deref().filter(|p| !p.trim().is_empty())
    }

    /// The outpaint, when it grows the canvas.
    pub fn growth(&self) -> Option<&OutpaintRequest> {
        self.outpaint.as_ref().filter(|o| o.grows())
    }

    /// True when only part of the image is repainted: it has a mask or an outpaint
    /// ([`RecipeFlow::Inpaint`]).
    pub fn repaints(&self) -> bool {
        self.mask().is_some() || self.growth().is_some()
    }
}

/// Read and check `values.img2img`: `None` when the job starts from noise.
///
/// # Errors
/// When it is not a request, names no image, or its denoise is out of range.
pub fn read_img2img(values: &HashMap<String, Value>) -> Result<Option<Img2ImgRequest>, String> {
    let Some(raw) = values.get(IMG2IMG_KEY).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let request: Img2ImgRequest = serde_json::from_value(raw.clone())
        .map_err(|e| format!("The Vary settings are not valid: {e}"))?;
    if request.path.trim().is_empty() {
        return Err("No image to start from. Pick one first.".into());
    }
    let d = request.denoise_or_default();
    if !d.is_finite() || !(IMG2IMG_DENOISE_MIN..=IMG2IMG_DENOISE_MAX).contains(&d) {
        return Err(format!(
            "Vary strength must be between {IMG2IMG_DENOISE_MIN} and {IMG2IMG_DENOISE_MAX}, not {d}"
        ));
    }
    if let Some(outpaint) = &request.outpaint {
        outpaint.check()?;
    }
    if request.edit && request.repaints() {
        return Err(
            "Edit changes the picture from your words, so it can't use a mask or an outpaint. Remove them, or switch back to Vary."
                .into(),
        );
    }
    Ok(Some(request))
}

/// Name `filename` (the start image's copy in ComfyUI's `input` folder) as the image the
/// job's `LoadImage` reads, `(width, height)` pixels as ComfyUI loads it. Only a generate's
/// run calls this, after staging the image.
///
/// # Errors
/// When `values.img2img` is missing or not an object.
pub fn set_img2img_image(
    values: &mut HashMap<String, Value>,
    filename: &str,
    (width, height): (u32, u32),
) -> Result<(), String> {
    let request = values
        .get_mut(IMG2IMG_KEY)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "no image to start from".to_string())?;
    request.insert(STAGED_IMAGE_KEY.into(), json!(filename));
    request.insert(
        STAGED_SIZE_KEY.into(),
        json!({ "width": width, "height": height }),
    );
    Ok(())
}

/// Name `filename` (the painted mask's copy in ComfyUI's `input` folder) as the mask the
/// job's inpaint reads, `painted` the bounding box of its painted pixels in the start image's
/// pixels (`None` when nothing is painted). Only a generate's run calls this, after staging
/// the mask.
///
/// # Errors
/// When `values.img2img` is missing or not an object.
pub fn set_img2img_mask(
    values: &mut HashMap<String, Value>,
    filename: &str,
    painted: Option<PixelBox>,
) -> Result<(), String> {
    let request = values
        .get_mut(IMG2IMG_KEY)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "no image to start from".to_string())?;
    request.insert(STAGED_MASK_KEY.into(), json!(filename));
    match painted {
        Some(b) => request.insert(STAGED_MASK_BOX_KEY.into(), json!(b)),
        None => request.remove(STAGED_MASK_BOX_KEY),
    };
    Ok(())
}

/// The finished image's size for an inpaint job the run has staged: the start image's size
/// plus the outpaint's border. `None` for any other job, or when the start image's size was
/// not staged.
pub fn inpaint_output_size(values: &HashMap<String, Value>) -> Option<(u32, u32)> {
    let request = read_img2img(values).ok().flatten()?;
    if !request.repaints() {
        return None;
    }
    let (width, height) = staged_size(values)?;
    let (left, top, right, bottom) = request
        .growth()
        .map_or((0, 0, 0, 0), |o| (o.left, o.top, o.right, o.bottom));
    Some((width + left + right, height + top + bottom))
}

/// The start image's size the run staged, if any.
pub(crate) fn staged_size(values: &HashMap<String, Value>) -> Option<(u32, u32)> {
    let size = values.get(IMG2IMG_KEY)?.get(STAGED_SIZE_KEY)?;
    let side = |key: &str| {
        size.get(key)
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
    };
    Some((side("width")?, side("height")?))
}

/// What an img2img job compiles with once the run has staged its files.
#[derive(Debug, PartialEq)]
struct StagedImg2Img {
    request: Img2ImgRequest,
    /// The start image's copy in ComfyUI's `input` folder.
    image: String,
    /// The painted mask's copy, when the request has a mask.
    mask: Option<String>,
}

/// The staged file named under `key` in `values.img2img`, or `missing` as the error.
fn staged_file(
    values: &HashMap<String, Value>,
    key: &str,
    missing: &str,
) -> Result<String, String> {
    values
        .get(IMG2IMG_KEY)
        .and_then(|v| v.get(key))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| missing.to_string())
}

/// The start image's copy in ComfyUI's `input` folder, as the run staged it for a job that
/// sends `values.img2img` (an Edit reads its picture from it too).
///
/// # Errors
/// When the run has not staged it.
pub(crate) fn staged_start_image(values: &HashMap<String, Value>) -> Result<String, String> {
    staged_file(
        values,
        STAGED_IMAGE_KEY,
        "The image to start from was not loaded into ComfyUI.",
    )
}

/// The request and its staged image (and mask) an img2img job compiles with; `None` for
/// txt2img.
fn staged_img2img(values: &HashMap<String, Value>) -> Result<Option<StagedImg2Img>, String> {
    let Some(request) = read_img2img(values)? else {
        return Ok(None);
    };
    let image = staged_start_image(values)?;
    let mask = match request.mask() {
        Some(_) => Some(staged_file(
            values,
            STAGED_MASK_KEY,
            "The inpaint mask was not loaded into ComfyUI.",
        )?),
        None => None,
    };
    Ok(Some(StagedImg2Img {
        request,
        image,
        mask,
    }))
}

/// What an inpaint job the run has staged samples and where it goes ([`InpaintPlan`]);
/// `None` for a job that doesn't repaint part of its image. A job that asks for the whole
/// picture ([`InpaintArea::Whole`]), is steered by a ControlNet image (which shows the
/// whole picture), or places layout boxes (drawn on the whole picture), samples the whole
/// canvas.
///
/// # Errors
/// When the request is not valid, the start image's size was not staged, or nothing is
/// painted on the mask of a job without an outpaint.
pub(crate) fn inpaint_plan(values: &HashMap<String, Value>) -> Result<Option<InpaintPlan>, String> {
    let Some(request) = read_img2img(values)?.filter(Img2ImgRequest::repaints) else {
        return Ok(None);
    };
    let size = staged_size(values)
        .ok_or_else(|| "The image to start from was not loaded into ComfyUI.".to_string())?;
    let painted = match request.mask() {
        Some(_) => values
            .get(IMG2IMG_KEY)
            .and_then(|v| v.get(STAGED_MASK_BOX_KEY))
            .filter(|v| !v.is_null())
            .map(|v| serde_json::from_value::<PixelBox>(v.clone()))
            .transpose()
            .map_err(|e| format!("The inpaint mask's painted area is not valid: {e}"))?,
        None => None,
    };
    let whole = request.inpaint_area == Some(InpaintArea::Whole)
        || read_controlnet(values)?.is_some()
        || read_layout(values)?.is_some();
    InpaintPlan::new(size, request.growth(), painted, whole).map(Some)
}

/// Start the graph from the job's img2img image, when it has one: `LoadImage` ->
/// `ImageScale` (to the empty latent's size, centre-cropped to its shape) -> `VAEEncode`
/// in the empty latent's place, and the sampler redraws only `denoise` of its schedule.
/// With a mask or an outpaint, only the masked part is repainted and pasted back onto the
/// start image at its own size ([`super::inpaint`]; the empty latent already has the
/// inpaint's working size, [`super::inpaint::fit_job_to_inpaint`]). A txt2img job's graph
/// is returned unchanged, and so is an edit's: its picture is a reference, not a start
/// latent ([`super::edit::finish_with_edit`]).
///
/// # Errors
/// When `values.img2img` is not valid or not staged, or the wiring names a missing node.
pub(crate) fn finish_with_img2img(
    mut graph: Value,
    values: &HashMap<String, Value>,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    let Some(staged) = staged_img2img(values)?.filter(|s| !s.request.edit) else {
        return Ok(graph);
    };
    let plan = inpaint_plan(values)?;
    let denoise = staged.request.denoise_or_default();
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;

    let latent = obj
        .get(wiring.latent_id)
        .ok_or_else(|| format!("missing latent node {} for img2img", wiring.latent_id))?;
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
        IMG2IMG_FIRST_NODE,
        json!({ "class_type": "LoadImage", "inputs": { "image": staged.image } }),
    );
    match plan {
        Some(plan) => finish_with_repaint(
            obj,
            IMG2IMG_FIRST_NODE,
            wiring,
            (load_key, 0),
            staged.request.growth(),
            staged.mask.as_deref(),
            &plan,
            (&width, &height),
        )?,
        None => {
            let scale_key = insert_node(
                obj,
                IMG2IMG_FIRST_NODE,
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
            // Same slot (LATENT at output 0), so the sampler's `latent_image` link stays.
            obj.insert(
                wiring.latent_id.to_string(),
                json!({
                    "class_type": "VAEEncode",
                    "inputs": {
                        "pixels": [scale_key, 0],
                        "vae": [wiring.vae.0, wiring.vae.1]
                    }
                }),
            );
        }
    }

    set_sampler_denoise(obj, wiring.sampler_id, denoise)?;
    Ok(graph)
}

/// Make the sampler at `sampler_id` redraw only `denoise` of its schedule. A `KSampler`
/// takes it as an input. A `SamplerCustomAdvanced` samples whatever sigmas it is given, so
/// its scheduler is lengthened to `steps / denoise` and only the low-noise end goes in
/// (`SplitSigmasDenoise`, output 1), which keeps Steps the number of steps run.
fn set_sampler_denoise(
    obj: &mut Map<String, Value>,
    sampler_id: &str,
    denoise: f64,
) -> Result<(), String> {
    let class = obj
        .get(sampler_id)
        .and_then(|n| n.get("class_type"))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing sampler node {sampler_id} for img2img"))?
        .to_string();
    match class.as_str() {
        "KSampler" => {
            let inputs = node_inputs(obj, sampler_id)?;
            inputs.insert("denoise".into(), json!(denoise));
            Ok(())
        }
        "SamplerCustomAdvanced" => {
            let (scheduler_id, slot) = link_from_input(obj, sampler_id, "sigmas")?;
            let scheduler = node_inputs(obj, &scheduler_id)?;
            let steps = scheduler
                .get("steps")
                .and_then(value_i64)
                .ok_or_else(|| format!("scheduler {scheduler_id} has no steps"))?;
            scheduler.insert(
                "steps".into(),
                json!(denoise_schedule_steps(steps, denoise)),
            );
            let split_key = next_node_id(obj, IMG2IMG_FIRST_NODE).to_string();
            obj.insert(
                split_key.clone(),
                json!({
                    "class_type": "SplitSigmasDenoise",
                    "inputs": {
                        "sigmas": [scheduler_id, slot],
                        "denoise": denoise
                    }
                }),
            );
            // Output 1 = low_sigmas: the end of the schedule, never its pure-noise start.
            node_inputs(obj, sampler_id)?.insert("sigmas".into(), json!([split_key, 1]));
            Ok(())
        }
        other => Err(format!(
            "img2img can't set the denoise of a {other} sampler (node {sampler_id})"
        )),
    }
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

/// The Vary denoise range and default as TypeScript consts, for the generated bindings.
pub fn typescript_img2img_consts() -> String {
    format!(
        "/** Lowest Vary strength (img2img denoise) - generated from `recipe::IMG2IMG_DENOISE_MIN`. */\n\
         export const IMG2IMG_DENOISE_MIN = {IMG2IMG_DENOISE_MIN}\n\n\
         /** Highest Vary strength (1 redraws the whole image) - generated from `recipe::IMG2IMG_DENOISE_MAX`. */\n\
         export const IMG2IMG_DENOISE_MAX = {:.1}\n\n\
         /** Vary strength a start image begins at - generated from `recipe::IMG2IMG_DENOISE_DEFAULT`. */\n\
         export const IMG2IMG_DENOISE_DEFAULT = {IMG2IMG_DENOISE_DEFAULT}\n",
        IMG2IMG_DENOISE_MAX
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::inpaint::OutpaintEdgeFill;

    fn with(img2img: Value) -> HashMap<String, Value> {
        HashMap::from([(IMG2IMG_KEY.to_string(), img2img)])
    }

    #[test]
    fn the_flow_comes_from_the_blueprint_and_the_job() {
        let none = HashMap::new();
        let vary = with(json!({ "path": "C:/gallery/a.png" }));
        for declared in ["", "txt2img", " txt2img "] {
            assert_eq!(RecipeFlow::of_job(declared, &none), Ok(RecipeFlow::Txt2Img));
            // Any recipe can start from an image.
            assert_eq!(RecipeFlow::of_job(declared, &vary), Ok(RecipeFlow::Img2Img));
        }
        assert_eq!(
            RecipeFlow::of_job("img2img", &vary),
            Ok(RecipeFlow::Img2Img)
        );
        let err = RecipeFlow::of_job("img2img", &none).unwrap_err();
        assert!(err.contains("starts from an image"), "{err}");
        // A null img2img (a cleared start image) is no image.
        assert!(RecipeFlow::of_job("img2img", &with(Value::Null)).is_err());
        assert_eq!(
            RecipeFlow::of_job("txt2img", &with(Value::Null)),
            Ok(RecipeFlow::Txt2Img)
        );

        let err = RecipeFlow::of_job("outpaint", &vary).unwrap_err();
        assert_eq!(
            err,
            "unsupported flowType 'outpaint' (supported: txt2img, img2img, inpaint, edit)"
        );
    }

    #[test]
    fn an_edit_request_makes_the_job_an_edit() {
        let edit = with(json!({ "path": "C:/gallery/a.png", "edit": true }));
        let vary = with(json!({ "path": "C:/gallery/a.png", "edit": false }));
        // Any recipe can be sent an edit; whether its arch edits is checked with it.
        for declared in ["", "txt2img", "img2img", "edit"] {
            assert_eq!(RecipeFlow::of_job(declared, &edit), Ok(RecipeFlow::Edit));
        }
        assert_eq!(RecipeFlow::of_job("", &vary), Ok(RecipeFlow::Img2Img));

        // An edit Blueprint needs a picture, sent to edit.
        let err = RecipeFlow::of_job("edit", &HashMap::new()).unwrap_err();
        assert_eq!(
            err,
            "This Blueprint edits a picture. Pick one to edit first."
        );
        let err =
            RecipeFlow::of_job("edit", &with(json!({ "path": " ", "edit": true }))).unwrap_err();
        assert!(err.contains("No image to start from"), "{err}");
        let err = RecipeFlow::of_job("edit", &vary).unwrap_err();
        assert!(err.contains("Switch the picture to Edit"), "{err}");
        // An inpaint Blueprint repaints under a mask, which an edit never has.
        let err = RecipeFlow::of_job("inpaint", &edit).unwrap_err();
        assert!(err.contains("repaints part of an image"), "{err}");

        // An edit changes the whole picture: a mask or an outpaint is refused.
        for bad in [
            json!({ "path": "a.png", "edit": true, "maskPath": "C:/uploads/m.png" }),
            json!({ "path": "a.png", "edit": true, "outpaint": { "top": 64 } }),
        ] {
            let err = RecipeFlow::of_job("", &with(bad.clone())).unwrap_err();
            assert!(
                err.contains("can't use a mask or an outpaint"),
                "{bad}: {err}"
            );
        }
        // A blank mask and an outpaint of nothing are none.
        let blank = with(json!({ "path": "a.png", "edit": true, "maskPath": "", "outpaint": {} }));
        assert_eq!(RecipeFlow::of_job("", &blank), Ok(RecipeFlow::Edit));
    }

    #[test]
    fn a_mask_or_an_outpaint_makes_the_job_an_inpaint() {
        let masked = with(json!({ "path": "a.png", "maskPath": "C:/uploads/m.png" }));
        let grown = with(json!({ "path": "a.png", "outpaint": { "right": 256 } }));
        let vary = with(json!({ "path": "a.png", "maskPath": " ", "outpaint": {} }));
        for declared in ["", "txt2img", "img2img", "inpaint"] {
            assert_eq!(
                RecipeFlow::of_job(declared, &masked),
                Ok(RecipeFlow::Inpaint)
            );
            assert_eq!(
                RecipeFlow::of_job(declared, &grown),
                Ok(RecipeFlow::Inpaint)
            );
        }
        // A blank mask and an outpaint of nothing are none: a plain Vary.
        assert_eq!(RecipeFlow::of_job("", &vary), Ok(RecipeFlow::Img2Img));
        let err = RecipeFlow::of_job("inpaint", &vary).unwrap_err();
        assert!(err.contains("repaints part of an image"), "{err}");
        let err = RecipeFlow::of_job("inpaint", &HashMap::new()).unwrap_err();
        assert!(err.contains("starts from an image"), "{err}");
        // A bad request fails the flow, not just the compile.
        let bad = with(json!({ "path": "a.png", "outpaint": { "top": 99999 } }));
        let err = RecipeFlow::of_job("", &bad).unwrap_err();
        assert!(err.contains("at most 2048 pixels"), "{err}");
    }

    #[test]
    fn a_request_is_read_with_its_default_and_checked() {
        assert_eq!(read_img2img(&HashMap::new()), Ok(None));
        assert_eq!(read_img2img(&with(Value::Null)), Ok(None));

        let read = read_img2img(&with(json!({ "path": "a.png", "sourceId": "g1" })))
            .unwrap()
            .unwrap();
        assert_eq!(read.path, "a.png");
        assert_eq!(read.denoise_or_default(), IMG2IMG_DENOISE_DEFAULT);
        // A null denoise (the type allows it) is the default too.
        let null = read_img2img(&with(json!({ "path": "a.png", "denoise": null })));
        assert_eq!(null.unwrap().unwrap().denoise_or_default(), 0.6);
        assert_eq!(read.source_id.as_deref(), Some("g1"));

        for (bad, want) in [
            (json!({ "path": "  " }), "No image to start from"),
            (json!({ "denoise": 0.5 }), "Vary settings are not valid"),
            (json!("a.png"), "Vary settings are not valid"),
            (
                json!({ "path": "a.png", "denoise": "lots" }),
                "Vary settings are not valid",
            ),
            (
                json!({ "path": "a.png", "denoise": 0.01 }),
                "Vary strength must be between 0.05 and 1, not 0.01",
            ),
            (
                json!({ "path": "a.png", "denoise": 1.5 }),
                "Vary strength must be between 0.05 and 1, not 1.5",
            ),
        ] {
            let err = read_img2img(&with(bad.clone())).unwrap_err();
            assert!(err.contains(want), "{bad}: {err}");
        }
        // Both ends are allowed.
        for d in [IMG2IMG_DENOISE_MIN, IMG2IMG_DENOISE_MAX] {
            assert!(read_img2img(&with(json!({ "path": "a.png", "denoise": d }))).is_ok());
        }
    }

    #[test]
    fn the_run_names_the_staged_copy() {
        let mut values = with(json!({ "path": "C:/gallery/a.png", "denoise": 0.4 }));
        let err = staged_img2img(&values).unwrap_err();
        assert!(err.contains("not loaded into ComfyUI"), "{err}");
        set_img2img_image(&mut values, "oga_img2img_1.png", (800, 600)).unwrap();
        let staged = staged_img2img(&values).unwrap().unwrap();
        assert_eq!(staged.image, "oga_img2img_1.png");
        assert_eq!(staged.mask, None);
        assert_eq!(staged.request.denoise_or_default(), 0.4);
        assert_eq!(staged_size(&values), Some((800, 600)));
        // A plain Vary is no inpaint: it has no plan and keeps the job's size.
        assert_eq!(inpaint_plan(&values), Ok(None));
        assert_eq!(inpaint_output_size(&values), None);
        assert_eq!(staged_img2img(&HashMap::new()), Ok(None));
        assert!(set_img2img_image(&mut HashMap::new(), "a.png", (1, 1)).is_err());
        assert!(set_img2img_mask(&mut HashMap::new(), "m.png", None).is_err());

        // A mask must be staged too, with the box of what is painted on it.
        let mut values = with(json!({ "path": "a.png", "maskPath": "C:/uploads/m.png" }));
        let err = inpaint_plan(&values).unwrap_err();
        assert!(err.contains("not loaded into ComfyUI"), "{err}");
        set_img2img_image(&mut values, "oga_img2img_2.png", (800, 600)).unwrap();
        let err = staged_img2img(&values).unwrap_err();
        assert!(err.contains("inpaint mask was not loaded"), "{err}");
        set_img2img_mask(&mut values, "oga_mask_2.png", None).unwrap();
        let staged = staged_img2img(&values).unwrap().unwrap();
        assert_eq!(staged.mask.as_deref(), Some("oga_mask_2.png"));
        let err = inpaint_plan(&values).unwrap_err();
        assert!(err.contains("Nothing is painted"), "{err}");

        // The kitten's head: small enough to crop around.
        let head = PixelBox {
            x: 500,
            y: 200,
            width: 120,
            height: 100,
        };
        set_img2img_mask(&mut values, "oga_mask_2.png", Some(head)).unwrap();
        let plan = inpaint_plan(&values).unwrap().unwrap();
        assert_eq!(plan.canvas, (800, 600));
        assert!(plan.crops());
        assert_eq!(inpaint_output_size(&values), Some((800, 600)));
        // Painting again over nothing drops the old box.
        set_img2img_mask(&mut values, "oga_mask_3.png", None).unwrap();
        assert!(inpaint_plan(&values).is_err());

        // Asking for the whole picture samples the whole canvas; around the mask crops.
        set_img2img_mask(&mut values, "oga_mask_2.png", Some(head)).unwrap();
        for (area, crops) in [("whole", false), ("mask", true)] {
            values.get_mut(IMG2IMG_KEY).unwrap()["inpaintArea"] = json!(area);
            let plan = inpaint_plan(&values).unwrap().unwrap();
            assert_eq!(plan.crops(), crops, "{area}: {plan:?}");
        }

        // A ControlNet image shows the whole picture, so the whole canvas is sampled.
        values.insert(
            "controlnet".into(),
            json!({ "path": "c.png", "controlType": "depth", "model": "u.safetensors" }),
        );
        let plan = inpaint_plan(&values).unwrap().unwrap();
        assert!(!plan.crops(), "{plan:?}");

        // An outpaint grows the finished image.
        let mut values = with(json!({ "path": "a.png", "outpaint": { "right": 96, "top": 8 } }));
        set_img2img_image(&mut values, "oga_img2img_4.png", (800, 600)).unwrap();
        assert_eq!(inpaint_output_size(&values), Some((896, 608)));
        let plan = inpaint_plan(&values).unwrap().unwrap();
        assert_eq!(plan.canvas, (896, 608));
        assert!(!plan.crops());
    }

    #[test]
    fn the_request_round_trips_as_the_studio_sends_it() {
        let request = Img2ImgRequest {
            path: "C:/gallery/a.png".into(),
            denoise: Some(0.35),
            source_id: None,
            mask_path: None,
            outpaint: None,
            inpaint_area: None,
            edit: false,
        };
        let sent = serde_json::to_value(&request).unwrap();
        assert_eq!(
            sent,
            json!({
                "path": "C:/gallery/a.png",
                "denoise": 0.35,
                "sourceId": null,
                "maskPath": null,
                "outpaint": null,
                "inpaintArea": null,
                "edit": false
            })
        );
        assert_eq!(read_img2img(&with(sent)), Ok(Some(request.clone())));
        // The Studio leaves `sourceId`, `maskPath` and `outpaint` out when it has none.
        let dropped = json!({ "path": "C:/gallery/a.png", "denoise": 0.35 });
        assert_eq!(read_img2img(&with(dropped)), Ok(Some(request)));

        let inpaint = json!({
            "path": "C:/gallery/a.png",
            "maskPath": "C:/uploads/m.png",
            "outpaint": { "left": 64, "bottom": 128, "feathering": 24 }
        });
        let read = read_img2img(&with(inpaint)).unwrap().unwrap();
        assert_eq!(read.mask(), Some("C:/uploads/m.png"));
        let growth = read.growth().unwrap();
        assert_eq!((growth.left, growth.top, growth.bottom), (64, 0, 128));
        assert_eq!(growth.feathering_or_default(), 24);
        assert_eq!(growth.edge_fill_or_default(), OutpaintEdgeFill::Mirror);
        assert!(read.repaints());
        assert_eq!(read.inpaint_area, None);

        // The edge fill: mirrored unless the Studio asks for plain grey.
        for (sent, want) in [
            (json!("mirror"), OutpaintEdgeFill::Mirror),
            (json!("plain"), OutpaintEdgeFill::Plain),
            (json!(null), OutpaintEdgeFill::Mirror),
        ] {
            let grown = json!({ "path": "a.png", "outpaint": { "top": 64, "edgeFill": sent } });
            let read = read_img2img(&with(grown)).unwrap().unwrap();
            assert_eq!(read.growth().unwrap().edge_fill_or_default(), want);
        }
        let junk = json!({ "path": "a.png", "outpaint": { "top": 64, "edgeFill": "smear" } });
        assert!(read_img2img(&with(junk)).is_err());

        let whole = json!({ "path": "a.png", "maskPath": "m.png", "inpaintArea": "whole" });
        let read = read_img2img(&with(whole)).unwrap().unwrap();
        assert_eq!(read.inpaint_area, Some(InpaintArea::Whole));
        let around = json!({ "path": "a.png", "maskPath": "m.png", "inpaintArea": "mask" });
        let read = read_img2img(&with(around)).unwrap().unwrap();
        assert_eq!(read.inpaint_area, Some(InpaintArea::Mask));
        let junk = json!({ "path": "a.png", "inpaintArea": "everything" });
        assert!(read_img2img(&with(junk)).is_err());

        // The Studio sends an edit with no strength: it doesn't redraw the picture.
        let edit = json!({ "path": "C:/gallery/a.png", "sourceId": "g1", "edit": true });
        let read = read_img2img(&with(edit)).unwrap().unwrap();
        assert!(read.edit);
        assert!(!read.repaints());
        assert_eq!(read.source_id.as_deref(), Some("g1"));
        let junk = json!({ "path": "a.png", "edit": "yes" });
        assert!(read_img2img(&with(junk)).is_err());
    }

    #[test]
    fn the_typescript_consts_match_the_range() {
        let ts = typescript_img2img_consts();
        assert!(
            ts.contains("export const IMG2IMG_DENOISE_MIN = 0.05\n"),
            "{ts}"
        );
        assert!(
            ts.contains("export const IMG2IMG_DENOISE_MAX = 1.0\n"),
            "{ts}"
        );
        assert!(
            ts.contains("export const IMG2IMG_DENOISE_DEFAULT = 0.6\n"),
            "{ts}"
        );
    }
}
