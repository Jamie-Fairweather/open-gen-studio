//! Turn ComfyUI's error payloads into one short line. ComfyUI answers a failed job with
//! JSON: a socket `execution_error` (exception, Python traceback, node inputs), the same
//! event inside `/history` status messages, or a `/prompt` 400 with `node_errors`. Shown as
//! is, users saw escaped JSON and tracebacks. These helpers keep the part that says what
//! went wrong (exception type and message, the missing node, the model name that was not
//! found), and the callers write the full payload to the app log only.
//!
//! The frontend sorts the short line into a kind (out of memory, missing node, ...) and
//! shows plain words for it, so these lines keep ComfyUI's own wording (`OutOfMemoryError`,
//! `missing_node_type`, `value_not_in_list`) instead of rewording it.

use serde_json::Value;

/// Longest exception message or detail we keep; ComfyUI's can run to many lines.
const MAX_PART: usize = 300;
/// At most this many node errors are listed from a rejected `/prompt`.
const MAX_NODE_ERRORS: usize = 3;

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// First non-empty line of `s`, cut to [`MAX_PART`] characters.
fn first_line(s: &str) -> String {
    let line = s
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if line.chars().count() <= MAX_PART {
        return line.to_string();
    }
    let cut: String = line.chars().take(MAX_PART).collect();
    format!("{}…", cut.trim_end())
}

/// One line for a socket / history `execution_error`, e.g.
/// `ComfyUI failed in KSampler: torch.OutOfMemoryError: Allocation on device`.
pub(crate) fn execution_error_summary(data: &Value) -> String {
    let exception = text(data, "exception_type");
    let message = text(data, "exception_message").map(first_line);
    let what = match (exception, message) {
        (Some(t), Some(m)) => format!("{t}: {m}"),
        (None, Some(m)) => m,
        (Some(t), None) => t.to_string(),
        (None, None) => "no details given".to_string(),
    };
    match text(data, "node_type") {
        Some(node) => format!("ComfyUI failed in {node}: {what}"),
        None => format!("ComfyUI failed: {what}"),
    }
}

/// Every detail of an `execution_error` for the log: the summary, node id, and the Python
/// traceback joined into readable lines (it arrives as a list of strings).
pub(crate) fn execution_error_log(data: &Value) -> String {
    let mut out = execution_error_summary(data);
    if let Some(node_id) = data.get("node_id").filter(|v| !v.is_null()) {
        out.push_str(&format!(" (node {node_id})"));
    }
    if let Some(message) = text(data, "exception_message") {
        out.push_str("\nException message: ");
        out.push_str(message);
    }
    if let Some(lines) = data.get("traceback").and_then(Value::as_array) {
        out.push_str("\nTraceback:\n");
        for line in lines.iter().filter_map(Value::as_str) {
            out.push_str(line.trim_end_matches('\n'));
            out.push('\n');
        }
    }
    out
}

/// One line for a finished `/history` entry whose status says error. Its `messages` are
/// `[event, data]` pairs; the `execution_error` one carries the real reason.
pub(crate) fn history_error_summary(status: &Value) -> String {
    let messages = status.get("messages").and_then(Value::as_array);
    let event = |name: &str| {
        messages?
            .iter()
            .filter_map(Value::as_array)
            .find(|pair| pair.first().and_then(Value::as_str) == Some(name))
            .and_then(|pair| pair.get(1))
    };
    if let Some(data) = event("execution_error") {
        return execution_error_summary(data);
    }
    if event("execution_interrupted").is_some() {
        return "ComfyUI stopped this job before it finished".into();
    }
    "ComfyUI reported an error but gave no details".into()
}

/// The `execution_error` data inside a history status, for the log.
pub(crate) fn history_error_log(status: &Value) -> String {
    let error = status
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .find(|pair| pair.first().and_then(Value::as_str) == Some("execution_error"))
        .and_then(|pair| pair.get(1));
    match error {
        Some(data) => execution_error_log(data),
        None => status.to_string(),
    }
}

/// True when a node input holds a model file name (`ckpt_name`, `unet_name`, `lora_name`,
/// `clip_name1`, ...): a "not in list" error on one means ComfyUI cannot find that model.
fn is_model_input(input: &str) -> bool {
    let input = input.trim_end_matches(|c: char| c.is_ascii_digit());
    input.ends_with("_name") && input != "sampler_name" && input != "scheduler_name"
}

