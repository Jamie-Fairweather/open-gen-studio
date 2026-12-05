use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// How many nodes [`upstream_of_class`] walks back through at most: a sampler input passes
/// through an inpaint or a ControlNet at most, never anything like this many.
const UPSTREAM_WALK_MAX: usize = 16;

pub(crate) fn next_node_id(graph: &Map<String, Value>, start: u64) -> u64 {
    let mut next_id = start;
    while graph.contains_key(&next_id.to_string()) {
        next_id += 1;
    }
    next_id
}

pub(crate) fn link_from_input(
    graph: &Map<String, Value>,
    node_id: &str,
    input: &str,
) -> Result<(String, u64), String> {
    let node = graph
        .get(node_id)
        .ok_or_else(|| format!("missing node {node_id} for upscale wiring"))?;
    let arr = node
        .get("inputs")
        .and_then(|i| i.get(input))
        .and_then(|v| v.as_array())
        .ok_or_else(|| format!("node {node_id} missing link input '{input}'"))?;
    let id = arr
        .first()
        .and_then(|v| {
            v.as_str()
                .map(|s| s.to_string())
                .or_else(|| v.as_i64().map(|n| n.to_string()))
                .or_else(|| v.as_u64().map(|n| n.to_string()))
        })
        .ok_or_else(|| format!("node {node_id}.{input} is not a node link"))?;
    let slot = arr
        .get(1)
        .and_then(|v| v.as_u64().or_else(|| v.as_i64().map(|n| n as u64)))
        .unwrap_or(0);
    Ok((id, slot))
}

/// Whether any node in `graph` links to node `id`.
pub(crate) fn is_linked(graph: &Map<String, Value>, id: &str) -> bool {
    graph
        .values()
        .filter_map(|node| node.get("inputs").and_then(Value::as_object))
        .flat_map(|inputs| inputs.values())
        .any(|v| v.as_array().and_then(|a| a.first()?.as_str()) == Some(id))
}

/// Drop every node that does not feed a `SaveImage`, directly or through other nodes.
/// ComfyUI would skip them anyway; dropping them keeps an Upscale job's graph to what it
/// runs, so no loader or sampler is left looking like work.
pub(crate) fn retain_save_inputs(graph: &mut Map<String, Value>) {
    let mut keep: HashSet<String> = HashSet::new();
    let mut todo: Vec<String> = graph
        .iter()
        .filter(|(_, node)| node.get("class_type").and_then(Value::as_str) == Some("SaveImage"))
        .map(|(id, _)| id.clone())
        .collect();
    while let Some(id) = todo.pop() {
        if !keep.insert(id.clone()) {
            continue;
        }
        let Some(inputs) = graph
            .get(&id)
            .and_then(|node| node.get("inputs"))
            .and_then(Value::as_object)
        else {
            continue;
        };
        // A link is `[node_id, output_slot]`.
        let sources = inputs
            .values()
            .filter_map(|v| v.as_array()?.first()?.as_str())
            .filter(|from| !keep.contains(*from))
            .map(str::to_string);
        todo.extend(sources);
    }
    graph.retain(|id, _| keep.contains(id));
}

/// Walk back from `node`'s link input `input` to the first node of `class`: through nodes
/// that hand a conditioning on (an inpaint's `InpaintModelConditioning`, a ControlNet's
/// apply), by their input of the same name, else their `conditioning`. Returns the node that
/// reads it and through which input, and its id; `None` when the walk ends elsewhere.
pub(crate) fn upstream_of_class(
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
pub(crate) fn set_link(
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

/// The plain prompt encode a sampler reads, as [`replace_prompt_encode`] hands it to its
/// builder: the encode's `text` and `clip` inputs as they are (a string or a link).
pub(crate) struct PromptEncode {
    pub(crate) text: Value,
    pub(crate) clip: Value,
}

/// Read the sampler's positive prompt from what `build` makes of its plain `CLIPTextEncode`:
/// `build` adds its nodes and returns the key whose output 0 takes the encode's place, and
/// that key is returned. A `ConditioningZeroOut` of the encode on the negative path zeroes
/// the new conditioning instead, as the templates zero the one they sample with. Whatever
/// reads the plain encode elsewhere (Ultimate SD Upscale) keeps it; nodes nothing reads any
/// more are dropped. New nodes take the free ids from `first_node`.
///
/// # Errors
/// When the sampler's positive comes from no `CLIPTextEncode`, the encode has no `clip`, or
/// `build` fails.
pub(crate) fn replace_prompt_encode(
    obj: &mut Map<String, Value>,
    sampler_id: &str,
    first_node: u64,
    build: impl FnOnce(&mut Map<String, Value>, PromptEncode) -> Result<String, String>,
) -> Result<String, String> {
    let (consumer, input, encode) =
        upstream_of_class(obj, sampler_id, "positive", "CLIPTextEncode")?
            .ok_or_else(|| "the sampler's positive comes from no CLIPTextEncode".to_string())?;
    let encode_inputs = obj
        .get(&encode)
        .and_then(|n| n.get("inputs"))
        .ok_or_else(|| format!("text encode {encode} has no inputs"))?;
    let text = encode_inputs.get("text").cloned().unwrap_or(json!(""));
    let clip = encode_inputs
        .get("clip")
        .cloned()
        .ok_or_else(|| format!("text encode {encode} has no clip"))?;
    let replacement = build(obj, PromptEncode { text, clip })?;
    set_link(obj, &consumer, &input, &replacement)?;

    let mut dropped = vec![encode.clone()];
    if let Some((consumer, input, zero)) =
        upstream_of_class(obj, sampler_id, "negative", "ConditioningZeroOut")?
    {
        if link_from_input(obj, &zero, "conditioning").ok() == Some((encode.clone(), 0)) {
            let zero_key = next_node_id(obj, first_node).to_string();
            obj.insert(
                zero_key.clone(),
                json!({
                    "class_type": "ConditioningZeroOut",
                    "inputs": { "conditioning": [replacement, 0] }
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
    Ok(replacement)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
