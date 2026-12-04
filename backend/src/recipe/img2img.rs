//! Img2img ("Vary"): start sampling from an existing image instead of empty noise.
//!
//! Every arch compiler builds a txt2img graph whose sampler starts from an empty latent.
//! For an img2img job, [`finish_with_img2img`] loads the start image, scales and crops it to
//! the job's size, and encodes it in that latent's place. The sampler then only redraws the
//! last `denoise` part of its schedule, so the result keeps the start image's layout and
//! colours; at denoise 1 it is a new image.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::graph::{link_from_input, next_node_id};
use super::upscale_tail::{denoise_schedule_steps, RecipeWiring};
use super::values::value_i64;

/// Key of a generate's values that asks for img2img ([`Img2ImgRequest`]).
pub const IMG2IMG_KEY: &str = "img2img";

/// Key under `values.img2img` naming the start image's copy in ComfyUI's `input` folder.
/// Only the run sets it ([`set_img2img_image`]); the Studio sends a path.
const STAGED_IMAGE_KEY: &str = "image";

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
}

impl RecipeFlow {
    /// Every flow a Blueprint's `flowType` may name.
    pub const ALL: &'static [RecipeFlow] = &[RecipeFlow::Txt2Img, RecipeFlow::Img2Img];

    /// The `flowType` id.
    pub fn as_str(self) -> &'static str {
        match self {
            RecipeFlow::Txt2Img => "txt2img",
            RecipeFlow::Img2Img => "img2img",
        }
    }

    /// A Blueprint's `flowType`; empty means `txt2img` (manifests older than the field).
    pub fn parse(flow_type: &str) -> Option<Self> {
        match flow_type.trim() {
            "" | "txt2img" => Some(RecipeFlow::Txt2Img),
            "img2img" => Some(RecipeFlow::Img2Img),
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
    /// `values.img2img` is img2img whatever its Blueprint's `flowType`; a Blueprint whose
    /// `flowType` is `img2img` needs one.
    ///
    /// # Errors
    /// When `flow_type` is not a supported flow, or an `img2img` Blueprint gets no image.
    pub fn of_job(flow_type: &str, values: &HashMap<String, Value>) -> Result<Self, String> {
        let declared = Self::parse(flow_type).ok_or_else(|| {
            format!(
                "unsupported flowType '{}' (supported: {})",
                flow_type.trim(),
                Self::supported_list()
            )
        })?;
        if has_img2img(values) {
            return Ok(RecipeFlow::Img2Img);
        }
        if declared == RecipeFlow::Img2Img {
            return Err(
                "This Blueprint starts from an image. Pick one to start from first.".into(),
            );
        }
        Ok(RecipeFlow::Txt2Img)
    }
}

/// What the Studio sends as `values.img2img` to start a generate from an image ("Vary").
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
}

impl Img2ImgRequest {
    /// The denoise the job samples with: the one sent, else [`IMG2IMG_DENOISE_DEFAULT`].
    pub fn denoise_or_default(&self) -> f64 {
        self.denoise.unwrap_or(IMG2IMG_DENOISE_DEFAULT)
    }
}

/// True when `values` asks for img2img (has a `values.img2img` that is not null).
fn has_img2img(values: &HashMap<String, Value>) -> bool {
    values.get(IMG2IMG_KEY).is_some_and(|v| !v.is_null())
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
    Ok(Some(request))
}

/// Name `filename` (the start image's copy in ComfyUI's `input` folder) as the image the
/// job's `LoadImage` reads. Only a generate's run calls this, after staging the image.
///
/// # Errors
/// When `values.img2img` is missing or not an object.
pub fn set_img2img_image(
    values: &mut HashMap<String, Value>,
    filename: &str,
) -> Result<(), String> {
    let request = values
        .get_mut(IMG2IMG_KEY)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "no image to start from".to_string())?;
    request.insert(STAGED_IMAGE_KEY.into(), json!(filename));
    Ok(())
}

/// The staged image and denoise an img2img job compiles with; `None` for txt2img.
fn staged_img2img(values: &HashMap<String, Value>) -> Result<Option<(String, f64)>, String> {
    let Some(request) = read_img2img(values)? else {
        return Ok(None);
    };
    let image = values
        .get(IMG2IMG_KEY)
        .and_then(|v| v.get(STAGED_IMAGE_KEY))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "The image to start from was not loaded into ComfyUI.".to_string())?;
    Ok(Some((image.to_string(), request.denoise_or_default())))
}

/// Start the graph from the job's img2img image, when it has one: `LoadImage` ->
/// `ImageScale` (to the empty latent's size, centre-cropped to its shape) -> `VAEEncode`
/// in the empty latent's place, and the sampler redraws only `denoise` of its schedule.
/// A txt2img job's graph is returned unchanged.
///
/// # Errors
/// When `values.img2img` is not valid or not staged, or the wiring names a missing node.
pub(crate) fn finish_with_img2img(
    mut graph: Value,
    values: &HashMap<String, Value>,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    let Some((image, denoise)) = staged_img2img(values)? else {
        return Ok(graph);
    };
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

    let load_key = next_node_id(obj, IMG2IMG_FIRST_NODE).to_string();
    obj.insert(
        load_key.clone(),
        json!({ "class_type": "LoadImage", "inputs": { "image": image } }),
    );
    let scale_key = next_node_id(obj, IMG2IMG_FIRST_NODE).to_string();
    obj.insert(
        scale_key.clone(),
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
    // Same slot (LATENT at output 0), so the sampler's `latent_image` link stays as it is.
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

        let err = RecipeFlow::of_job("inpaint", &vary).unwrap_err();
        assert_eq!(
            err,
            "unsupported flowType 'inpaint' (supported: txt2img, img2img)"
        );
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
        set_img2img_image(&mut values, "oga_img2img_1.png").unwrap();
        assert_eq!(
            staged_img2img(&values),
            Ok(Some(("oga_img2img_1.png".to_string(), 0.4)))
        );
        assert_eq!(staged_img2img(&HashMap::new()), Ok(None));
        assert!(set_img2img_image(&mut HashMap::new(), "a.png").is_err());
    }

    #[test]
    fn the_request_round_trips_as_the_studio_sends_it() {
        let request = Img2ImgRequest {
            path: "C:/gallery/a.png".into(),
            denoise: Some(0.35),
            source_id: None,
        };
        let sent = serde_json::to_value(&request).unwrap();
        assert_eq!(
            sent,
            json!({ "path": "C:/gallery/a.png", "denoise": 0.35, "sourceId": null })
        );
        assert_eq!(read_img2img(&with(sent)), Ok(Some(request.clone())));
        // The Studio leaves `sourceId` out for a dropped image.
        let dropped = json!({ "path": "C:/gallery/a.png", "denoise": 0.35 });
        assert_eq!(read_img2img(&with(dropped)), Ok(Some(request)));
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
