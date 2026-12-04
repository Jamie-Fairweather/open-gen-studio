//! Labels and one-line summaries of GPU jobs for the queue and History.

use crate::blueprints;
use crate::db::{Job, JobKind};
use crate::ipc::{GenerateBatch, GenerateParams};
use std::collections::HashMap;
use tauri::AppHandle;

/// Short label for a job: the Blueprint name for generate, the tool name for Prompt Tools.
/// Blueprint names are looked up once per id in `cache`.
pub fn label_for_job_cached(
    app: &AppHandle,
    job: &Job,
    cache: &mut HashMap<String, String>,
) -> String {
    match job.kind {
        JobKind::Generate => {
            if let Ok(params) = GenerateParams::parse(&job.params_json) {
                let id = params.blueprint_id;
                if let Some(name) = cache.get(&id) {
                    return name.clone();
                }
                if let Ok(detail) = blueprints::get_detail(app, &id) {
                    if !detail.name.is_empty() {
                        cache.insert(id, detail.name.clone());
                        return detail.name;
                    }
                }
            }
            "Generate image".into()
        }
        JobKind::PromptTool => prompt_tool_label(&job.params_json).into(),
    }
}

/// "Image to Prompt" / "Prompt Enhancer" from a Prompt Tools job's params.
pub(super) fn prompt_tool_label(params_json: &str) -> &'static str {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(params_json) {
        if v.get("imagePath").is_some() {
            return "Image to Prompt";
        }
        if v.get("prompt").is_some() || v.get("mode").is_some() {
            return "Prompt Enhancer";
        }
    }
    "Prompt Tools"
}

fn truncate_prompt(s: &str, max: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn json_num(v: &serde_json::Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_u64().map(|n| n as i64))
        .or_else(|| v.as_f64().map(|n| n as i64))
        .or_else(|| v.as_str()?.parse().ok())
}

/// Prompt and settings lines for a queue chip, from a job's stored params.
pub(super) fn summarize_params(
    kind: JobKind,
    params_json: &str,
) -> (Option<String>, Option<String>) {
    if kind == JobKind::Generate {
        let Ok(GenerateParams { values, batch, .. }) = GenerateParams::parse(params_json) else {
            return (None, None);
        };
        let values = values.0;
        let prompt = values
            .get("prompt")
            .and_then(|p| p.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| truncate_prompt(s, 160));
        let w = values.get("width").and_then(json_num);
        let h = values.get("height").and_then(json_num);
        let seed = values.get("seed").and_then(json_num);
        let mut parts = Vec::new();
        if let (Some(w), Some(h)) = (w, h) {
            parts.push(format!("{w}×{h}"));
        }
        if let Some(seed) = seed {
            parts.push(format!("seed {seed}"));
        }
        if let Some(batch) = batch {
            parts.push(format!("{} of {}", batch.index + 1, batch.count));
        }
        let meta = if parts.is_empty() {
            None
        } else {
            Some(parts.join(" · "))
        };
        return (prompt, meta);
    }

    // Prompt tools
    let Ok(v) = serde_json::from_str::<serde_json::Value>(params_json) else {
        return (None, None);
    };
    let prompt = v
        .get("prompt")
        .and_then(|p| p.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| truncate_prompt(s, 160));
    let format = v.get("format").and_then(|x| x.as_str());
    let mode = v.get("mode").and_then(|x| x.as_str());
    let image = v.get("imagePath").and_then(|x| x.as_str()).map(|p| {
        std::path::Path::new(p)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(p)
            .to_string()
    });
    let mut parts = Vec::new();
    if let Some(f) = format {
        parts.push(f.to_string());
    }
    if let Some(m) = mode {
        parts.push(m.to_string());
    }
    if let Some(img) = image {
        parts.push(img);
    }
    let meta = if parts.is_empty() {
        None
    } else {
        Some(parts.join(" · "))
    };
    (prompt, meta)
}

/// The batch a generate job belongs to, read from its stored params.
pub(super) fn generate_batch(kind: JobKind, params_json: &str) -> Option<GenerateBatch> {
    if kind != JobKind::Generate {
        return None;
    }
    GenerateParams::parse(params_json).ok()?.batch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_summary_shows_prompt_size_and_seed() {
        let params = r#"{"blueprintId":"b","values":{"prompt":" a cat ","width":1024,"height":"768","seed":7}}"#;
        let (prompt, meta) = summarize_params(JobKind::Generate, params);
        assert_eq!(prompt.as_deref(), Some("a cat"));
        assert_eq!(meta.as_deref(), Some("1024×768 · seed 7"));
        assert_eq!(generate_batch(JobKind::Generate, params), None);
    }

    #[test]
    fn a_batch_job_says_where_it_sits_in_its_batch() {
        let params =
            r#"{"blueprintId":"b","values":{"seed":8},"batch":{"id":"x","index":1,"count":4}}"#;
        let (_, meta) = summarize_params(JobKind::Generate, params);
        assert_eq!(meta.as_deref(), Some("seed 8 · 2 of 4"));
        assert_eq!(
            generate_batch(JobKind::Generate, params),
            Some(GenerateBatch {
                id: "x".into(),
                index: 1,
                count: 4
            })
        );
        assert_eq!(generate_batch(JobKind::PromptTool, params), None);
    }

    #[test]
    fn prompt_tool_labels_and_summary() {
        let image = r#"{"imagePath":"C:/tmp/photo.png","format":"flux"}"#;
        assert_eq!(prompt_tool_label(image), "Image to Prompt");
        assert_eq!(
            summarize_params(JobKind::PromptTool, image).1.as_deref(),
            Some("flux · photo.png")
        );
        assert_eq!(
            prompt_tool_label(r#"{"prompt":"x","mode":"expand"}"#),
            "Prompt Enhancer"
        );
        assert_eq!(prompt_tool_label("not json"), "Prompt Tools");
    }
}
