//! Chat turns: one user message, and everything the agent does about it until it answers.
//!
//! - [`machine`]: the turn as a pure state machine (spec #391, 4.2, 4.4 and 4.5). It
//!   decides what happens next: call the model, run a tool, queue an inpaint after its
//!   mask, or end the turn. It holds no app state, so its tests run with a fake model and
//!   fake jobs.
//! - [`driver`]: runs the machine against the real queue, driven by job endings, and
//!   writes the message as the turn goes.
//! - [`start`]: send, retry and edit write the messages a turn needs and start it.
//! - [`history`]: a branch as the agent reads it: turns, picture handles and files.
//! - [`parts`]: what a message's turn did (`parts_json`).
//! - [`recover`]: at launch, marks the turns the app closed during as interrupted and
//!   cancels their leftover jobs.
//!
//! Stop, pause and library moves reach a running turn through the driver.

pub(crate) mod driver;
pub(crate) mod history;
pub(crate) mod machine;
pub(crate) mod parts;
pub(crate) mod recover;
pub(crate) mod start;

#[cfg(test)]
mod driver_tests;
#[cfg(test)]
mod tests;
