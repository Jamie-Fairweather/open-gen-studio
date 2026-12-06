//! The ComfyUI graph for one agent call: `CLIPLoader` (as in Prompt Tools), one `LoadImage`
//! per picture, `TextGenerateV2` in raw mode on our rendered text, and a `PreviewAny` on
//! each of its outputs (0: the answer, 1: the reasoning).
//!
//! The parts come from Prompt Tools' graphs (`prompt_tools/workflows.rs`); only the
//! generator differs ([`raw_text_generate_node`]): no default template, no system prompt.

use super::conversation::Conversation;
use super::render::render;
use crate::prompt_tools::{
    loader_node, preview_any_node, random_seed, raw_text_generate_node, PromptToolsModelId,
    Sampling, ANSWER_SLOT, REASONING_SLOT,
};
use serde_json::{json, Value};

/// How one agent call samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChatSampling {
    /// Let the model reason in a `<think>` block before it answers.
    pub(crate) thinking: bool,
    /// Most tokens the answer may take, reasoning included. The caller picks it (#400).
    pub(crate) max_length: u32,
}

/// One agent call's graph, and the `PreviewAny` nodes its text is read from.
#[derive(Debug, Clone)]
pub(crate) struct ChatGraph {
    /// The graph to queue.
    pub(crate) workflow: Value,
    /// The node that shows the answer (`TextGenerateV2` output 0).
    pub(crate) answer_node: &'static str,
    /// The node that shows the reasoning (output 1).
    pub(crate) reasoning_node: &'static str,
}

/// Node id of the `CLIPLoader`; [`raw_text_generate_node`] takes its CLIP from `"1"`.
const LOADER_NODE: &str = "1";
/// Node id of `TextGenerateV2`.
const GENERATE_NODE: &str = "2";
/// Node id of the `PreviewAny` on the answer.
const ANSWER_NODE: &str = "3";
/// Node id of the `PreviewAny` on the reasoning.
const REASONING_NODE: &str = "4";
/// Node id of the first `LoadImage`; picture `n` (1-based) is node `FIRST_IMAGE_NODE + n - 1`.
const FIRST_IMAGE_NODE: usize = 5;

