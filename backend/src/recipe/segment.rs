//! ComfyUI graphs that find a thing named in words and mask it, with the core
//! `WeVisOneDetect` node (ComfyUI v0.45.0, PR #17632) and the WeVisOne-VL model from the
//! catalog ([`crate::control_models::segmentation_file`]):
//! - Select by name ([`build_select_mask`]): the mask of what a phrase names ("the dog"), as a
//!   grey picture (white is selected), for the Studio's mask editor to paint on;
//! - Remove background ([`build_remove_background`]): the picture with everything but its
//!   main subject made see-through (a PNG with alpha).
//!
//! Every input name and value matches ComfyUI's source at our pinned tag (v0.46.0):
//! - `CLIPLoader` (`nodes.py`) loads the file from `text_encoders`; a WeVisOne-VL file is
//!   recognised from its weights (its mask decoder), whatever the `type` (`comfy/sd.py`).
//! - `WeVisOneDetect` (`comfy_extras/nodes_wevisone.py`) takes `clip`, `image`, `task` (a
//!   combo; `segmentation` asks for boxes and alpha mattes with the prompt the checkpoint
//!   was trained on), `query`, `individual_masks` (off: one union mask per picture) and
//!   `max_length`, and its optional `bboxes` (only for the `visual_prompt` task) is not
//!   sent. Its outputs are `masks` (slot 0), `bboxes`, `points` and the raw `text`. It has no
//!   subject or background output: Remove background asks it for the main subject. When
//!   nothing matches, the model answers `None` and the mask is all black.
//! - `JoinImageWithAlpha` (`comfy_extras/nodes_compositing.py`) stores `1 - alpha` as the
//!   picture's alpha (ComfyUI's masks mark what is cut away), so the subject's mask goes
//!   through `InvertMask` first. `SaveImage` writes a picture with four channels as an RGBA
//!   PNG.

use serde_json::{json, Value};

/// `task` of `WeVisOneDetect` for an alpha matte of what the query names.
const SEGMENTATION_TASK: &str = "segmentation";

/// `max_length` of `WeVisOneDetect`: the node's own default. The answer is a few tokens per
/// thing found.
const DETECT_MAX_LENGTH: u32 = 4096;

/// What Remove background asks the model to keep.
pub const SUBJECT_QUERY: &str = "the main subject";

/// Longest phrase Select by name sends, in characters: a name, not a paragraph.
pub const QUERY_MAX_CHARS: usize = 200;

/// `filename_prefix` of the graphs' `SaveImage`; a run stamps its own per-job prefix over it
/// ([`super::stamp_output_prefix`]).
const SAVE_PREFIX: &str = "segment";

/// The phrase Select by name sends: `query` trimmed.
///
/// # Errors
/// When it is empty, or longer than [`QUERY_MAX_CHARS`].
pub fn select_query(query: &str) -> Result<String, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("Type what to select, like \"the dog\".".into());
    }
    if query.chars().count() > QUERY_MAX_CHARS {
        return Err(format!(
            "Name what to select in {QUERY_MAX_CHARS} characters or fewer."
        ));
    }
    Ok(query.to_string())
}

/// TypeScript consts for the bindings: the longest phrase Select by name takes.
pub fn typescript_segment_consts() -> String {
    format!(
        "/** Longest phrase Select by name sends, in characters - generated from `recipe::segment::QUERY_MAX_CHARS`. */\n\
         export const SELECT_QUERY_MAX_CHARS = {QUERY_MAX_CHARS}\n"
    )
}

/// Nodes `"1"` to `"3"`: the model (`clip_name` in `text_encoders`), the staged picture
/// (`image`, in ComfyUI's input folder) and the detector asking for `query`'s mask.
fn detect_nodes(clip_name: &str, image: &str, query: &str) -> serde_json::Map<String, Value> {
    let mut nodes = serde_json::Map::new();
    nodes.insert(
        "1".into(),
        json!({
            "class_type": "CLIPLoader",
            "inputs": { "clip_name": clip_name, "type": "stable_diffusion", "device": "default" }
        }),
    );
    nodes.insert(
        "2".into(),
        json!({ "class_type": "LoadImage", "inputs": { "image": image } }),
    );
    nodes.insert(
        "3".into(),
        json!({
            "class_type": "WeVisOneDetect",
            "inputs": {
                "clip": ["1", 0],
                "image": ["2", 0],
                "task": SEGMENTATION_TASK,
                "query": query,
                "individual_masks": false,
                "max_length": DETECT_MAX_LENGTH
            }
        }),
    );
    nodes
}

/// Select by name: the mask of what `query` names in the staged picture `image`, saved as a
/// grey picture of the same size (white where selected, soft edges kept).
pub fn build_select_mask(clip_name: &str, image: &str, query: &str) -> Value {
    let mut nodes = detect_nodes(clip_name, image, query);
    nodes.insert(
        "4".into(),
        json!({ "class_type": "MaskToImage", "inputs": { "mask": ["3", 0] } }),
    );
    nodes.insert(
        "5".into(),
        json!({
            "class_type": "SaveImage",
            "inputs": { "filename_prefix": SAVE_PREFIX, "images": ["4", 0] }
        }),
    );
    Value::Object(nodes)
}