fn node_error_summary(class_type: Option<&str>, error: &Value) -> String {
    let kind = text(error, "type").unwrap_or("error");
    let extra = error.get("extra_info");
    let input = extra.and_then(|e| text(e, "input_name"));
    let received = extra.and_then(|e| e.get("received_value")).map(|v| {
        v.as_str()
            .map(str::to_string)
            .unwrap_or_else(|| v.to_string())
    });
    let node = class_type.unwrap_or("a node");
    if kind == "value_not_in_list" {
        if let (Some(input), Some(received)) = (input, received.as_deref()) {
            let what = if is_model_input(input) {
                "model file not found"
            } else {
                "value not allowed"
            };
            return format!("{node} {input} '{received}': {what} (value_not_in_list)");
        }
    }
    let message = text(error, "message").map(first_line);
    let details = text(error, "details").map(first_line);
    match (message, details) {
        (Some(m), Some(d)) => format!("{node}: {m} - {d} ({kind})"),
        (Some(m), None) | (None, Some(m)) => format!("{node}: {m} ({kind})"),
        (None, None) => format!("{node}: {kind}"),
    }
}

fn top_error_summary(error: &Value) -> Option<String> {
    if let Some(s) = error.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(first_line(s));
    }
    let kind = text(error, "type");
    let message = text(error, "message").map(first_line)?;
    if kind == Some("missing_node_type") {
        let class_type = error
            .get("extra_info")
            .and_then(|e| text(e, "class_type"))
            .map(|c| format!(" ({c})"))
            .unwrap_or_default();
        return Some(format!("{message}{class_type} (missing_node_type)"));
    }
    Some(match kind {
        Some(kind) => format!("{message} ({kind})"),
        None => message,
    })
}

