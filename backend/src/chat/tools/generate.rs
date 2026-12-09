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
//!   Blueprint, which keep its default area on its grid and within its size limits and caps,
//!   at exactly that ratio wherever the grid allows (see [`super::aspect`]).
//! - A size (1920x1080, 1080p, 2048, largest; #463), with or without an aspect: the width
//!   and height [`choose_size`] gives, within the limits Image mode keeps for the Blueprint
//!   and its caps (#468: "largest" on RealVisXL is 1024 × 1024, not 4096 × 4096; see
//!   [`super::size`]). The spec keeps the [`SizeChoice`] so the tool result can say when the
//!   size was rounded, capped, won over the aspect or was upscaled.
//!
//! On a 1024 × 1024 Blueprint with a 16 px grid: 16:9 is 1280 × 720, 3:4 is 864 × 1152, and
//! 1920x1080 is 1920 × 1088.
//!
//! # Very large sizes (#468)
//!
//! A size over [`super::size::ASK_PIXELS`] (FLUX 3 Image Klein's 4K, Qwen Image 2.1 at its
//! top end) is slow to make at full size, so it is the user's choice. A call that names
//! neither way queues nothing: its result ([`ask_native_or_upscaled`]) has the model ask
//! one short question with two choices, native at full size, or half the size and then
//! upscaled, and says how to call again for each. A call that names one skips the
//! question:
//!
//! - `native`: made at full size, as asked.
//! - `upscale`: `size` is the finished size (#472). The picture is made smaller (half of
//!   it, [`choose_upscaled_size`]), then upscaled in the same job by the upscaler
//!   [`choose_upscaler`] picks, as Image mode's Refine does (`values.upscale`), and scaled
//!   to exactly `size` (the upscale's `target`), so a 4× upscaler lands on 4K, not 8K.
//!   With none installed, the result is [`ToolResult::NeedsModel`] and the chat shows the
//!   Install card (#466, #476). Without a `size`, it is made at the Blueprint's size and
//!   upscaled as far as the upscaler goes.
//!
//! When the thread's Blueprint isn't installed, or it has none and none is installed, the
//! result is [`ToolResult::NeedsModel`] for the Blueprint to install ([`thread_blueprint`]).
//!
//! [`ToolResult::NeedsModel`]: super::ToolResult::NeedsModel

use super::aspect::{size_for_aspect, Aspect};
use super::host::BlueprintSize;
use super::size::{choose_size, choose_upscaled_size, upscale_base, SizeChoice, SizeRequest};
use super::{thread_blueprint, GenerateSpec, JobSpec, Stop, ToolContext, ToolHost, ToolStep};
use crate::chat::choice::missing::ModelPurpose;
use crate::chat::choice::upscaler::choose_upscaler;
use crate::upscale::{UpscaleModelInfo, UpscaleRequest, UpscaleTarget};
use serde_json::json;
use std::collections::HashMap;

/// The shape and size a `generate_image` call asks for, and how to make a very large one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SizeWish {
    /// The aspect ratio; `None` keeps the Blueprint's own shape.
    pub(crate) aspect: Option<Aspect>,
    /// The size; `None` keeps the Blueprint's own size (at `aspect`, when given).
    pub(crate) size: Option<SizeRequest>,
    /// The user chose to make a very large size at full size.
    pub(crate) native: bool,
    /// Upscale the picture once it is made.
    pub(crate) upscale: bool,
}

