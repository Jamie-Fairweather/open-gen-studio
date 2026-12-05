//! ComfyUI graphs for Image to Prompt and Prompt Enhance: ComfyUI's built-in `CLIPLoader`
//! loads the Qwen3.5 file and its `TextGenerateV2` node writes the text, with our
//! instructions as the system prompt.
//!
//! Every input name and value matches ComfyUI's source at our pinned tag (v0.46.0):
//! - `CLIPLoader` in `nodes.py`: `clip_name`, `type`, optional `device`. A Qwen3.5 file is
//!   recognised from its weights whatever the `type`.
//! - `PrimitiveStringMultiline` ("Text (Multiline)") in `comfy_extras/nodes_primitive.py`:
//!   one `value` input, one STRING output.
//! - `TextGenerateV2` ("Generate Text") in `comfy_extras/nodes_textgen.py`: `clip`, `prompt`,
//!   the optional `images` autogrow group whose inputs are named `images.image1` to
//!   `images.image50`, `max_length`, the `sampling_mode` combo whose `on` option adds
//!   `sampling_mode.<name>` inputs (all seven required), and optional `thinking`,
//!   `use_default_template`, `mtp` and `system_prompt`.
//!
//! `system_prompt` is declared with `force_input`: the ComfyUI page only offers it as a
//! socket, never as a text box. ComfyUI's server does not check that flag, but a link from a
//! core text node is the form the input is built for, so the instructions come from a
//! `PrimitiveStringMultiline` node. The node only uses the system prompt with the default
//! template, so `use_default_template` is always true.
//!
//! With the default template, Qwen3.5's tokenizer (`comfy/text_encoders/qwen35.py`) puts the
//! system prompt in its own `system` turn, wraps `prompt` in the user turn with the image in
//! it, and with `thinking` off closes an empty `<think>` block so the model answers at once.
//! (A `prompt` that starts with `<|im_start|>` would skip the template and the system prompt
//! with it; ours never does.)
//!
//! The node has two outputs: slot 0 is the answer with the `<think>` reasoning taken out,
//! slot 1 is the reasoning. When the reasoning is cut off by `max_length`, slot 0 is empty.
//! A `PreviewAny` shows the answer; with thinking on, a second one shows the reasoning, so
//! the screen can offer it. Each run reads the two back by node id ([`TextGraph`]).
//! Its optional `mtp` input (speculative decoding with a file's multi-token-prediction
//! weights) is left at its default, `auto`.
//!
//! The older `TextGenerate` (deprecated at v0.44.0, input `image` instead of the `images`
//! group) is no longer used.

use super::models::PromptToolsModelId;
use super::prompts::{enhance_request, enhance_system_prompt, image_instructions, image_request};
use super::types::{PromptFormat, PromptTarget};
use serde_json::{json, Map, Value};
use uuid::Uuid;

/// Largest seed a run uses; `TextGenerateV2` takes up to `2**64 - 1`, and a smaller range
/// keeps seeds readable in ComfyUI's logs. The smallest is 1.
const SEED_MAX: u64 = u32::MAX as u64;

/// Most tokens an answer may take without thinking: a long JSON caption fits.
const ANSWER_TOKENS: u32 = 1024;

/// Most tokens with thinking on: the reasoning comes first and counts too.
const THINKING_TOKENS: u32 = 4096;

/// The node class that writes the text.
const TEXT_GENERATE: &str = "TextGenerateV2";

/// The node class that holds the system prompt.
const SYSTEM_PROMPT_TEXT: &str = "PrimitiveStringMultiline";

/// `TextGenerateV2`'s input for the first image of its `images` group.
const FIRST_IMAGE_INPUT: &str = "images.image1";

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

/// `TextGenerateV2`'s output slot with the answer.
const ANSWER_SLOT: usize = 0;

/// `TextGenerateV2`'s output slot with the reasoning.
const REASONING_SLOT: usize = 1;

