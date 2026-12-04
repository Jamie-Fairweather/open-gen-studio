//! A1111-style `parameters` text for a gallery image: the prompt, negative prompt and one
//! line of settings, the way Stable Diffusion web UI writes them. Civitai and most image
//! sites read an image's prompt and settings from this text.

use crate::recipe::{value_f64, value_i64};
use serde_json::{Map, Value};

/// The `parameters` text for a gallery row's `metadata_json`, or `None` when the row has
/// nothing to say (no prompt and no settings, or metadata that is not JSON).
///
/// ```text
/// a red fox <lora:fur:0.8>
/// Negative prompt: blurry
/// Steps: 28, Sampler: Euler a, Schedule type: Karras, CFG scale: 5, Seed: 42, Size: 1024x1024, Model hash: 31e35c80fc, Model: SDXL, Lora hashes: "fur: 7c6bad76eb"
/// ```
///
/// `Model hash` and `Lora hashes` give the first ten hex digits of each file's SHA-256 (what
/// Civitai calls its AutoV2 hash), from the hashes the Blueprint and LoRA manifests pin.
/// Civitai finds the models by them. A file with no pinned hash is left out.
pub(crate) fn a1111_parameters(metadata_json: &str) -> Option<String> {
    let meta: Value = serde_json::from_str(metadata_json).ok()?;
    let no_values = Map::new();
    let values = meta
        .get("values")
        .and_then(Value::as_object)
        .unwrap_or(&no_values);

    let mut prompt = text(meta.get("prompt"))
        .or_else(|| text(values.get("prompt")))
        .unwrap_or("")
        .to_string();
    let loras = loras(values);
    for lora in &loras {
        if !prompt.is_empty() {
            prompt.push(' ');
        }
        prompt.push_str(&format!("<lora:{}:{}>", lora.name, lora.strength));
    }

    let mut settings: Vec<(&str, String)> = Vec::new();
    let mut add = |key: &'static str, value: Option<String>| {
        if let Some(value) = value {
            settings.push((key, value));
        }
    };
    add(
        "Steps",
        values
            .get("steps")
            .and_then(value_i64)
            .map(|n| n.to_string()),
    );
    add(
        "Sampler",
        text(values.get("sampler")).map(|s| sampler_name(s).to_string()),
    );
    add(
        "Schedule type",
        text(values.get("scheduler")).map(|s| scheduler_name(s).to_string()),
    );
    add("CFG scale", number(values.get("cfg")));
    // Flux-style guidance, under the name Forge gives it.
    add("Distilled CFG Scale", number(values.get("guidance")));
    add(
        "Seed",
        values
            .get("seed")
            .and_then(value_i64)
            .map(|n| n.to_string()),
    );
    let width = values.get("width").and_then(value_i64);
    let height = values.get("height").and_then(value_i64);
    add("Size", width.zip(height).map(|(w, h)| format!("{w}x{h}")));
    add("Model hash", short_hash(meta.get("modelSha256")));
    add("Model", text(meta.get("blueprintName")).map(str::to_string));
    // A1111 drops `:` and `,` from each name here, as they separate the pairs.
    let lora_hashes: Vec<String> = loras
        .iter()
        .filter_map(|lora| {
            let name = lora.name.replace([':', ','], "");
            Some(format!("{name}: {}", lora.hash.as_ref()?))
        })
        .collect();
    add(
        "Lora hashes",
        (!lora_hashes.is_empty()).then(|| lora_hashes.join(", ")),
    );

    if prompt.is_empty() && settings.is_empty() {
        return None;
    }
    let mut out = prompt;
    if let Some(negative) = text(values.get("negative")) {
        out.push_str("\nNegative prompt: ");
        out.push_str(negative);
    }
    if !settings.is_empty() {
        let line = settings
            .iter()
            .map(|(key, value)| format!("{key}: {}", quote(value)))
            .collect::<Vec<_>>()
            .join(", ");
        out.push('\n');
        out.push_str(&line);
    }
    Some(out)
}