/// One line for a `/prompt` reply ComfyUI refused (HTTP `status`, raw `body`): the
/// missing node, the model ComfyUI could not find, or its own message, instead of the JSON.
pub(crate) fn prompt_rejection_summary(status: u16, body: &str) -> String {
    let Ok(parsed) = serde_json::from_str::<Value>(body) else {
        let line = first_line(body);
        return if line.is_empty() {
            format!("ComfyUI rejected the job (HTTP {status})")
        } else {
            format!("ComfyUI rejected the job (HTTP {status}): {line}")
        };
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some(nodes) = parsed.get("node_errors").and_then(Value::as_object) {
        for node in nodes.values() {
            let class_type = text(node, "class_type");
            for error in node
                .get("errors")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                parts.push(node_error_summary(class_type, error));
            }
        }
    }
    let total = parts.len();
    parts.truncate(MAX_NODE_ERRORS);
    if total > MAX_NODE_ERRORS {
        parts.push(format!("and {} more", total - MAX_NODE_ERRORS));
    }
    if parts.is_empty() {
        if let Some(top) = parsed.get("error").and_then(top_error_summary) {
            parts.push(top);
        }
    }
    if parts.is_empty() {
        return format!("ComfyUI rejected the job (HTTP {status})");
    }
    format!("ComfyUI rejected the job: {}", parts.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A real `execution_error` from a 1024px Flux job on an 8 GB card (traceback shortened).
    fn oom_event() -> Value {
        json!({
            "prompt_id": "6f1c",
            "node_id": "13",
            "node_type": "KSampler",
            "executed": ["4", "6"],
            "exception_message": "Allocation on device \nThis error means you ran out of memory on your GPU.\n\nTIPS: If the workflow worked before you might have accidentally set the batch_size to a large number.",
            "exception_type": "torch.OutOfMemoryError",
            "traceback": [
                "  File \"C:\\ComfyUI\\execution.py\", line 327, in execute\n    output_data, output_ui, has_subgraph = get_output_data(obj, input_data_all)\n",
                "  File \"C:\\ComfyUI\\comfy\\ldm\\modules\\attention.py\", line 459, in attention_pytorch\n    out = torch.nn.functional.scaled_dot_product_attention(q, k, v)\n"
            ],
            "current_inputs": {"seed": [42]},
            "current_outputs": []
        })
    }

    #[test]
    fn an_execution_error_keeps_the_exception_not_the_traceback() {
        let summary = execution_error_summary(&oom_event());
        assert_eq!(
            summary,
            "ComfyUI failed in KSampler: torch.OutOfMemoryError: Allocation on device"
        );
        assert!(!summary.contains("Traceback"));
        assert!(!summary.contains('{'));
    }

    #[test]
    fn the_log_line_keeps_the_traceback() {
        let log = execution_error_log(&oom_event());
        assert!(log.contains("(node \"13\")"));
        assert!(log.contains("scaled_dot_product_attention"));
        assert!(log.contains("ran out of memory on your GPU"));
    }

    #[test]
    fn a_classic_cuda_oom_message_is_cut_to_its_first_line() {
        let data = json!({
            "node_type": "VAEDecode",
            "exception_type": "torch.cuda.OutOfMemoryError",
            "exception_message": format!("CUDA out of memory. Tried to allocate 2.00 GiB. {}", "x".repeat(600)),
        });
        let summary = execution_error_summary(&data);
        assert!(summary.starts_with(
            "ComfyUI failed in VAEDecode: torch.cuda.OutOfMemoryError: CUDA out of memory."
        ));
        assert!(summary.chars().count() < 400, "{summary}");
        assert!(summary.ends_with('…'));
    }

    #[test]
    fn a_history_error_uses_the_execution_error_message() {
        let status = json!({
            "status_str": "error",
            "completed": false,
            "messages": [
                ["execution_start", {"prompt_id": "6f1c", "timestamp": 1}],
                ["execution_cached", {"nodes": [], "prompt_id": "6f1c"}],
                ["execution_error", oom_event()]
            ]
        });
        assert_eq!(
            history_error_summary(&status),
            "ComfyUI failed in KSampler: torch.OutOfMemoryError: Allocation on device"
        );
        assert!(history_error_log(&status).contains("attention_pytorch"));

        let interrupted = json!({
            "status_str": "error",
            "messages": [["execution_interrupted", {"prompt_id": "6f1c"}]]
        });
        assert_eq!(
            history_error_summary(&interrupted),
            "ComfyUI stopped this job before it finished"
        );
        assert_eq!(
            history_error_summary(&json!({"status_str": "error"})),
            "ComfyUI reported an error but gave no details"
        );
    }

    #[test]
    fn a_missing_node_names_the_node_type() {
        // ComfyUI's /prompt reply when a custom node is not installed.
        let body = json!({
            "error": {
                "type": "missing_node_type",
                "message": "Node 'Ultimate SD Upscale' not found. The custom node may not be installed.",
                "details": "Node ID '#21'",
                "extra_info": {"node_id": "21", "class_type": "UltimateSDUpscale", "node_title": "Ultimate SD Upscale"}
            },
            "node_errors": {}
        })
        .to_string();
        assert_eq!(
            prompt_rejection_summary(400, &body),
            "ComfyUI rejected the job: Node 'Ultimate SD Upscale' not found. The custom node may not be installed. (UltimateSDUpscale) (missing_node_type)"
        );
    }

    #[test]
    fn a_model_not_in_list_says_the_model_file_was_not_found() {
        let body = json!({
            "error": {
                "type": "prompt_outputs_failed_validation",
                "message": "Prompt outputs failed validation",
                "details": "",
                "extra_info": {}
            },
            "node_errors": {
                "4": {
                    "errors": [{
                        "type": "value_not_in_list",
                        "message": "Value not in list",
                        "details": "unet_name: 'flux1-dev.safetensors' not in ['krea2.safetensors', 'sdxl.safetensors']",
                        "extra_info": {
                            "input_name": "unet_name",
                            "input_config": [["krea2.safetensors", "sdxl.safetensors"], {}],
                            "received_value": "flux1-dev.safetensors"
                        }
                    }],
                    "dependent_outputs": ["9"],
                    "class_type": "UNETLoader"
                }
            }
        })
        .to_string();
        let summary = prompt_rejection_summary(400, &body);
        assert_eq!(
            summary,
            "ComfyUI rejected the job: UNETLoader unet_name 'flux1-dev.safetensors': model file not found (value_not_in_list)"
        );
        // The list of every installed model is not repeated to the user.
        assert!(!summary.contains("krea2"));
    }

    #[test]
    fn other_validation_errors_keep_their_message() {
        let body = json!({
            "error": {"type": "prompt_outputs_failed_validation", "message": "Prompt outputs failed validation"},
            "node_errors": {
                "3": {
                    "errors": [
                        {"type": "value_not_in_list", "message": "Value not in list", "details": "sampler_name: 'foo' not in [...]",
                         "extra_info": {"input_name": "sampler_name", "received_value": "foo"}},
                        {"type": "value_bigger_than_max", "message": "Value 200 bigger than max of 150", "details": "steps",
                         "extra_info": {"input_name": "steps", "received_value": 200}}
                    ],
                    "class_type": "KSampler"
                }
            }
        })
        .to_string();
        assert_eq!(
            prompt_rejection_summary(400, &body),
            "ComfyUI rejected the job: KSampler sampler_name 'foo': value not allowed (value_not_in_list); KSampler: Value 200 bigger than max of 150 - steps (value_bigger_than_max)"
        );
    }

    #[test]
    fn a_non_json_reply_keeps_its_first_line() {
        assert_eq!(
            prompt_rejection_summary(500, "<html>\n<body>Internal Server Error</body>"),
            "ComfyUI rejected the job (HTTP 500): <html>"
        );
        assert_eq!(
            prompt_rejection_summary(502, ""),
            "ComfyUI rejected the job (HTTP 502)"
        );
        assert_eq!(
            prompt_rejection_summary(400, r#"{"error": "no prompt"}"#),
            "ComfyUI rejected the job: no prompt"
        );
    }

    #[test]
    fn model_inputs_are_told_apart_from_other_lists() {
        for input in [
            "ckpt_name",
            "unet_name",
            "vae_name",
            "lora_name",
            "clip_name1",
            "model_name",
        ] {
            assert!(is_model_input(input), "{input}");
        }
        for input in [
            "sampler_name",
            "scheduler_name",
            "scheduler",
            "weight_dtype",
        ] {
            assert!(!is_model_input(input), "{input}");
        }
    }
}
