use crate::blueprints::{ManifestFile, ModelEntry};
use serde_json::Value;
use std::collections::HashMap;

pub(crate) fn str_val(values: &HashMap<String, Value>, key: &str, fallback: &str) -> String {
    values
        .get(key)
        .and_then(|v| {
            if let Some(s) = v.as_str() {
                Some(s.to_string())
            } else if v.is_null() {
                None
            } else {
                Some(v.to_string().trim_matches('"').to_string())
            }
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

pub(crate) fn i64_val(values: &HashMap<String, Value>, key: &str, fallback: i64) -> i64 {
    values
        .get(key)
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_u64().map(|n| n as i64))
                .or_else(|| v.as_f64().map(|n| n as i64))
                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        })
        .unwrap_or(fallback)
}

pub(crate) fn f64_val(values: &HashMap<String, Value>, key: &str, fallback: f64) -> f64 {
    values
        .get(key)
        .and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_i64().map(|n| n as f64))
                .or_else(|| v.as_u64().map(|n| n as f64))
                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        })
        .unwrap_or(fallback)
}

/// The Blueprint model whose `role` is exactly `role`.
///
/// There is no guessing by folder: a manifest without the role is an error, never
/// "the first file in `text_encoders`", which would wire one encoder into every slot.
pub(crate) fn model_by_role<'a>(
    models: &'a [ModelEntry],
    role: &str,
) -> Result<&'a ModelEntry, String> {
    model_by_roles(models, &[role])
}

/// The first Blueprint model whose `role` is one of `roles`, tried in order
/// (for slots with an older alias, e.g. `text_encoder` or `clip`).
pub(crate) fn model_by_roles<'a>(
    models: &'a [ModelEntry],
    roles: &[&str],
) -> Result<&'a ModelEntry, String> {
    roles
        .iter()
        .find_map(|role| models.iter().find(|m| m.role == *role))
        .ok_or_else(|| {
            let names = roles
                .iter()
                .map(|r| format!("'{r}'"))
                .collect::<Vec<_>>()
                .join(" or ");
            format!("recipe missing model with role {names}")
        })
}

pub(crate) fn sampler_name(manifest: &ManifestFile) -> &str {
    if manifest.sampler.is_empty() {
        match manifest.arch.as_str() {
            "z-image" => "res_multistep",
            "pony" => "euler_ancestral",
            "krea2" | "flux" | "flux2" | "ideogram4" | "qwen-image" | "sd3.5" | "chroma"
            | "illustrious" => "euler",
            _ => "euler",
        }
    } else {
        manifest.sampler.as_str()
    }
}

pub(crate) fn scheduler_name(manifest: &ManifestFile) -> &str {
    if manifest.scheduler.is_empty() {
        match manifest.arch.as_str() {
            "pony" => "karras",
            _ => "simple",
        }
    } else {
        manifest.scheduler.as_str()
    }
}