/// A string value with its ends trimmed, unless it is missing or blank.
fn text(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// One LoRA of the stack, as A1111 names it.
struct Lora {
    /// The file name without its folder or extension, as `<lora:name:…>` and
    /// `Lora hashes` give it.
    name: String,
    strength: f64,
    /// The file's short hash ([`short_hash`]), when its pack pins one.
    hash: Option<String>,
}

/// Each LoRA in the stack that names its file.
fn loras(values: &Map<String, Value>) -> Vec<Lora> {
    let Some(stack) = values.get("loras").and_then(Value::as_array) else {
        return Vec::new();
    };
    stack
        .iter()
        .filter_map(|lora| {
            let file = lora.get("filename")?.as_str()?.trim();
            let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
            let name = file.rsplit_once('.').map_or(file, |(stem, _)| stem).trim();
            if name.is_empty() {
                return None;
            }
            Some(Lora {
                name: name.to_string(),
                strength: lora.get("strength").and_then(value_f64).unwrap_or(1.0),
                hash: short_hash(lora.get("sha256")),
            })
        })
        .collect()
}

/// The first ten hex digits of a stored SHA-256, lowercase: the short hash A1111 writes for
/// a model and Civitai looks up (its AutoV2). `None` unless the value is a whole SHA-256.
fn short_hash(v: Option<&Value>) -> Option<String> {
    crate::download::pinned_sha256(v.and_then(Value::as_str)).map(|mut hash| {
        hash.truncate(10);
        hash
    })
}

/// A number as A1111 prints it: `7`, `3.5`.
fn number(v: Option<&Value>) -> Option<String> {
    v.and_then(value_f64)
        .filter(|n| n.is_finite())
        .map(|n| n.to_string())
}

/// A value that holds `,`, `:` or a line break is quoted (as JSON), as A1111 does, so the
/// settings line still splits into its `key: value` pairs.
fn quote(value: &str) -> String {
    if value.contains([',', ':', '\n']) {
        serde_json::to_string(value).unwrap_or_else(|_| value.to_string())
    } else {
        value.to_string()
    }
}

/// A1111's name for a ComfyUI sampler, so sites that know A1111's list recognise it.
/// Samplers A1111 has no name for keep ComfyUI's.
fn sampler_name(comfy: &str) -> &str {
    match comfy {
        "euler" => "Euler",
        "euler_ancestral" => "Euler a",
        "heun" => "Heun",
        "dpm_2" => "DPM2",
        "dpm_2_ancestral" => "DPM2 a",
        "lms" => "LMS",
        "dpm_fast" => "DPM fast",
        "dpm_adaptive" => "DPM adaptive",
        "dpmpp_2s_ancestral" => "DPM++ 2S a",
        "dpmpp_sde" | "dpmpp_sde_gpu" => "DPM++ SDE",
        "dpmpp_2m" => "DPM++ 2M",
        "dpmpp_2m_sde" | "dpmpp_2m_sde_gpu" => "DPM++ 2M SDE",
        "dpmpp_3m_sde" | "dpmpp_3m_sde_gpu" => "DPM++ 3M SDE",
        "ddim" => "DDIM",
        "uni_pc" => "UniPC",
        "lcm" => "LCM",
        other => other,
    }
}

/// A1111's name for a ComfyUI scheduler (its "Schedule type"); others keep ComfyUI's.
fn scheduler_name(comfy: &str) -> &str {
    match comfy {
        "normal" => "Normal",
        "karras" => "Karras",
        "exponential" => "Exponential",
        "sgm_uniform" => "SGM Uniform",
        "simple" => "Simple",
        "ddim_uniform" => "DDIM",
        "beta" => "Beta",
        "kl_optimal" => "KL Optimal",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn params(meta: Value) -> Option<String> {
        a1111_parameters(&meta.to_string())
    }

    #[test]
    fn writes_prompt_negative_and_settings_the_way_a1111_does() {
        let text = params(json!({
            "prompt": "a red fox in the snow",
            "blueprintName": "SDXL Base 1.0",
            "values": {
                "prompt": "ignored, the top-level prompt wins",
                "negative": "blurry, low quality",
                "steps": 28,
                "sampler": "euler_ancestral",
                "scheduler": "karras",
                "cfg": 5.5,
                "seed": 9_007_199_254_740_991_u64,
                "width": 1024,
                "height": 768,
                "loras": [
                    { "filename": "fur_detail.safetensors", "strength": 0.8 },
                    { "filename": "sub/style.safetensors", "strength": 1 }
                ]
            }
        }))
        .unwrap();
        assert_eq!(
            text,
            "a red fox in the snow <lora:fur_detail:0.8> <lora:style:1>\n\
             Negative prompt: blurry, low quality\n\
             Steps: 28, Sampler: Euler a, Schedule type: Karras, CFG scale: 5.5, \
             Seed: 9007199254740991, Size: 1024x768, Model: SDXL Base 1.0"
        );
    }

    #[test]
    fn names_the_model_and_lora_files_by_their_short_hash() {
        let model = format!("31E35C80FC{}", "0".repeat(54));
        let fur = format!("7c6bad76eb54{}", "1".repeat(52));
        let text = params(json!({
            "prompt": "fox",
            "blueprintName": "SDXL",
            "modelSha256": model,
            "values": {
                "seed": 1,
                "loras": [
                    { "filename": "fur.safetensors", "strength": 0.8, "sha256": fur },
                    { "filename": "style.safetensors", "strength": 1 },
                    { "filename": "bad.safetensors", "strength": 1, "sha256": "abc" }
                ]
            }
        }))
        .unwrap();
        assert_eq!(
            text,
            "fox <lora:fur:0.8> <lora:style:1> <lora:bad:1>\n\
             Seed: 1, Model hash: 31e35c80fc, Model: SDXL, Lora hashes: \"fur: 7c6bad76eb\""
        );

        // Two hashed LoRAs share the one quoted value.
        let text = params(json!({
            "values": {
                "loras": [
                    { "filename": "a.safetensors", "sha256": "a".repeat(64) },
                    { "filename": "b.safetensors", "sha256": "b".repeat(64) }
                ]
            }
        }))
        .unwrap();
        assert_eq!(
            text,
            "<lora:a:1> <lora:b:1>\nLora hashes: \"a: aaaaaaaaaa, b: bbbbbbbbbb\""
        );

        // A comma in a name would split the pairs, so it is dropped there, as A1111 does.
        let text = params(json!({
            "values": {
                "loras": [{ "filename": "ink, wash.safetensors", "sha256": "c".repeat(64) }]
            }
        }))
        .unwrap();
        assert_eq!(
            text,
            "<lora:ink, wash:1>\nLora hashes: \"ink wash: cccccccccc\""
        );

        // Rows saved before hashes were recorded: nothing is guessed.
        let text = params(json!({ "prompt": "p", "modelSha256": null })).unwrap();
        assert_eq!(text, "p");
    }

    #[test]
    fn leaves_out_what_the_image_did_not_use() {
        // Flux: guidance instead of CFG, no negative, no scheduler; numbers as strings
        // (older rows) still read.
        let text = params(json!({
            "prompt": "castle",
            "values": { "guidance": "3.5", "steps": "20", "seed": 7, "negative": "  " }
        }))
        .unwrap();
        assert_eq!(text, "castle\nSteps: 20, Distilled CFG Scale: 3.5, Seed: 7");
    }

    #[test]
    fn falls_back_to_the_prompt_in_values() {
        let text = params(json!({ "values": { "prompt": "from values" } })).unwrap();
        assert_eq!(text, "from values");
    }

    #[test]
    fn quotes_values_that_would_break_the_settings_line() {
        let text = params(json!({
            "prompt": "p",
            "blueprintName": "My model, v2: final",
            "values": { "sampler": "my,sampler" }
        }))
        .unwrap();
        assert_eq!(
            text,
            "p\nSampler: \"my,sampler\", Model: \"My model, v2: final\""
        );
    }

    #[test]
    fn unknown_samplers_and_schedulers_keep_comfyui_names() {
        let text = params(json!({
            "prompt": "p",
            "values": { "sampler": "res_multistep", "scheduler": "AYS SDXL" }
        }))
        .unwrap();
        assert_eq!(text, "p\nSampler: res_multistep, Schedule type: AYS SDXL");
    }

    #[test]
    fn nothing_to_say_is_none() {
        assert_eq!(params(json!({})), None);
        assert_eq!(params(json!({ "prompt": "", "values": {} })), None);
        assert_eq!(a1111_parameters("not json"), None);
        assert_eq!(a1111_parameters(""), None);
    }

    #[test]
    fn settings_alone_still_make_parameters() {
        let text = params(json!({ "values": { "seed": 1, "steps": 4 } })).unwrap();
        assert_eq!(text, "\nSteps: 4, Seed: 1");
    }
}
