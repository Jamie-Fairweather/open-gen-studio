//! `generate_image`: new pictures from words, on the thread's Blueprint
//! ([`super::thread_blueprint`]).
//!
//! The job always gets `seed: 0`, so each picture gets its own random seed (the queue picks
//! them, `generate::plan_batch`), and the count the call gave: 1 unless the user asked for
//! more, at most [`super::schema::COUNT_MAX`]. The prompt runs as written: the host queues
//! with wildcards off, so braces are never expanded.
//!
//! # Aspect to size
//!
//! - No aspect: the Blueprint's default size, as it is (no `width` or `height` is sent).
//! - An aspect (16:9, 3:4, …): the width and height [`size_for_aspect`] gives on the
//!   Blueprint, which keep its default area on Image mode's 16 px grid and within its size
//!   limits, at exactly that ratio wherever the grid allows (see [`super::aspect`]).
//!
//! On a 1024 × 1024 Blueprint: 16:9 is 1280 × 720, 3:4 is 864 × 1152.

use super::aspect::{size_for_aspect, Aspect};
use super::{thread_blueprint, GenerateSpec, JobSpec, Stop, ToolContext, ToolHost, ToolStep};
use serde_json::json;
use std::collections::HashMap;

/// The plan for `generate_image` with `prompt`, `aspect` and `count`.
///
/// # Errors
/// [`Stop::Result`] when no Blueprint can make it ([`thread_blueprint`]) or the host can't
/// read what it needs.
pub(crate) fn plan(
    prompt: &str,
    aspect: Option<Aspect>,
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
    if let Some(aspect) = aspect {
        let size = host.blueprint_size(&blueprint.id).map_err(Stop::message)?;
        let (width, height) = size_for_aspect(aspect, size);
        values.insert("width".into(), json!(width));
        values.insert("height".into(), json!(height));
    }
    Ok(ToolStep::Queue(vec![JobSpec::Generate(GenerateSpec {
        blueprint_id: blueprint.id.clone(),
        values: values.into(),
        count,
        keep_untouched: None,
    })]))
}
