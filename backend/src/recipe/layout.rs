//! Layout boxes: put labelled things where the user draws them ("a red car" in this box).
//!
//! Which archs take a layout, and how, is a fact of their profile
//! ([`super::ArchProfile::layout`]). FLUX 3 reads a layout table after its prompt (ComfyUI
//! v0.41.0, PR #17064): core `CreateBoundingBoxes` turns the boxes into prompt elements on a
//! 0-1000 grid, and `Flux3LayoutPrompt` appends them to the prompt as `obj_N` rows. The graph
//! wires them as Comfy-Org's FLUX 3 Image Klein templates do: `CreateBoundingBoxes`'
//! `elements` into `Flux3LayoutPrompt`'s `element`, and its prompt into the positive
//! `CLIPTextEncode`'s `text`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::defaults::size_val;
use super::graph::{next_node_id, replace_prompt_encode};
use super::upscale_tail::RecipeWiring;
use super::ArchProfile;
use crate::blueprints::ManifestFile;

/// Key of a generate's values that asks for a layout ([`LayoutRequest`]).
pub const LAYOUT_KEY: &str = "layout";

/// Most boxes one layout takes. FLUX 3's layout table has no set limit, but each box adds a
/// row to the prompt, and a crowded table steers less.
pub const LAYOUT_BOXES_MAX: usize = 12;

/// Longest label a box takes, in characters: a short description, not a second prompt.
pub const LAYOUT_LABEL_MAX_CHARS: usize = 200;

/// Smallest side a box can have, as a share of the image's side. Smaller boxes vanish on
/// `CreateBoundingBoxes`' 0-1000 grid and in the editor.
pub const LAYOUT_BOX_MIN: f64 = 0.02;

/// How far past the image's edge a box may reach and still count as inside it: the share
/// arithmetic of moving a box can land a hair past 1.
const EDGE_SLACK: f64 = 1e-6;

/// First node id a layout adds (an edit starts at 600).
const LAYOUT_FIRST_NODE: u64 = 700;

/// `CreateBoundingBoxes`' canvas `width` / `height` range.
const CANVAS_MIN: u32 = 64;
const CANVAS_MAX: u32 = 16384;

/// How an arch reads a layout, and so which nodes the graph uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LayoutMethod {
    /// FLUX 3: core `CreateBoundingBoxes` -> `Flux3LayoutPrompt`, whose prompt (the user's
    /// prompt with the layout table after it) the positive `CLIPTextEncode` encodes.
    Flux3LayoutPrompt,
}

/// One box of a layout: where it sits, as shares of the image's width and height (so it
/// keeps its place at any size), and what goes in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LayoutBox {
    /// Left edge, from 0 (the image's left) to 1.
    pub x: f64,
    /// Top edge, from 0 (the image's top) to 1.
    pub y: f64,
    /// Width, at least [`LAYOUT_BOX_MIN`]; `x + width` is at most 1.
    pub width: f64,
    /// Height, at least [`LAYOUT_BOX_MIN`]; `y + height` is at most 1.
    pub height: f64,
    /// What goes in the box ("a red car"), at most [`LAYOUT_LABEL_MAX_CHARS`] characters.
    pub label: String,
}

/// What the Studio sends as `values.layout` to place things where the user drew them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LayoutRequest {
    /// The boxes, background first and foreground last, as `CreateBoundingBoxes` takes them.
    /// Box N is `<obj_N>` in the layout table, so the prompt can name it. At most
    /// [`LAYOUT_BOXES_MAX`].
    pub boxes: Vec<LayoutBox>,
}

/// Read and check `values.layout`: `None` when the job has none (missing, null, or no
/// boxes).
///
/// # Errors
/// When it is not a layout, has too many boxes, or a box is outside the image, too small,
/// or has no label (or too long a one).
pub fn read_layout(values: &HashMap<String, Value>) -> Result<Option<LayoutRequest>, String> {
    let Some(raw) = values.get(LAYOUT_KEY).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let request: LayoutRequest = serde_json::from_value(raw.clone())
        .map_err(|e| format!("The layout boxes are not valid: {e}"))?;
    if request.boxes.is_empty() {
        return Ok(None);
    }
    if request.boxes.len() > LAYOUT_BOXES_MAX {
        return Err(format!(
            "A layout takes at most {LAYOUT_BOXES_MAX} boxes, not {}. Delete some.",
            request.boxes.len()
        ));
    }
    for (i, b) in request.boxes.iter().enumerate() {
        check_box(b).map_err(|why| format!("Layout box {}: {why}", i + 1))?;
    }
    Ok(Some(request))
}

