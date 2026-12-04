//! ComfyUI graphs for Image to Prompt and Prompt Enhance: ComfyUI's built-in `CLIPLoader`
//! loads the Qwen3.5 file and its `TextGenerate` node writes the text.
//!
//! Every input name and value matches ComfyUI's source at our pinned tag (v0.46.0):
//! `CLIPLoader` in `nodes.py` (`clip_name`, `type`, optional `device`; a Qwen3.5 file is
//! recognised from its weights whatever the `type`), and `TextGenerate` in
//! `comfy_extras/nodes_textgen.py` (`clip`, `prompt`, optional `image`, `max_length`, the
//! `sampling_mode` combo whose `on` option adds `sampling_mode.<name>` inputs, optional
//! `thinking` and `use_default_template`). With the default template, Qwen3.5's tokenizer
//! (`comfy/text_encoders/qwen35.py`) wraps the prompt in its chat turn, puts the image in
//! it, and with `thinking` off closes an empty `<think>` block so the model answers at once.
//!
//! At v0.46.0 `TextGenerate` is marked deprecated in favour of `TextGenerateV2` (which takes
//! its images as `images.image1`…), but it is still registered with the same inputs. It has
//! two outputs: slot 0 is the answer with the `<think>` reasoning taken out, slot 1 is the
//! reasoning. When the reasoning is cut off by `max_length`, slot 0 is empty. Its optional
//! `mtp` input (speculative decoding with a file's multi-token-prediction weights) is left
//! at its default, `auto`, and its optional `system_prompt` is not sent.

use super::models::PromptToolsModelId;
use super::prompts::{enhance_request, image_instructions};
use super::types::{PromptFormat, PromptTarget};
use serde_json::{json, Map, Value};
use uuid::Uuid;

/// Largest seed a run uses; `TextGenerate` takes up to `2**64 - 1`, and a smaller range
/// keeps seeds readable in ComfyUI's logs. The smallest is 1.
const SEED_MAX: u64 = u32::MAX as u64;

/// Most tokens an answer may take without thinking: a long JSON caption fits.
const ANSWER_TOKENS: u32 = 1024;

/// Most tokens with thinking on: the reasoning comes first and counts too.
const THINKING_TOKENS: u32 = 4096;

/// A fresh seed for one run, in `1..=SEED_MAX`, so running a tool again ("Enhance again",
/// Generate again) samples new text instead of repeating the last answer.
pub(crate) fn random_seed() -> u64 {
    (Uuid::new_v4().as_u128() % u128::from(SEED_MAX)) as u64 + 1
}

/// How one run samples: thinking on or off, and its seed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sampling {
    /// Send `thinking` to the node: the model reasons in a `<think>` block first.
    pub(crate) thinking: bool,
    /// The run's seed ([`random_seed`]).
    pub(crate) seed: u64,
}

impl Sampling {
    /// `max_length`: room for the answer, and for the reasoning before it when thinking.
    fn max_length(self) -> u32 {
        if self.thinking {
            THINKING_TOKENS
        } else {
            ANSWER_TOKENS
        }
    }

