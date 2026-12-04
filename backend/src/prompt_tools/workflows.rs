//! Comfy utility workflow builders for Image→Prompt and Prompt Enhancer.

use super::prompts::{
    enhance_system_prompt, general_custom_prompt, graphic_custom_prompt, json_custom_prompt,
    structured_custom_prompt,
};
use super::types::{PromptFormat, PromptTarget, QWENVL_MODEL_NAME, QWENVL_QUANT};
use serde_json::{json, Value};
use uuid::Uuid;

/// Largest seed the QwenVL nodes take (`2**32 - 1`); their smallest is 1.
const SEED_MAX: u64 = u32::MAX as u64;

/// A fresh seed for one run, in `1..=SEED_MAX`, so running a tool again ("Enhance again",
/// Generate again) samples new text instead of repeating the last answer.
pub(crate) fn random_seed() -> u64 {
    (Uuid::new_v4().as_u128() % u128::from(SEED_MAX)) as u64 + 1
}

/// Comfy rejects graphs with no `OUTPUT_NODE`. Caption nodes return STRING but are not
/// output nodes - terminate every utility graph with built-in PreviewAny.
fn preview_any_node(source: (&str, usize)) -> Value {
    json!({
        "class_type": "PreviewAny",
        "inputs": {
            "source": [source.0, source.1]
        }
    })
}

pub(crate) fn build_qwenvl_image(filename: &str, custom_prompt: &str, seed: u64) -> Value {
    json!({
        "1": {
            "class_type": "LoadImage",
            "inputs": { "image": filename }
        },
        "2": {
            "class_type": "AILab_QwenVL",
            "inputs": {
                "image": ["1", 0],
                "model_name": QWENVL_MODEL_NAME,
                "quantization": QWENVL_QUANT,
                "attention_mode": "auto",
                "preset_prompt": "🖼️ Detailed Description",
                "custom_prompt": custom_prompt,
                "max_tokens": 1024,
                "keep_model_loaded": false,
                "seed": seed
            }
        },
        "3": preview_any_node(("2", 0))
    })
}

pub(crate) fn build_enhance_workflow(
    prompt: &str,
    target: PromptTarget,
    mode: &str,
    seed: u64,
) -> Value {
    let system = enhance_system_prompt(target, mode);
    json!({
        "1": {
            "class_type": "AILab_QwenVL_PromptEnhancer",
            "inputs": {
                "model_name": QWENVL_MODEL_NAME,
                "quantization": QWENVL_QUANT,
                "attention_mode": "auto",
                "use_torch_compile": false,
                "device": "auto",
                "prompt_text": prompt,
                "enhancement_style": "📝 Enhance",
                "custom_system_prompt": system,
                "max_tokens": 768,
                "temperature": 0.7,
                "top_p": 0.9,
                "repetition_penalty": 1.1,
                "keep_model_loaded": false,
                "seed": seed
            }
        },
        "2": preview_any_node(("1", 0))
    })
}

pub(crate) fn build_workflow(
    format: PromptFormat,
    target: PromptTarget,
    filename: &str,
    seed: u64,
) -> Result<Value, String> {
    let custom_prompt = match format {
        PromptFormat::General => general_custom_prompt(target),
        PromptFormat::Structured => structured_custom_prompt(target),
        PromptFormat::Json => json_custom_prompt(target),
        PromptFormat::GraphicDesign => graphic_custom_prompt(target),
    };
    Ok(build_qwenvl_image(filename, &custom_prompt, seed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_run_gets_a_fresh_seed_in_the_node_range() {
        let seeds: Vec<u64> = (0..64).map(|_| random_seed()).collect();
        assert!(seeds.iter().all(|s| (1..=SEED_MAX).contains(s)));
        // Not one fixed value: "Enhance again" must not repeat the same text.
        assert!(seeds.iter().any(|s| *s != seeds[0]));
    }

    #[test]
    fn workflows_carry_the_seed_they_are_given() {
        let enhance = build_enhance_workflow("a cat", PromptTarget::Flux, "expand", 42);
        assert_eq!(enhance["1"]["inputs"]["seed"], 42);
        let caption = build_workflow(PromptFormat::Json, PromptTarget::Flux, "in.png", 7).unwrap();
        assert_eq!(caption["2"]["inputs"]["seed"], 7);
        assert_eq!(caption["1"]["inputs"]["image"], "in.png");
    }
}
