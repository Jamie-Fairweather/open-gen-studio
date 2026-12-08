//! `generate_image`: new pictures from words, on the thread's Blueprint
//! ([`super::thread_blueprint`]).
//!
//! The job always gets `seed: 0`, so each picture gets its own random seed (the queue picks
//! them, `generate::plan_batch`), and the count the call gave: 1 unless the user asked for
//! more, at most [`super::schema::COUNT_MAX`]. The prompt runs as written: the host queues
//! with wildcards off, so braces are never expanded.
//!
//! # Aspect and size
//!
//! - Neither: the Blueprint's default size, as it is (no `width` or `height` is sent).
//! - An aspect (16:9, 3:4, …): the width and height [`size_for_aspect`] gives on the
//!   Blueprint, which keep its default area on Image mode's 16 px grid and within its size
//!   limits, at exactly that ratio wherever the grid allows (see [`super::aspect`]).
//! - A size (1920x1080, 1080p, 2048, largest; #463), with or without an aspect: the width
//!   and height [`choose_size`] gives, within the limits Image mode's size controls keep for
//!   the Blueprint (see [`super::size`]). The spec keeps the [`super::size::SizeChoice`] so
//!   the tool result can say when the size was rounded, capped or won over the aspect.
//!
//! On a 1024 × 1024 Blueprint: 16:9 is 1280 × 720, 3:4 is 864 × 1152, and 1920x1080 is
//! 1920 × 1088.

use super::aspect::{size_for_aspect, Aspect};
use super::size::{choose_size, SizeRequest};
use super::{thread_blueprint, GenerateSpec, JobSpec, Stop, ToolContext, ToolHost, ToolStep};
use serde_json::json;
use std::collections::HashMap;

/// The plan for `generate_image` with `prompt`, `aspect`, `size` and `count`.
///
/// # Errors
/// [`Stop::Result`] when no Blueprint can make it ([`thread_blueprint`]) or the host can't
/// read what it needs.
pub(crate) fn plan(
    prompt: &str,
    aspect: Option<Aspect>,
    size: Option<SizeRequest>,
    count: u32,
    ctx: &ToolContext<'_>,
    host: &impl ToolHost,
) -> Result<ToolStep, Stop> {
    let blueprints = host.blueprints().map_err(Stop::message)?;
    let blueprint = thread_blueprint(ctx.settings, &blueprints)?;
    let mut values = HashMap::from([
        ("prompt".to_string(), json!(prompt)),
        ("seed".to_string(), json!(0)),
    ]);
    let default = || host.blueprint_size(&blueprint.id).map_err(Stop::message);
    let chosen = match size {
        Some(asked) => Some(choose_size(asked, aspect, default()?)),
        None => None,
    };
    let picked = match (chosen, aspect) {
        (Some(choice), _) => Some((choice.width, choice.height)),
        (None, Some(aspect)) => Some(size_for_aspect(aspect, default()?)),
        (None, None) => None,
    };
    if let Some((width, height)) = picked {
        values.insert("width".into(), json!(width));
        values.insert("height".into(), json!(height));
    }
    Ok(ToolStep::Queue(vec![JobSpec::Generate(GenerateSpec {
        blueprint_id: blueprint.id.clone(),
        values: values.into(),
        count,
        keep_untouched: None,
        size: chosen.map(Box::new),
    })]))
}