    /// The `sampling_mode` inputs: Qwen3.5's recommended settings for each mode
    /// (temperature 0.7 / top-p 0.8 answering at once, 1.0 / 0.95 thinking; top-k 20, no
    /// min-p, presence penalty 1.5, no repetition penalty).
    fn inputs(self) -> [(&'static str, Value); 8] {
        let (temperature, top_p) = if self.thinking {
            (1.0, 0.95)
        } else {
            (0.7, 0.8)
        };
        [
            ("sampling_mode", json!("on")),
            ("sampling_mode.temperature", json!(temperature)),
            ("sampling_mode.top_k", json!(20)),
            ("sampling_mode.top_p", json!(top_p)),
            ("sampling_mode.min_p", json!(0.0)),
            ("sampling_mode.repetition_penalty", json!(1.0)),
            ("sampling_mode.seed", json!(self.seed)),
            ("sampling_mode.presence_penalty", json!(1.5)),
        ]
    }
}

/// Comfy rejects graphs with no `OUTPUT_NODE`. `TextGenerate` returns STRINGs but is not
/// an output node - terminate every text graph with built-in PreviewAny on its answer
/// (slot 0).
fn preview_any_node(source: (&str, usize)) -> Value {
    json!({
        "class_type": "PreviewAny",
        "inputs": {
            "source": [source.0, source.1]
        }
    })
}

/// `CLIPLoader` for `model`'s file in `text_encoders`.
fn loader_node(model: PromptToolsModelId) -> Value {
    json!({
        "class_type": "CLIPLoader",
        "inputs": {
            "clip_name": model.clip_name(),
            "type": "stable_diffusion",
            "device": "default"
        }
    })
}

/// `TextGenerate` on the CLIP from node `"1"`, asking `prompt`, with the image from node
/// `image` when there is one.
fn text_generate_node(prompt: &str, image: Option<&str>, sampling: Sampling) -> Value {
    let mut inputs = Map::new();
    inputs.insert("clip".into(), json!(["1", 0]));
    inputs.insert("prompt".into(), json!(prompt));
    if let Some(node) = image {
        inputs.insert("image".into(), json!([node, 0]));
    }
    inputs.insert("max_length".into(), json!(sampling.max_length()));
    for (name, value) in sampling.inputs() {
        inputs.insert(name.into(), value);
    }
    inputs.insert("thinking".into(), json!(sampling.thinking));
    inputs.insert("use_default_template".into(), json!(true));
    json!({ "class_type": "TextGenerate", "inputs": inputs })
}

/// Image to Prompt: `model` looks at the uploaded image `filename` (in ComfyUI's input
/// folder) and answers our instructions for `format`.
pub(crate) fn build_image_workflow(
    model: PromptToolsModelId,
    format: PromptFormat,
    target: PromptTarget,
    filename: &str,
    sampling: Sampling,
) -> Value {
    let prompt = image_instructions(format, target);
    json!({
        "1": loader_node(model),
        "2": {
            "class_type": "LoadImage",
            "inputs": { "image": filename }
        },
        "3": text_generate_node(&prompt, Some("2"), sampling),
        "4": preview_any_node(("3", 0))
    })
}

/// Prompt Enhance: `model` rewrites `prompt` for `target` in `mode`, from text alone.
pub(crate) fn build_enhance_workflow(
    model: PromptToolsModelId,
    prompt: &str,
    target: PromptTarget,
    mode: &str,
    sampling: Sampling,
) -> Value {
    let request = enhance_request(prompt, target, mode);
    json!({
        "1": loader_node(model),
        "2": text_generate_node(&request, None, sampling),
        "3": preview_any_node(("2", 0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::graph_check::{assert_valid_graph, link_of, nodes_of_class};
    use PromptToolsModelId::{Qwen4B, Qwen9B};

    const OFF: Sampling = Sampling {
        thinking: false,
        seed: 42,
    };
    const ON: Sampling = Sampling {
        thinking: true,
        seed: 7,
    };

    /// Every graph a tool can send: each tool, model and thinking setting.
    fn every_graph() -> Vec<(String, Value, PromptToolsModelId, Sampling)> {
        let mut graphs = Vec::new();
        for model in PromptToolsModelId::ALL {
            for sampling in [OFF, ON] {
                for format in [
                    PromptFormat::General,
                    PromptFormat::Structured,
                    PromptFormat::GraphicDesign,
                    PromptFormat::Json,
                ] {
                    graphs.push((
                        format!("image {model:?} {format:?} thinking={}", sampling.thinking),
                        build_image_workflow(model, format, PromptTarget::Flux, "in.png", sampling),
                        model,
                        sampling,
                    ));
                }
                graphs.push((
                    format!("enhance {model:?} thinking={}", sampling.thinking),
                    build_enhance_workflow(model, "a cat", PromptTarget::Flux, "expand", sampling),
                    model,
                    sampling,
                ));
            }
        }
        graphs
    }

    #[test]
    fn each_run_gets_a_fresh_seed_in_the_node_range() {
        let seeds: Vec<u64> = (0..64).map(|_| random_seed()).collect();
        assert!(seeds.iter().all(|s| (1..=SEED_MAX).contains(s)));
        // Not one fixed value: "Enhance again" must not repeat the same text.
        assert!(seeds.iter().any(|s| *s != seeds[0]));
    }

    #[test]
    fn every_graph_is_wired_for_comfyui() {
        for (what, graph, _, _) in every_graph() {
            assert_valid_graph(&what, &graph);
        }
    }

    #[test]
    fn the_loader_names_the_chosen_models_file() {
        for (what, graph, model, _) in every_graph() {
            let loader = &graph[nodes_of_class(&graph, "CLIPLoader")[0]]["inputs"];
            assert_eq!(loader["clip_name"], model.clip_name(), "{what}");
            assert_eq!(loader["type"], "stable_diffusion", "{what}");
        }
        let nine = build_enhance_workflow(Qwen9B, "a", PromptTarget::Flux, "expand", OFF);
        let four = build_enhance_workflow(Qwen4B, "a", PromptTarget::Flux, "expand", OFF);
        assert_ne!(
            nine["1"]["inputs"]["clip_name"],
            four["1"]["inputs"]["clip_name"]
        );
    }

    #[test]
    fn thinking_is_sent_as_the_nodes_input_with_its_own_sampling() {
        for (what, graph, _, sampling) in every_graph() {
            let node = nodes_of_class(&graph, "TextGenerate")[0];
            let inputs = &graph[node]["inputs"];
            assert_eq!(inputs["thinking"], sampling.thinking, "{what}");
            assert_eq!(inputs["use_default_template"], true, "{what}");
            assert_eq!(inputs["sampling_mode"], "on", "{what}");
            assert_eq!(inputs["sampling_mode.seed"], sampling.seed, "{what}");
            let (max_length, temperature) = if sampling.thinking {
                (THINKING_TOKENS, 1.0)
            } else {
                (ANSWER_TOKENS, 0.7)
            };
            assert_eq!(inputs["max_length"], max_length, "{what}");
            assert_eq!(inputs["sampling_mode.temperature"], temperature, "{what}");
            // Every sampling input the `on` option has at v0.46.0, and no other.
            let sampling_keys: Vec<&str> = inputs
                .as_object()
                .unwrap()
                .keys()
                .filter(|k| k.starts_with("sampling_mode."))
                .map(String::as_str)
                .collect();
            let mut want = vec![
                "sampling_mode.min_p",
                "sampling_mode.presence_penalty",
                "sampling_mode.repetition_penalty",
                "sampling_mode.seed",
                "sampling_mode.temperature",
                "sampling_mode.top_k",
                "sampling_mode.top_p",
            ];
            want.sort_unstable();
            let mut got = sampling_keys;
            got.sort_unstable();
            assert_eq!(got, want, "{what}");
        }
    }

    #[test]
    fn image_to_prompt_sends_the_image_and_enhance_sends_text_only() {
        let image = build_image_workflow(
            Qwen4B,
            PromptFormat::Json,
            PromptTarget::Flux,
            "in.png",
            OFF,
        );
        assert_eq!(image["2"]["inputs"]["image"], "in.png");
        assert_eq!(link_of(&image, "3", "image"), Some(("2", 0)));
        assert_eq!(link_of(&image, "3", "clip"), Some(("1", 0)));
        assert_eq!(
            image["3"]["inputs"]["prompt"],
            image_instructions(PromptFormat::Json, PromptTarget::Flux)
        );

        let enhance = build_enhance_workflow(Qwen4B, "a cat", PromptTarget::Flux, "expand", OFF);
        assert!(nodes_of_class(&enhance, "LoadImage").is_empty());
        assert!(enhance["2"]["inputs"].get("image").is_none());
        assert!(enhance["2"]["inputs"]["prompt"]
            .as_str()
            .unwrap()
            .ends_with("\na cat"));
    }

    #[test]
    fn the_preview_shows_the_answer_slot_not_the_reasoning() {
        // `TextGenerate` slot 0 is the answer, slot 1 the reasoning (ComfyUI v0.46.0).
        for (what, graph, _, _) in every_graph() {
            let generate = nodes_of_class(&graph, "TextGenerate")[0];
            let preview = nodes_of_class(&graph, "PreviewAny")[0];
            assert_eq!(
                link_of(&graph, preview, "source"),
                Some((generate, 0)),
                "{what}"
            );
        }
    }
}