/// A tool's graph, and the `PreviewAny` nodes whose text is what the model wrote.
#[derive(Debug, Clone)]
pub(crate) struct TextGraph {
    /// The graph to queue.
    pub(crate) workflow: Value,
    /// The node that shows the answer (`TextGenerateV2` slot 0).
    pub(crate) answer_node: &'static str,
    /// The node that shows the reasoning (slot 1); only with thinking on.
    pub(crate) reasoning_node: Option<&'static str>,
}

impl TextGraph {
    /// Finish `workflow` (whose `TextGenerateV2` is node `generate`) with a `PreviewAny` on
    /// the answer as node `answer`, and with thinking on one on the reasoning as `reasoning`.
    fn new(
        mut workflow: Value,
        generate: &str,
        sampling: Sampling,
        answer: &'static str,
        reasoning: &'static str,
    ) -> Self {
        workflow[answer] = preview_any_node((generate, ANSWER_SLOT));
        let reasoning_node = sampling.thinking.then(|| {
            workflow[reasoning] = preview_any_node((generate, REASONING_SLOT));
            reasoning
        });
        Self {
            workflow,
            answer_node: answer,
            reasoning_node,
        }
    }
}

/// Comfy rejects graphs with no `OUTPUT_NODE`. `TextGenerateV2` returns STRINGs but is not
/// an output node - every text graph ends in built-in PreviewAny nodes on its outputs.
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

/// The core text node holding our instructions, linked into `system_prompt`.
fn system_prompt_node(instructions: &str) -> Value {
    json!({
        "class_type": SYSTEM_PROMPT_TEXT,
        "inputs": { "value": instructions }
    })
}

/// `TextGenerateV2` on the CLIP from node `"1"`, with the system prompt from node `system`,
/// asking `prompt`, with the image from node `image` when there is one.
fn text_generate_node(
    prompt: &str,
    system: &str,
    image: Option<&str>,
    sampling: Sampling,
) -> Value {
    let mut inputs = Map::new();
    inputs.insert("clip".into(), json!(["1", 0]));
    inputs.insert("prompt".into(), json!(prompt));
    if let Some(node) = image {
        inputs.insert(FIRST_IMAGE_INPUT.into(), json!([node, 0]));
    }
    inputs.insert("max_length".into(), json!(sampling.max_length()));
    for (name, value) in sampling.inputs() {
        inputs.insert(name.into(), value);
    }
    inputs.insert("thinking".into(), json!(sampling.thinking));
    // The node ignores `system_prompt` without the default template.
    inputs.insert("use_default_template".into(), json!(true));
    inputs.insert("system_prompt".into(), json!([system, 0]));
    json!({ "class_type": TEXT_GENERATE, "inputs": inputs })
}

/// Image to Prompt: `model` looks at the uploaded image `filename` (in ComfyUI's input
/// folder) and follows our rules for `format` (the system prompt), asked for `format` and
/// `target` in the user turn.
pub(crate) fn build_image_workflow(
    model: PromptToolsModelId,
    format: PromptFormat,
    target: PromptTarget,
    filename: &str,
    sampling: Sampling,
) -> TextGraph {
    let workflow = json!({
        "1": loader_node(model),
        "2": system_prompt_node(&image_instructions(format)),
        "3": {
            "class_type": "LoadImage",
            "inputs": { "image": filename }
        },
        "4": text_generate_node(&image_request(format, target), "2", Some("3"), sampling),
    });
    TextGraph::new(workflow, "4", sampling, "5", "6")
}

