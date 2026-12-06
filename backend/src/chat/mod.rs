//! Chat mode: a local agent that makes and changes pictures with the app's tools.

// Nothing outside tests calls the agent until the chat turn loop lands (#409, #410).
#[allow(dead_code)]
mod agent;
