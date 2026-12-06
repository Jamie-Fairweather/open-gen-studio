//! Chat's agent wire format: a conversation goes in, the reply text and at most one tool
//! call come out.
//!
//! It runs on ComfyUI's `TextGenerateV2` node in raw mode: we write the whole chat text in
//! Qwen3.5's own format, so the tokenizer skips its template, and read the answer back. The
//! format is the one the raw-mode gate test passed with (2026-12-06, ComfyUI v0.46.0,
//! Qwen3.5 9B int8); `fixtures/` holds that run's real answers.
//!
//! - [`context`]: one chat branch as a conversation within the token budget, with our
//!   system text.
//! - [`conversation`]: the turns, tools and pictures of one conversation.
//! - [`render`]: the conversation as the exact text the model reads.
//! - [`parse`]: the model's answer as text plus one tool call.
//! - [`graph`]: the ComfyUI graph that runs it.
//! - [`handles`]: the `img_1`, `img_2`, … names the model uses for pictures.
//! - [`run`]: one call, from conversation to reply.
//!
//! Nothing here needs the Tauri app: [`run::run_conversation`] takes ComfyUI's port.

pub(crate) mod context;
pub(crate) mod conversation;
pub(crate) mod graph;
pub(crate) mod handles;
pub(crate) mod parse;
pub(crate) mod render;
pub(crate) mod run;
