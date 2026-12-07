//! One agent call: a conversation goes to ComfyUI, the reply comes back parsed.
//!
//! It only needs ComfyUI's port. Starting ComfyUI, staging the pictures and freeing graphics
//! memory (`/free`) are the caller's job: the chat model job does them (`chat::job`).

use super::conversation::Conversation;
use super::graph::{build_chat_workflow, ChatGraph, ChatSampling};
use super::parse::{parse_reply, AgentReply, ReplyError};
use crate::generate::{self, TextOutputs};
use crate::gpu_jobs::CancelToken;
use crate::prompt_tools::{
    check_tool_nodes_loaded, wait_for_text_or_cancel, PromptToolsModelId, TEXT_IDLE_TIMEOUT,
};
use std::fmt;
use uuid::Uuid;

/// Why an agent call gave no reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RunError {
    /// The call was cancelled before or while it ran.
    Cancelled,
    /// The number of images does not match the conversation's picture markers, so ComfyUI
    /// would leave a marker empty or drop an image.
    PictureCount {
        /// The markers in the conversation.
        markers: usize,
        /// The images sent.
        images: usize,
    },
    /// ComfyUI could not run the graph, or the wait for it failed.
    Comfy(String),
    /// The model answered, but the answer can't be used.
    Reply(ReplyError),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("cancelled"),
            Self::PictureCount { markers, images } => write!(
                f,
                "The conversation shows {markers} pictures but {images} images were sent."
            ),
            Self::Comfy(msg) => f.write_str(msg),
            Self::Reply(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for RunError {}

impl From<ReplyError> for RunError {
    fn from(err: ReplyError) -> Self {
        Self::Reply(err)
    }
}

/// Run `conversation` on `model` in the ComfyUI on `port` and parse the reply.
///
/// `images` are the staged pictures (file names in ComfyUI's input folder) in the order of
/// the conversation's picture markers ([`Conversation::picture_handles`]). `on_tokens` gets
/// the tokens written so far and the most the answer may take, as ComfyUI reports them.
/// When the wait fails or is cancelled, the prompt is taken off ComfyUI.
///
/// # Errors
/// [`RunError::Cancelled`] when `cancel` was asked; [`RunError::PictureCount`] when `images`
/// does not match the markers; [`RunError::Comfy`] when ComfyUI lacks the nodes, refuses the
/// graph or the run fails; [`RunError::Reply`] when the answer can't be parsed.
pub(crate) fn run_conversation(
    port: u16,
    model: PromptToolsModelId,
    conversation: &Conversation,
    images: &[String],
    sampling: ChatSampling,
    cancel: &CancelToken,
    on_tokens: &mut dyn FnMut(u32, u32),
) -> Result<AgentReply, RunError> {
    let markers = conversation.picture_handles().len();
    if markers != images.len() {
        return Err(RunError::PictureCount {
            markers,
            images: images.len(),
        });
    }
    if cancel.stop_requested() {
        return Err(RunError::Cancelled);
    }
    let graph = build_chat_workflow(model, conversation, images, sampling);
    check_tool_nodes_loaded(port, &graph.workflow, "Chat").map_err(RunError::Comfy)?;

    let client_id = Uuid::new_v4().to_string();
    // Subscribe before /prompt so ComfyUI sends this prompt's progress here; without the
    // socket the wait polls `/history`.
    let socket = generate::connect_comfy_ws(port, &client_id)
        .inspect_err(|e| log::warn!("Chat: no live progress: {e}"))
        .ok();
    let prompt_id =
        generate::queue_prompt(port, &graph.workflow, &client_id).map_err(RunError::Comfy)?;
    let outputs = wait_for_text_or_cancel(
        socket,
        port,
        &prompt_id,
        TEXT_IDLE_TIMEOUT,
        cancel,
        on_tokens,
    )
    .map_err(|e| {
        if cancel.stop_requested() {
            RunError::Cancelled
        } else {
            RunError::Comfy(e)
        }
    })?;
    reply_from_outputs(&graph, &outputs, sampling.thinking)
}

/// The reply in a finished run's `outputs`: the answer and the reasoning from the nodes
/// `graph` wired for them. The text is read as ComfyUI's `/history` JSON holds it, which is
/// UTF-8, so curly quotes and other non-ASCII text arrive intact.
///
/// # Errors
/// [`RunError::Reply`] when the answer can't be parsed ([`parse_reply`]).
fn reply_from_outputs(
    graph: &ChatGraph,
    outputs: &TextOutputs,
    thinking: bool,
) -> Result<AgentReply, RunError> {
    let answer = outputs.node(graph.answer_node).unwrap_or("");
    let reasoning = outputs.node(graph.reasoning_node).unwrap_or("");
    Ok(parse_reply(answer, reasoning, thinking)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::agent::conversation::{Turn, UserPart};

    const OFF: ChatSampling = ChatSampling {
        thinking: false,
        max_length: 1024,
    };

    fn graph() -> ChatGraph {
        build_chat_workflow(
            PromptToolsModelId::Qwen4B,
            &Conversation::default(),
            &[],
            OFF,
        )
    }

    /// A finished run's `/history` entry, parsed from the raw UTF-8 bytes ComfyUI sends.
    fn outputs(answer: &str, reasoning: &str) -> TextOutputs {
        let graph = graph();
        let entry = serde_json::json!({
            "outputs": {
                graph.answer_node: { "text": [answer] },
                graph.reasoning_node: { "text": [reasoning] },
            }
        });
        let bytes = serde_json::to_vec(&entry).unwrap();
        TextOutputs::from_entry(&serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn the_answer_and_reasoning_come_from_their_nodes_as_utf8() {
        let text = include_str!("fixtures/recorded/t2_multiturn_on.txt");
        let reply =
            reply_from_outputs(&graph(), &outputs(text, "They told me earlier."), true).unwrap();
        assert_eq!(reply.text, text);
        assert!(reply.text.contains('’'));
        assert_eq!(reply.reasoning.as_deref(), Some("They told me earlier."));
    }

    #[test]
    fn a_call_comes_back_parsed() {
        let text = include_str!("fixtures/recorded/t3_call_on.txt");
        let reply = reply_from_outputs(&graph(), &outputs(text, "Edit img_1."), true).unwrap();
        let call = reply.call.unwrap();
        assert_eq!(call.name, "edit_image");
        assert_eq!(call.arg("image"), Some("img_1"));
    }

    #[test]
    fn an_empty_answer_after_thinking_is_out_of_room() {
        assert_eq!(
            reply_from_outputs(&graph(), &outputs("", "First the coat, then"), true),
            Err(RunError::Reply(ReplyError::OutOfRoom))
        );
        // A run that showed no text at all reads as empty too.
        assert_eq!(
            reply_from_outputs(&graph(), &TextOutputs::default(), true),
            Err(RunError::Reply(ReplyError::OutOfRoom))
        );
    }

    #[test]
    fn images_must_match_the_picture_markers_before_anything_runs() {
        let conversation = Conversation {
            turns: vec![Turn::User(vec![
                UserPart::Picture("img_1".into()),
                UserPart::Text("What is this?".into()),
            ])],
            ..Conversation::default()
        };
        // Port 1 has no ComfyUI: the count is checked first, so nothing is sent.
        let err = run_conversation(
            1,
            PromptToolsModelId::Qwen4B,
            &conversation,
            &[],
            OFF,
            &CancelToken::default(),
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(
            err,
            RunError::PictureCount {
                markers: 1,
                images: 0
            }
        );
    }

    #[test]
    fn a_cancelled_call_stops_before_it_reaches_comfyui() {
        let cancel = CancelToken::default();
        cancel.cancel();
        let err = run_conversation(
            1,
            PromptToolsModelId::Qwen4B,
            &Conversation::default(),
            &[],
            OFF,
            &cancel,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(err, RunError::Cancelled);
    }
}