/// Prompt Enhance: `model` rewrites `prompt` for `target` in `mode`, from text alone. The
/// rules for `mode` are the system prompt; the user turn is the target hint and `prompt`.
pub(crate) fn build_enhance_workflow(
    model: PromptToolsModelId,
    prompt: &str,
    target: PromptTarget,
    mode: &str,
    sampling: Sampling,
) -> TextGraph {
    let workflow = json!({
        "1": loader_node(model),
        "2": system_prompt_node(&enhance_system_prompt(mode)),
        "3": text_generate_node(&enhance_request(prompt, target), "2", None, sampling),
    });
    TextGraph::new(workflow, "3", sampling, "4", "5")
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

    /// Which tool built a graph, and what it was asked.
    #[derive(Debug, Clone, Copy)]
    enum Tool {
        Image(PromptFormat),
        Enhance,
    }

    /// Every graph a tool can send: each tool, model and thinking setting.
    fn every_graph() -> Vec<(String, Value, PromptToolsModelId, Sampling, Tool)> {
        every_text_graph()
            .into_iter()
            .map(|(what, graph, model, sampling, tool)| {
                (what, graph.workflow, model, sampling, tool)
            })
            .collect()
    }

    /// [`every_graph`] with the nodes each run reads its text from.
    fn every_text_graph() -> Vec<(String, TextGraph, PromptToolsModelId, Sampling, Tool)> {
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
                        Tool::Image(format),
                    ));
                }
                graphs.push((
                    format!("enhance {model:?} thinking={}", sampling.thinking),
                    build_enhance_workflow(model, "a cat", PromptTarget::Flux, "expand", sampling),
                    model,
                    sampling,
                    Tool::Enhance,
                ));
            }
        }
        graphs
    }

    /// The id of the graph's only `TextGenerateV2` node.
    fn generate_node(graph: &Value) -> &str {
        let nodes = nodes_of_class(graph, TEXT_GENERATE);
        assert_eq!(nodes.len(), 1, "one {TEXT_GENERATE} per graph");
        nodes[0]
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
        for (what, graph, _, _, _) in every_graph() {
            assert_valid_graph(&what, &graph);
            // Never the deprecated node, whose `image` input goes away with it.
            assert!(nodes_of_class(&graph, "TextGenerate").is_empty(), "{what}");
        }
    }

    #[test]
    fn the_loader_names_the_chosen_models_file() {
        for (what, graph, model, _, _) in every_graph() {
            let loader = &graph[nodes_of_class(&graph, "CLIPLoader")[0]]["inputs"];
            assert_eq!(loader["clip_name"], model.clip_name(), "{what}");
            assert_eq!(loader["type"], "stable_diffusion", "{what}");
        }
        let nine = build_enhance_workflow(Qwen9B, "a", PromptTarget::Flux, "expand", OFF).workflow;
        let four = build_enhance_workflow(Qwen4B, "a", PromptTarget::Flux, "expand", OFF).workflow;
        assert_ne!(
            nine["1"]["inputs"]["clip_name"],
            four["1"]["inputs"]["clip_name"]
        );
    }

    #[test]
    fn thinking_is_sent_as_the_nodes_input_with_its_own_sampling() {
        for (what, graph, _, sampling, _) in every_graph() {
            let inputs = &graph[generate_node(&graph)]["inputs"];
            assert_eq!(inputs["thinking"], sampling.thinking, "{what}");
            assert_eq!(inputs["use_default_template"], true, "{what}");
            assert_eq!(inputs["sampling_mode"], "on", "{what}");
            assert_eq!(inputs["sampling_mode.seed"], sampling.seed, "{what}");
            let (max_length, temperature, top_p) = if sampling.thinking {
                (THINKING_TOKENS, 1.0, 0.95)
            } else {
                (ANSWER_TOKENS, 0.7, 0.8)
            };
            assert_eq!(inputs["max_length"], max_length, "{what}");
            assert_eq!(inputs["sampling_mode.temperature"], temperature, "{what}");
            assert_eq!(inputs["sampling_mode.top_p"], top_p, "{what}");
            assert_eq!(inputs["sampling_mode.top_k"], 20, "{what}");
            assert_eq!(inputs["sampling_mode.presence_penalty"], 1.5, "{what}");
            // `mtp` stays at the node's default.
            assert!(inputs.get("mtp").is_none(), "{what}");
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
    fn every_input_name_is_one_text_generate_v2_takes() {
        // `TextGenerateV2`'s inputs at v0.46.0, with the image group's first slot.
        let known = [
            "clip",
            "prompt",
            FIRST_IMAGE_INPUT,
            "max_length",
            "sampling_mode",
            "thinking",
            "use_default_template",
            "mtp",
            "system_prompt",
        ];
        for (what, graph, _, _, _) in every_graph() {
            for name in graph[generate_node(&graph)]["inputs"]
                .as_object()
                .unwrap()
                .keys()
            {
                assert!(
                    known.contains(&name.as_str()) || name.starts_with("sampling_mode."),
                    "{what}: unknown input {name}"
                );
            }
        }
    }

    #[test]
    fn our_instructions_are_the_system_prompt_and_the_user_turn_is_only_the_ask() {
        for (what, graph, _, _, tool) in every_graph() {
            let generate = generate_node(&graph);
            let inputs = &graph[generate]["inputs"];
            let (system, _) = link_of(&graph, generate, "system_prompt")
                .unwrap_or_else(|| panic!("{what}: system_prompt is not linked"));
            assert_eq!(graph[system]["class_type"], SYSTEM_PROMPT_TEXT, "{what}");
            let (rules, ask) = match tool {
                Tool::Image(format) => (
                    image_instructions(format),
                    image_request(format, PromptTarget::Flux),
                ),
                Tool::Enhance => (
                    enhance_system_prompt("expand"),
                    enhance_request("a cat", PromptTarget::Flux),
                ),
            };
            assert_eq!(graph[system]["inputs"]["value"], rules, "{what}");
            assert_eq!(inputs["prompt"], ask, "{what}");
            // The rules are not repeated in the user turn.
            assert!(!ask.contains(&rules), "{what}");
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
        )
        .workflow;
        let generate = generate_node(&image);
        let load = nodes_of_class(&image, "LoadImage")[0];
        assert_eq!(image[load]["inputs"]["image"], "in.png");
        assert_eq!(
            link_of(&image, generate, FIRST_IMAGE_INPUT),
            Some((load, 0))
        );
        assert!(image[generate]["inputs"].get("image").is_none());
        assert_eq!(link_of(&image, generate, "clip"), Some(("1", 0)));

        let enhance =
            build_enhance_workflow(Qwen4B, "a cat", PromptTarget::Flux, "expand", OFF).workflow;
        let generate = generate_node(&enhance);
        assert!(nodes_of_class(&enhance, "LoadImage").is_empty());
        assert!(enhance[generate]["inputs"]
            .as_object()
            .unwrap()
            .keys()
            .all(|k| !k.starts_with("images.") && k != "image"));
        assert!(enhance[generate]["inputs"]["prompt"]
            .as_str()
            .unwrap()
            .ends_with("\na cat"));
    }

    #[test]
    fn the_answer_node_shows_slot_0_and_the_reasoning_node_slot_1_only_when_thinking() {
        // `TextGenerateV2` slot 0 is the answer, slot 1 the reasoning (ComfyUI v0.46.0).
        for (what, graph, _, sampling, _) in every_text_graph() {
            let workflow = &graph.workflow;
            let generate = generate_node(workflow);
            let previews = nodes_of_class(workflow, "PreviewAny");
            assert_eq!(
                graph.workflow[graph.answer_node]["class_type"], "PreviewAny",
                "{what}"
            );
            assert_eq!(
                link_of(workflow, graph.answer_node, "source"),
                Some((generate, ANSWER_SLOT)),
                "{what}"
            );
            if sampling.thinking {
                let reasoning = graph
                    .reasoning_node
                    .unwrap_or_else(|| panic!("{what}: no reasoning node"));
                assert_ne!(reasoning, graph.answer_node, "{what}");
                assert_eq!(
                    link_of(workflow, reasoning, "source"),
                    Some((generate, REASONING_SLOT)),
                    "{what}"
                );
                assert_eq!(previews.len(), 2, "{what}");
            } else {
                // Thinking off: nothing to show, so no second preview.
                assert_eq!(graph.reasoning_node, None, "{what}");
                assert_eq!(previews.len(), 1, "{what}");
            }
        }
    }
}
