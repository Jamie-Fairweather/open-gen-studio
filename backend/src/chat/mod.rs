//! Chat mode: a local agent that makes and changes pictures with the app's tools.

// Only the chat model job calls the agent until the chat turn loop lands (#409, #410).
#[allow(dead_code)]
mod agent;
// Only the chat tools decide with these, and nothing calls them until the turn loop lands
// (#410).
#[allow(dead_code)]
mod choice;
pub(crate) mod events;
pub(crate) mod job;
// Nothing outside tests runs the pass until chat Edit saves call it (#407).
#[allow(dead_code)]
mod keep_untouched;
pub(crate) mod store;
// Nothing outside tests plans or queues a tool call until the turn loop lands (#410).
#[allow(dead_code)]
mod tools;

/// The agent's reply types, for the job runner's tests.
#[cfg(test)]
pub(crate) use agent::parse::{AgentReply, ReplyError};