/// Whether `b` sits inside the image, is big enough to see, and says what goes in it.
fn check_box(b: &LayoutBox) -> Result<(), String> {
    let numbers = [b.x, b.y, b.width, b.height];
    if numbers.iter().any(|n| !n.is_finite()) {
        return Err("its position is not a number".into());
    }
    if b.width < LAYOUT_BOX_MIN - EDGE_SLACK || b.height < LAYOUT_BOX_MIN - EDGE_SLACK {
        return Err("it is too small. Draw it bigger.".into());
    }
    let inside = |start: f64, size: f64| start >= -EDGE_SLACK && start + size <= 1.0 + EDGE_SLACK;
    if !inside(b.x, b.width) || !inside(b.y, b.height) {
        return Err("it reaches past the edge of the image".into());
    }
    let label = b.label.trim();
    if label.is_empty() {
        return Err("it has no label. Say what goes in it.".into());
    }
    if label.chars().count() > LAYOUT_LABEL_MAX_CHARS {
        return Err(format!(
            "its label is longer than {LAYOUT_LABEL_MAX_CHARS} characters"
        ));
    }
    Ok(())
}

/// Read `values.layout` (see [`read_layout`]) and the way the Blueprint's arch reads it.
///
/// # Errors
/// When the layout is not valid, or the arch takes none.
pub(crate) fn check_layout(
    profile: &ArchProfile,
    values: &HashMap<String, Value>,
) -> Result<Option<(LayoutRequest, LayoutMethod)>, String> {
    let Some(request) = read_layout(values)? else {
        return Ok(None);
    };
    let method = profile.layout.ok_or_else(|| {
        format!(
            "Layout boxes don't work with {} models. Clear them, or pick a Blueprint that takes them.",
            profile.label
        )
    })?;
    Ok(Some((request, method)))
}

