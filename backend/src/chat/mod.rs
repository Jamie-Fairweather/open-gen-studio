//! Chat mode: a local agent that makes and changes pictures with the app's tools.

mod agent;
pub(crate) mod choice;
pub(crate) mod events;
pub(crate) mod job;
pub(crate) mod keep_untouched;
pub(crate) mod store;
mod tools;
pub(crate) mod turn;

/// The agent's reply types, for the job runner's tests.
#[cfg(test)]
pub(crate) use agent::parse::{AgentReply, ReplyError};