/// The plan for `generate_image` with `prompt`, the shape and size of `wish`, and `count`.
///
/// # Errors
/// [`Stop::Result`] when no installed Blueprint can make it ([`thread_blueprint`]), the host
/// can't read what it needs, the size is very large and the call didn't say how to make it
/// (the question for the user), or it is to be upscaled and no upscaler is installed.
pub(crate) fn plan(
    prompt: &str,
    wish: SizeWish,
    count: u32,
    ctx: &ToolContext<'_>,
    host: &impl ToolHost,
) -> Result<ToolStep, Stop> {
    let blueprints = host.blueprints().map_err(Stop::message)?;
    let blueprint = thread_blueprint(
        ctx.settings,
        &blueprints,
        host.vram_gb(),
        ModelPurpose::Generate,
    )?;
    let mut values = HashMap::from([
        ("prompt".to_string(), json!(prompt)),
        ("seed".to_string(), json!(0)),
    ]);
    let default = || host.blueprint_size(&blueprint.id).map_err(Stop::message);
    let mut chosen = match wish.size {
        Some(asked) => Some(choose_size(asked, wish.aspect, default()?)),
        None => None,
    };
    if let Some(choice) = &chosen {
        if choice.needs_a_choice() && !wish.native && !wish.upscale {
            let upscalers = host.upscalers().map_err(Stop::message)?;
            return Err(Stop::message(ask_native_or_upscaled(
                choice,
                default()?,
                &upscalers,
            )));
        }
    }
    if wish.upscale {
        let upscalers = host.upscalers().map_err(Stop::message)?;
        let model_id = choose_upscaler(&upscalers, false).map_err(Stop::needs)?;
        // The size asked for is the finished one: made smaller, upscaled, then scaled to it.
        if let Some(asked) = wish.size {
            let scale = upscaler_scale(&upscalers, &model_id);
            chosen = Some(choose_upscaled_size(asked, wish.aspect, default()?, scale));
        }
        let target = chosen
            .and_then(|choice| choice.upscaled_to)
            .map(|(width, height)| UpscaleTarget { width, height });
        let request = UpscaleRequest {
            model_id,
            target,
            ..UpscaleRequest::default()
        };
        values.insert("upscale".into(), json!(request));
    }
    let picked = match (chosen, wish.aspect) {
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

/// How many times larger catalog upscaler `id` makes a picture, from `upscalers`; 2 when it
/// isn't listed (the smallest any upscaler enlarges by, so the base is never too small).
fn upscaler_scale(upscalers: &[UpscaleModelInfo], id: &str) -> u32 {
    upscalers
        .iter()
        .find(|m| m.id == id)
        .map_or(2, |m| m.scale.max(1))
}

/// What the model hears when `choice` is very large ([`SizeChoice::needs_a_choice`]) on a
/// Blueprint whose default is `size`, and the call didn't say how to make it: make nothing
/// yet, ask the user one short question with the two ways, and how to call again for each.
/// Both end at the same size. The quicker way is made at half the size on each side
/// ([`upscale_base`]), then upscaled by the upscaler [`choose_upscaler`] picks from
/// `upscalers` (or, with none installed, after the Install card the call then shows) and
/// scaled to exactly that size (#472).
pub(crate) fn ask_native_or_upscaled(
    choice: &SizeChoice,
    size: BlueprintSize,
    upscalers: &[UpscaleModelInfo],
) -> String {
    let (width, height) = (choice.width, choice.height);
    let (id, installed) = match choose_upscaler(upscalers, false) {
        Ok(id) => (id, None),
        Err(needs) => (needs.id.clone(), Some(needs)),
    };
    let (qw, qh) = upscale_base((width, height), upscaler_scale(upscalers, &id), size);
    let quicker = match installed {
        None => {
            let name = upscalers
                .iter()
                .find(|m| m.id == id)
                .map_or(id.as_str(), |m| m.name.as_str());
            format!("made at {qw}x{qh}, then upscaled with {name} to {width}x{height}")
        }
        Some(needs) => format!(
            "made at {qw}x{qh}, then upscaled to {width}x{height}. No upscaler is installed \
             yet, so this choice first shows them an Install card for {}",
            needs.name
        ),
    };
    format!(
        "Nothing was made yet. {width}x{height} is a very large picture, slow to make at full \
         size. Ask the user one short question with two choices, and make nothing until they \
         answer: native {width}x{height}, made at full size by the model, with the most \
         detail but slow; or {quicker}, which is quicker. Both end at {width}x{height}. When \
         they answer, call generate_image again with the same prompt and size \
         {width}x{height}: for native, native true; for the quicker one, upscale true."
    )
}