/// The graph that runs `conversation` on `model`, with the staged images `filenames` (in
/// ComfyUI's input folder) wired to `images.image1`, `images.image2`, … in that order, which
/// must be the order of the conversation's picture markers
/// ([`Conversation::picture_handles`]).
///
/// The text ends as `sampling` says (an open `<think>` with thinking on) and the node's
/// `thinking` input matches it. Every build gets a fresh seed: ComfyUI reuses its saved
/// result for identical inputs, so a fixed seed would give back the last answer at once.
pub(crate) fn build_chat_workflow(
    model: PromptToolsModelId,
    conversation: &Conversation,
    filenames: &[String],
    sampling: ChatSampling,
) -> ChatGraph {
    let prompt = render(conversation, sampling.thinking);
    let mut workflow = json!({ LOADER_NODE: loader_node(model) });
    let image_nodes: Vec<String> = filenames
        .iter()
        .enumerate()
        .map(|(i, filename)| {
            let node = (FIRST_IMAGE_NODE + i).to_string();
            workflow[node.as_str()] = json!({
                "class_type": "LoadImage",
                "inputs": { "image": filename }
            });
            node
        })
        .collect();
    workflow[GENERATE_NODE] = raw_text_generate_node(
        &prompt,
        &image_nodes,
        sampling.max_length,
        Sampling {
            thinking: sampling.thinking,
            seed: random_seed(),
        },
    );
    workflow[ANSWER_NODE] = preview_any_node((GENERATE_NODE, ANSWER_SLOT));
    workflow[REASONING_NODE] = preview_any_node((GENERATE_NODE, REASONING_SLOT));
    ChatGraph {
        workflow,
        answer_node: ANSWER_NODE,
        reasoning_node: REASONING_NODE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::agent::conversation::{ToolSchema, Turn, UserPart};
    use crate::recipe::graph_check::{assert_valid_graph, link_of, nodes_of_class};

    const OFF: ChatSampling = ChatSampling {
        thinking: false,
        max_length: 1024,
    };
    const ON: ChatSampling = ChatSampling {
        thinking: true,
        max_length: 4096,
    };

    /// Two user turns with three pictures between them.
    fn conversation() -> Conversation {
        Conversation {
            system: "Be brief.".into(),
            tools: vec![ToolSchema::new(
                "edit_image",
                "Change a picture.",
                r#"{"type":"object","properties":{"image":{"type":"string"}},"required":["image"]}"#,
            )
            .unwrap()],
            turns: vec![
                Turn::User(vec![
                    UserPart::Picture("img_1".into()),
                    UserPart::Text("Look.".into()),
                ]),
                Turn::User(vec![
                    UserPart::Text("Now ".into()),
                    UserPart::Picture("img_2".into()),
                    UserPart::Text(" and ".into()),
                    UserPart::Picture("img_3".into()),
                ]),
            ],
        }
    }

    /// The staged file for each picture, in marker order.
    fn filenames() -> Vec<String> {
        ["a.png", "b.png", "c.png"].map(String::from).to_vec()
    }

    /// `TextGenerateV2`'s input for picture `n` (1-based).
    fn image_input(n: usize) -> String {
        format!("images.image{n}")
    }

    fn generate(graph: &Value) -> &Value {
        let nodes = nodes_of_class(graph, "TextGenerateV2");
        assert_eq!(nodes.len(), 1);
        &graph[nodes[0]]["inputs"]
    }

    #[test]
    fn the_graph_is_wired_for_comfyui() {
        for sampling in [OFF, ON] {
            let graph = build_chat_workflow(
                PromptToolsModelId::Qwen9B,
                &conversation(),
                &filenames(),
                sampling,
            );
            assert_valid_graph("chat", &graph.workflow);
            let loader = &graph.workflow[nodes_of_class(&graph.workflow, "CLIPLoader")[0]];
            assert_eq!(
                loader["inputs"]["clip_name"],
                PromptToolsModelId::Qwen9B.clip_name()
            );
            assert_eq!(loader["inputs"]["type"], "stable_diffusion");
            assert_eq!(
                link_of(&graph.workflow, GENERATE_NODE, "clip"),
                Some((LOADER_NODE, 0))
            );
        }
    }

    #[test]
    fn two_builds_of_the_same_conversation_get_different_seeds() {
        let seeds: Vec<Value> = (0..8)
            .map(|_| {
                let graph = build_chat_workflow(
                    PromptToolsModelId::Qwen4B,
                    &conversation(),
                    &filenames(),
                    OFF,
                );
                generate(&graph.workflow)["sampling_mode.seed"].clone()
            })
            .collect();
        assert!(seeds.iter().all(Value::is_u64));
        assert!(seeds.iter().any(|seed| *seed != seeds[0]));
    }

    #[test]
    fn the_raw_node_has_our_text_and_no_template_or_system_prompt() {
        for sampling in [OFF, ON] {
            let conversation = conversation();
            let graph = build_chat_workflow(
                PromptToolsModelId::Qwen4B,
                &conversation,
                &filenames(),
                sampling,
            );
            let inputs = generate(&graph.workflow);
            assert_eq!(inputs["use_default_template"], false);
            assert!(inputs.get("system_prompt").is_none());
            assert!(nodes_of_class(&graph.workflow, "PrimitiveStringMultiline").is_empty());
            assert_eq!(inputs["prompt"], render(&conversation, sampling.thinking));
            assert!(inputs["prompt"]
                .as_str()
                .unwrap()
                .starts_with("<|im_start|>"));
            // `thinking` matches how the text ends.
            assert_eq!(inputs["thinking"], sampling.thinking);
            let ends_open = inputs["prompt"]
                .as_str()
                .unwrap()
                .ends_with("<|im_start|>assistant\n<think>\n");
            assert_eq!(ends_open, sampling.thinking);
            assert_eq!(inputs["max_length"], sampling.max_length);
            assert_eq!(inputs["sampling_mode"], "on");
        }
    }

    #[test]
    fn pictures_are_wired_to_the_image_inputs_in_marker_order() {
        let conversation = conversation();
        assert_eq!(conversation.picture_handles(), ["img_1", "img_2", "img_3"]);
        let graph =
            build_chat_workflow(PromptToolsModelId::Qwen4B, &conversation, &filenames(), OFF);
        let workflow = &graph.workflow;
        assert_eq!(nodes_of_class(workflow, "LoadImage").len(), 3);
        for (i, name) in filenames().iter().enumerate() {
            let (load, slot) = link_of(workflow, GENERATE_NODE, &image_input(i + 1))
                .unwrap_or_else(|| panic!("images.image{} not wired", i + 1));
            assert_eq!(slot, 0);
            assert_eq!(workflow[load]["class_type"], "LoadImage");
            assert_eq!(workflow[load]["inputs"]["image"], *name);
        }
        assert!(generate(workflow).get(image_input(4)).is_none());
        // Text only: no image inputs at all.
        let text_only = build_chat_workflow(
            PromptToolsModelId::Qwen4B,
            &Conversation::default(),
            &[],
            OFF,
        );
        assert!(nodes_of_class(&text_only.workflow, "LoadImage").is_empty());
        assert!(generate(&text_only.workflow)
            .as_object()
            .unwrap()
            .keys()
            .all(|key| !key.starts_with("images.")));
    }

    #[test]
    fn both_outputs_are_previewed_so_the_run_can_read_them() {
        for sampling in [OFF, ON] {
            let graph = build_chat_workflow(
                PromptToolsModelId::Qwen4B,
                &conversation(),
                &filenames(),
                sampling,
            );
            let workflow = &graph.workflow;
            assert_eq!(nodes_of_class(workflow, "PreviewAny").len(), 2);
            assert_eq!(
                link_of(workflow, graph.answer_node, "source"),
                Some((GENERATE_NODE, ANSWER_SLOT))
            );
            assert_eq!(
                link_of(workflow, graph.reasoning_node, "source"),
                Some((GENERATE_NODE, REASONING_SLOT))
            );
        }
    }
}
