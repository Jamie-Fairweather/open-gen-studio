use crate::blueprints::{ManifestFile, ModelEntry};
use crate::recipe::defaults::manifest_arch_defaults;
use serde_json::{json, Value};
use std::collections::HashMap;

/// The negative conditioning for a recipe that can take a text negative: the encoded
/// negative (an empty one is fine) when the Blueprint allows one and CFG > 1, else the
/// positive zeroed out, which CFG 1 never samples. Returns the node and whether it reads
/// CLIP (so a LoRA stack must rewire it).
pub(crate) fn negative_conditioning(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
    cfg: f64,
    clip: (&str, u64),
    positive_id: &str,
) -> (Value, bool) {
    if manifest.capabilities.negative && cfg > 1.0 {
        let node = json!({
            "class_type": "CLIPTextEncode",
            "inputs": {
                "text": str_val(values, "negative", ""),
                "clip": [clip.0, clip.1]
            }
        });
        (node, true)
    } else {
        let node = json!({
            "class_type": "ConditioningZeroOut",
            "inputs": { "conditioning": [positive_id, 0] }
        });
        (node, false)
    }
}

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
    values.get(key).and_then(value_i64).unwrap_or(fallback)
}

/// A whole number from a JSON number or numeric string (floats truncate). A `u64` too
/// big for `i64` is `None`, never wrapped negative.
pub(crate) fn value_i64(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_u64() {
        return i64::try_from(n).ok();
    }
    v.as_i64()
        .or_else(|| v.as_f64().map(|n| n as i64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// A float from a JSON number or numeric string.
pub(crate) fn value_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_i64().map(|n| n as f64))
        .or_else(|| v.as_u64().map(|n| n as f64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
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

/// The SHA-256 the Blueprint pins for its main model: the checkpoint, else the diffusion
/// model (`unet`). That is the file Civitai lists as "the model" (A1111's `Model hash`).
/// `None` when it has neither or pins no valid hash for it.
pub(crate) fn main_model_sha256(models: &[ModelEntry]) -> Option<String> {
    let model = model_by_roles(models, &["checkpoint", "unet"]).ok()?;
    crate::download::pinned_sha256(model.sha256.as_deref())
}

/// The Blueprint's own sampler, else its arch's stock sampler: the Studio's default.
pub(crate) fn default_sampler_name(manifest: &ManifestFile) -> &str {
    if manifest.sampler.is_empty() {
        manifest_arch_defaults(manifest).sampler
    } else {
        manifest.sampler.as_str()
    }
}

/// The Blueprint's own scheduler, else its arch's stock scheduler: the Studio's default.
pub(crate) fn default_scheduler_name(manifest: &ManifestFile) -> &str {
    if manifest.scheduler.is_empty() {
        manifest_arch_defaults(manifest).scheduler
    } else {
        manifest.scheduler.as_str()
    }
}

/// A non-empty text setting, or `None` when it is missing, `null`, empty or not text.
fn text_setting<'a>(values: &'a HashMap<String, Value>, key: &str) -> Option<&'a str> {
    values
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// The sampler the Studio picked (`values.sampler`), else the Blueprint's default.
pub(crate) fn sampler_name<'a>(
    manifest: &'a ManifestFile,
    values: &'a HashMap<String, Value>,
) -> &'a str {
    text_setting(values, "sampler").unwrap_or_else(|| default_sampler_name(manifest))
}

/// The scheduler the Studio picked (`values.scheduler`), else the Blueprint's default.
pub(crate) fn scheduler_name<'a>(
    manifest: &'a ManifestFile,
    values: &'a HashMap<String, Value>,
) -> &'a str {
    text_setting(values, "scheduler").unwrap_or_else(|| default_scheduler_name(manifest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(role: &str, sha256: Option<&str>) -> ModelEntry {
        ModelEntry {
            filename: format!("{role}.safetensors"),
            path: "models".into(),
            url: String::new(),
            sha256: sha256.map(str::to_string),
            gated: false,
            role: role.into(),
            acceptance: None,
            alternatives: Vec::new(),
        }
    }

    #[test]
    fn the_main_model_is_the_checkpoint_else_the_diffusion_model() {
        let (a, b) = ("A".repeat(64), "b".repeat(64));
        let split = [
            model("vae", Some(&b)),
            model("unet", Some(&a)),
            model("t5", Some(&b)),
        ];
        assert_eq!(main_model_sha256(&split), Some("a".repeat(64)));
        let checkpoint = [model("unet", Some(&b)), model("checkpoint", Some(&a))];
        assert_eq!(main_model_sha256(&checkpoint), Some("a".repeat(64)));
        // Nothing pinned, a bad pin, or no main model: no hash.
        assert_eq!(main_model_sha256(&[model("unet", None)]), None);
        assert_eq!(main_model_sha256(&[model("unet", Some("abc"))]), None);
        assert_eq!(main_model_sha256(&[model("vae", Some(&a))]), None);
    }
}
