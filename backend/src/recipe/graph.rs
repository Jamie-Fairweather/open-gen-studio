use serde_json::{Map, Value};
use std::collections::HashSet;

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