/// Remove background: the staged picture `image` with its main subject kept and the rest
/// made see-through, saved as an RGBA PNG of the same size.
pub fn build_remove_background(clip_name: &str, image: &str) -> Value {
    let mut nodes = detect_nodes(clip_name, image, SUBJECT_QUERY);
    // The subject's mask is what stays: its inverse is what `JoinImageWithAlpha` cuts away.
    nodes.insert(
        "4".into(),
        json!({ "class_type": "InvertMask", "inputs": { "mask": ["3", 0] } }),
    );
    nodes.insert(
        "5".into(),
        json!({
            "class_type": "JoinImageWithAlpha",
            "inputs": { "image": ["2", 0], "alpha": ["4", 0] }
        }),
    );
    nodes.insert(
        "6".into(),
        json!({
            "class_type": "SaveImage",
            "inputs": { "filename_prefix": SAVE_PREFIX, "images": ["5", 0] }
        }),
    );
    Value::Object(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::graph_check::{assert_valid_graph, link_of, nodes_of_class};

    const CLIP: &str = "wevisone_vl_4b_int8_convrot.safetensors";

    fn detector(graph: &Value) -> &Value {
        let ids = nodes_of_class(graph, "WeVisOneDetect");
        assert_eq!(ids.len(), 1);
        &graph[ids[0]]
    }

    #[test]
    fn select_by_name_saves_the_mask_of_the_phrase_as_a_grey_picture() {
        let graph = build_select_mask(CLIP, "oga_segment_1.png", "the dog");
        assert_valid_graph("select mask", &graph);

        let loader = &graph[nodes_of_class(&graph, "CLIPLoader")[0]];
        assert_eq!(loader["inputs"]["clip_name"], CLIP);
        let load = &graph[nodes_of_class(&graph, "LoadImage")[0]];
        assert_eq!(load["inputs"]["image"], "oga_segment_1.png");

        let detect = detector(&graph);
        assert_eq!(detect["inputs"]["task"], "segmentation");
        assert_eq!(detect["inputs"]["query"], "the dog");
        assert_eq!(detect["inputs"]["individual_masks"], false);
        assert_eq!(detect["inputs"]["max_length"], 4096);
        assert!(detect["inputs"].get("bboxes").is_none());

        // The saved picture is the detector's masks (slot 0), as grey.
        let save = nodes_of_class(&graph, "SaveImage");
        assert_eq!(save.len(), 1);
        let (to_image, slot) = link_of(&graph, save[0], "images").unwrap();
        assert_eq!(slot, 0);
        assert_eq!(graph[to_image]["class_type"], "MaskToImage");
        let (mask, slot) = link_of(&graph, to_image, "mask").unwrap();
        assert_eq!(
            (graph[mask]["class_type"].as_str(), slot),
            (Some("WeVisOneDetect"), 0)
        );
    }

    #[test]
    fn remove_background_keeps_the_subject_as_the_alpha_of_the_picture() {
        let graph = build_remove_background(CLIP, "oga_segment_2.jpg");
        assert_valid_graph("remove background", &graph);

        let detect = detector(&graph);
        assert_eq!(detect["inputs"]["task"], "segmentation");
        assert_eq!(detect["inputs"]["query"], SUBJECT_QUERY);

        let save = nodes_of_class(&graph, "SaveImage");
        assert_eq!(save.len(), 1);
        let (join, _) = link_of(&graph, save[0], "images").unwrap();
        assert_eq!(graph[join]["class_type"], "JoinImageWithAlpha");
        // The picture itself, not a mask of it.
        let (image, slot) = link_of(&graph, join, "image").unwrap();
        assert_eq!(
            (graph[image]["class_type"].as_str(), slot),
            (Some("LoadImage"), 0)
        );
        // JoinImageWithAlpha stores `1 - alpha`: the subject's mask is inverted first, so the
        // subject stays opaque and the background turns see-through.
        let (invert, _) = link_of(&graph, join, "alpha").unwrap();
        assert_eq!(graph[invert]["class_type"], "InvertMask");
        let (mask, slot) = link_of(&graph, invert, "mask").unwrap();
        assert_eq!(
            (graph[mask]["class_type"].as_str(), slot),
            (Some("WeVisOneDetect"), 0)
        );
    }

    #[test]
    fn a_run_stamps_its_own_save_prefix() {
        for mut graph in [
            build_select_mask(CLIP, "a.png", "the sky"),
            build_remove_background(CLIP, "a.png"),
        ] {
            crate::recipe::stamp_output_prefix(&mut graph, "segment", "job-1");
            let save = nodes_of_class(&graph, "SaveImage")[0];
            assert_eq!(graph[save]["inputs"]["filename_prefix"], "segment_job-1");
        }
    }

    #[test]
    fn the_phrase_is_trimmed_and_must_name_something_short() {
        assert_eq!(select_query("  the dog \n").unwrap(), "the dog");
        assert!(select_query("").is_err());
        assert!(select_query("   \t").is_err());
        let long = "a".repeat(QUERY_MAX_CHARS + 1);
        assert!(select_query(&long).is_err());
        let longest = "é".repeat(QUERY_MAX_CHARS);
        assert_eq!(
            select_query(&longest).unwrap(),
            longest,
            "counted in characters"
        );
    }
}
