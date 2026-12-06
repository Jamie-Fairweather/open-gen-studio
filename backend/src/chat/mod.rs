//! Chat mode: a local agent that makes and changes pictures with the app's tools.

// Nothing outside tests calls the agent until the chat turn loop lands (#409, #410).
#[allow(dead_code)]
mod agent;
// Nothing outside tests decides with these until the chat tools land (#405).
#[allow(dead_code)]
mod choice;
// Nothing outside tests runs the pass until chat Edit saves call it (#407).
#[allow(dead_code)]
mod keep_untouched;
pub(crate) mod store;
