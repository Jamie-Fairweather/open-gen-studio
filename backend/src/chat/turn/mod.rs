//! Chat turns: one user message, and everything the agent does about it until it answers.
//!
//! - [`machine`]: the turn as a pure state machine (spec #391, 4.2, 4.4 and 4.5). It
//!   decides what happens next: call the model, run a tool, queue an inpaint after its
//!   mask, or end the turn. It holds no app state, so its tests run with a fake model and
//!   fake jobs.
//!
//! The driver that runs the machine against the real queue is #410; the stop, pause and
//! library-move wiring is #413.

pub(crate) mod machine;

#[cfg(test)]
mod tests;