/// Every box label in `values.layout`, as sent: the words the model reads besides the
/// prompt, for the prompt filter. Junk reads as no labels (the job is refused anyway).
pub fn layout_labels(values: &HashMap<String, Value>) -> Vec<&str> {
    values
        .get(LAYOUT_KEY)
        .and_then(|layout| layout.get("boxes"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|b| b.get("label").and_then(Value::as_str))
        .collect()
}

/// The pixel grid the boxes are drawn on: the finished image's size (an edit's comes from
/// its picture), kept in `CreateBoundingBoxes`' range. Only the boxes' shares of it reach the
/// prompt, so it only sets how finely they are rounded.
fn canvas_size(
    manifest: &ManifestFile,
    profile: &ArchProfile,
    values: &HashMap<String, Value>,
) -> (u32, u32) {
    let fit = |n: i64| n.clamp(i64::from(CANVAS_MIN), i64::from(CANVAS_MAX)) as u32;
    super::edit::edit_output_size(profile, &manifest.flow_type, values)
        .map(|(w, h)| (fit(i64::from(w)), fit(i64::from(h))))
        .unwrap_or_else(|| {
            let (w, h) = size_val(manifest, values);
            (fit(w), fit(h))
        })
}

/// `CreateBoundingBoxes`' `editor_state`: each box in pixels on the `width` x `height`
/// canvas, an object (`type` "obj") whose description is its label, with no colour palette
/// (`Flux3LayoutPrompt` reads none).
fn editor_state(request: &LayoutRequest, width: u32, height: u32) -> Vec<Value> {
    let px = |share: f64, side: u32| (share * f64::from(side)).round() as i64;
    request
        .boxes
        .iter()
        .map(|b| {
            json!({
                "x": px(b.x, width),
                "y": px(b.y, height),
                "width": px(b.width, width),
                "height": px(b.height, height),
                "metadata": {
                    "type": "obj",
                    "text": "",
                    "desc": b.label.trim(),
                    "palette": []
                }
            })
        })
        .collect()
}

/// ComfyUI reads a list in a prompt's inputs as a `[node, slot]` link, so a list value (a
/// widget's) goes wrapped in `{"__value__": …}`, which it unwraps, as its own frontend sends
/// it.
fn list_value(items: Vec<Value>) -> Value {
    json!({ "__value__": items })
}

/// Add the job's layout to the graph, when it has one, the way the arch reads it
/// ([`LayoutMethod`]). FLUX 3: `CreateBoundingBoxes` (the boxes on a canvas of the finished
/// image's size) -> `Flux3LayoutPrompt` (the prompt the sampler's plain `CLIPTextEncode`
/// encoded) -> a `CLIPTextEncode` of the same CLIP in its place on the sampler's positive
/// path. A zero-out of the plain encode on the negative path zeroes the new one, as the
/// template's does.
///
/// A job without one is returned unchanged. Runs after the LoRAs (the new encode reads the
/// LoRA'd CLIP) and the upscale tail, whose Ultimate SD Upscale tiles keep the plain prompt:
/// the boxes place things in the whole image, not in a tile. An edit runs after it and adds
/// its picture to the new conditioning.
///
/// # Errors
/// When `values.layout` is not valid, the arch takes none, or the sampler's positive comes
/// from no `CLIPTextEncode`.
pub(crate) fn finish_with_layout(
    mut graph: Value,
    values: &HashMap<String, Value>,
    manifest: &ManifestFile,
    profile: &ArchProfile,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    let Some((request, method)) = check_layout(profile, values)? else {
        return Ok(graph);
    };
    let (width, height) = canvas_size(manifest, profile, values);
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;
    match method {
        LayoutMethod::Flux3LayoutPrompt => {
            replace_prompt_encode(obj, wiring.sampler_id, LAYOUT_FIRST_NODE, |obj, encode| {
                let boxes = insert_node(
                    obj,
                    json!({
                        "class_type": "CreateBoundingBoxes",
                        "inputs": {
                            "width": width,
                            "height": height,
                            "editor_state": list_value(editor_state(&request, width, height)),
                            "last_incoming": list_value(Vec::new())
                        }
                    }),
                );
                let layout = insert_node(
                    obj,
                    json!({
                        "class_type": "Flux3LayoutPrompt",
                        "inputs": {
                            "prompt": encode.text,
                            "element": [boxes, 2]
                        }
                    }),
                );
                Ok(insert_node(
                    obj,
                    json!({
                        "class_type": "CLIPTextEncode",
                        "inputs": {
                            "text": [layout, 0],
                            "clip": encode.clip
                        }
                    }),
                ))
            })?;
        }
    }
    Ok(graph)
}

/// Insert `node` at the next free id from [`LAYOUT_FIRST_NODE`]; returns its key.
fn insert_node(obj: &mut Map<String, Value>, node: Value) -> String {
    let key = next_node_id(obj, LAYOUT_FIRST_NODE).to_string();
    obj.insert(key.clone(), node);
    key
}

/// The layout limits as TypeScript consts, for the generated bindings.
pub fn typescript_layout_consts() -> String {
    format!(
        "/** Most boxes one layout takes - generated from `recipe::LAYOUT_BOXES_MAX`. */\n\
         export const LAYOUT_BOXES_MAX = {LAYOUT_BOXES_MAX}\n\n\
         /** Longest layout box label, in characters - generated from `recipe::LAYOUT_LABEL_MAX_CHARS`. */\n\
         export const LAYOUT_LABEL_MAX_CHARS = {LAYOUT_LABEL_MAX_CHARS}\n\n\
         /** Smallest layout box side, as a share of the image's - generated from `recipe::LAYOUT_BOX_MIN`. */\n\
         export const LAYOUT_BOX_MIN = {LAYOUT_BOX_MIN}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{arch_profile, RecipeArch};

    fn with(layout: Value) -> HashMap<String, Value> {
        HashMap::from([(LAYOUT_KEY.to_string(), layout)])
    }

    fn one_box(b: Value) -> HashMap<String, Value> {
        with(json!({ "boxes": [b] }))
    }

    #[test]
    fn a_layout_is_read_and_checked() {
        assert_eq!(read_layout(&HashMap::new()), Ok(None));
        assert_eq!(read_layout(&with(Value::Null)), Ok(None));
        // No boxes is no layout.
        assert_eq!(read_layout(&with(json!({ "boxes": [] }))), Ok(None));
        let read = read_layout(&one_box(json!({
            "x": 0.1, "y": 0.2, "width": 0.5, "height": 0.25, "label": "a red car"
        })))
        .unwrap()
        .unwrap();
        assert_eq!(
            read.boxes,
            vec![LayoutBox {
                x: 0.1,
                y: 0.2,
                width: 0.5,
                height: 0.25,
                label: "a red car".into()
            }]
        );
        // A box flush with the far edges is inside, give or take float dust.
        assert!(read_layout(&one_box(json!({
            "x": 0.7, "y": 0.0, "width": 0.3000000001, "height": 1.0, "label": "a tree"
        })))
        .is_ok());
    }

    #[test]
    fn bad_boxes_are_refused_with_their_number() {
        let bad = |b: Value, why: &str| {
            let err = read_layout(&with(json!({ "boxes": [
                { "x": 0.0, "y": 0.0, "width": 0.5, "height": 0.5, "label": "sky" },
                b
            ] })))
            .unwrap_err();
            assert!(err.starts_with("Layout box 2: "), "{err}");
            assert!(err.contains(why), "{err}");
        };
        let at = |x: f64, y: f64, w: f64, h: f64, label: &str| json!({ "x": x, "y": y, "width": w, "height": h, "label": label });
        bad(at(0.6, 0.0, 0.5, 0.5, "car"), "past the edge");
        bad(at(0.0, -0.1, 0.5, 0.5, "car"), "past the edge");
        bad(at(0.0, 0.0, 0.01, 0.5, "car"), "too small");
        bad(at(0.0, 0.0, 0.5, 0.5, "   "), "no label");
        bad(
            at(0.0, 0.0, 0.5, 0.5, &"a".repeat(LAYOUT_LABEL_MAX_CHARS + 1)),
            "longer than",
        );
        assert!(read_layout(&with(json!({ "boxes": "a car" }))).is_err());
        assert!(read_layout(&one_box(json!({ "x": 0.1, "label": "car" }))).is_err());

        let many: Vec<Value> = (0..=LAYOUT_BOXES_MAX)
            .map(|_| at(0.0, 0.0, 0.5, 0.5, "car"))
            .collect();
        let err = read_layout(&with(json!({ "boxes": many }))).unwrap_err();
        assert!(err.contains("at most 12 boxes"), "{err}");
    }

    #[test]
    fn only_archs_that_take_a_layout_accept_one() {
        let values = one_box(json!({
            "x": 0.1, "y": 0.1, "width": 0.5, "height": 0.5, "label": "a red car"
        }));
        let (request, method) = check_layout(&arch_profile(RecipeArch::Flux3), &values)
            .unwrap()
            .unwrap();
        assert_eq!(request.boxes.len(), 1);
        assert_eq!(method, LayoutMethod::Flux3LayoutPrompt);
        let err = check_layout(&arch_profile(RecipeArch::Sdxl), &values).unwrap_err();
        assert!(err.contains("don't work with SDXL models"), "{err}");
        // No layout is fine anywhere.
        assert_eq!(
            check_layout(&arch_profile(RecipeArch::Sdxl), &HashMap::new()),
            Ok(None)
        );
    }

    #[test]
    fn the_labels_are_read_even_from_junk() {
        let values = with(json!({ "boxes": [
            { "label": "a red car" },
            { "x": 1 },
            { "label": 3 },
            { "label": "a dog" }
        ] }));
        assert_eq!(layout_labels(&values), vec!["a red car", "a dog"]);
        assert!(layout_labels(&HashMap::new()).is_empty());
        assert!(layout_labels(&with(json!("a car"))).is_empty());
    }

    #[test]
    fn the_editor_state_is_in_pixels_with_the_label_as_its_description() {
        let request = LayoutRequest {
            boxes: vec![LayoutBox {
                x: 0.25,
                y: 0.5,
                width: 0.5,
                height: 0.25,
                label: "  a red car ".into(),
            }],
        };
        assert_eq!(
            editor_state(&request, 1024, 768),
            vec![json!({
                "x": 256, "y": 384, "width": 512, "height": 192,
                "metadata": { "type": "obj", "text": "", "desc": "a red car", "palette": [] }
            })]
        );
    }

    #[test]
    fn the_typescript_consts_match_the_limits() {
        let ts = typescript_layout_consts();
        for want in [
            "export const LAYOUT_BOXES_MAX = 12\n",
            "export const LAYOUT_LABEL_MAX_CHARS = 200\n",
            "export const LAYOUT_BOX_MIN = 0.02\n",
        ] {
            assert!(ts.contains(want), "{ts}");
        }
    }

    #[test]
    fn the_method_goes_out_as_camel_case() {
        assert_eq!(
            serde_json::to_value(LayoutMethod::Flux3LayoutPrompt).unwrap(),
            json!("flux3LayoutPrompt")
        );
    }
}
