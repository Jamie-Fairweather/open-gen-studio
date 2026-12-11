//! Chat's five v1 agent tools (spec #391, section 5): a parsed tool call becomes queued jobs
//! or a plain tool result. There is no turn loop here: the turn driver
//! ([`crate::chat::turn::driver`]) runs it.
//!
//! 1. [`plan`] checks the call's arguments ([`args`]), resolves its picture handle through
//!    the thread's [`HandleTable`], asks the [`ToolHost`] what is installed, and says what to
//!    do as a [`ToolStep`]: jobs to queue, a job to queue and a follow-up for when it
//!    finishes, or a plain [`ToolResult`]. A bad call is an error string the loop sends back
//!    to the model for its one retry.
//! 2. [`queue`] queues the step's first jobs through the host, so a safety block or another
//!    refusal comes back as a result.
//!
//! The tools:
//! - [`generate`]: `generate_image`, on the thread's Blueprint, at the aspect ratio
//!   ([`aspect`]) and the size ([`size`]) asked for;
//! - [`edit`]: `edit_image`, on the Blueprint [`choose_edit_blueprint`] picks, with "keep
//!   untouched areas";
//! - [`inpaint`]: `inpaint`, a Select by name job, then an inpaint once the mask exists;
//! - [`remove_background`]: `remove_background`, Gallery pictures only;
//! - [`upscale`]: `upscale`, Gallery pictures only, on the upscaler [`choose_upscaler`]
//!   picks.
//!
//! When the model a tool needs isn't installed (WeVisOne-VL, an upscaler, a Blueprint that
//! can edit, the thread's Blueprint), its result is [`ToolResult::NeedsModel`] and the chat
//! shows an Install card for it (#476): the agent never installs anything itself.
//!
//! [`schema`] holds the tools' JSON Schemas for the system prompt, and [`host`] the
//! [`ToolHost`] trait with the app's version of it; the tests use a fake.
//!
//! # Safety blocks
//!
//! A refusal from the prompt filter or the image check ends the turn (spec section 9), so it
//! has to be told apart from any other refusal. [`is_safety_block`] compares the error with
//! [`PROMPT_REFUSED`] and [`IMAGE_BLOCKED`] only: never with words in the message.
//!
//! [`choose_edit_blueprint`]: crate::chat::choice::blueprint::choose_edit_blueprint
//! [`choose_upscaler`]: crate::chat::choice::upscaler::choose_upscaler

pub(crate) mod args;
pub(crate) mod aspect;
pub(crate) mod edit;
pub(crate) mod generate;
pub(crate) mod host;
pub(crate) mod inpaint;
pub(crate) mod remove_background;
pub(crate) mod schema;
pub(crate) mod size;
pub(crate) mod upscale;

use crate::blueprints::Blueprint;
use crate::chat::agent::conversation::ToolCall;
use crate::chat::agent::handles::{HandleTable, PictureRef};
use crate::chat::choice::blueprint::recommend_blueprint;
use crate::chat::choice::blueprint::Terms;
use crate::chat::choice::edit::is_installed;
use crate::chat::choice::missing::{ModelPurpose, NeedsModel};
use crate::chat::keep_untouched::KeepUntouchedParams;
use crate::chat::store::ChatThreadSettings;
use crate::media::MediaCategory;
use crate::safety::image_check::IMAGE_BLOCKED;
use crate::safety::prompt_filter::PROMPT_REFUSED;
use crate::upscale::UpscaleRequest;
use args::ToolArgs;
use host::ToolHost;

/// What `generate_image` and `inpaint` say when the thread has no Blueprint, none is
/// installed to fall back on, and the Catalog lists none to install.
pub(crate) const NO_IMAGE_BLUEPRINT: &str =
    "No image Blueprint is installed. Install one from the Catalog, such as Flux.2 [klein] 4B.";

/// Where the user changes the chat's Blueprint (#494, #496): the Blueprint button in the
/// composer, in plain words for a message the user reads.
pub(crate) const PICK_IN_PICKER: &str =
    "Pick another Blueprint with the Blueprint button next to Thinking, under the message box.";

/// What a tool call does, from [`plan`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToolStep {
    /// Queue these jobs, in order. Every v1 tool but `inpaint` gives exactly one: a
    /// `generate_image` batch is one [`JobSpec::Generate`], queued whole or not at all.
    Queue(Vec<JobSpec>),
    /// Queue `first`; once it finishes, queue `then` with what it made. The pair counts as
    /// one tool call.
    QueueThen {
        /// The job to queue now.
        first: JobSpec,
        /// What to queue when `first` is done (the turn driver queues it).
        then: FollowUp,
    },
    /// Queue nothing: pass this result on.
    Result(ToolResult),
}

/// One job to queue (or, for [`JobSpec::Generate`], one batch).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum JobSpec {
    /// A Generate batch: a new picture, an Edit or an inpaint.
    Generate(GenerateSpec),
    /// A Select by name job: mask what `area` names in the picture at `image_path`.
    SelectMask {
        /// The picture: a Gallery file or a chat input.
        image_path: String,
        /// What to select, in a few words.
        area: String,
    },
    /// A Remove background job on Gallery picture `source_id`.
    RemoveBackground {
        /// The Gallery item's id.
        source_id: String,
    },
    /// An Upscale job on Gallery picture `source_id`.
    Upscale {
        /// The Gallery item's id.
        source_id: String,
        /// The upscaler and whether to refine.
        request: UpscaleRequest,
    },
}

/// A Generate batch, as [`crate::generate::QueueGenerate`] takes it. The chat ref, the
/// user's own words and `wildcards: false` are the host's to add.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GenerateSpec {
    /// The Blueprint to run.
    pub(crate) blueprint_id: String,
    /// The control values: the prompt, `seed: 0`, and the size or the `img2img` request.
    pub(crate) values: crate::JsonMap,
    /// How many pictures, 1 to [`schema::COUNT_MAX`].
    pub(crate) count: u32,
    /// "Keep untouched areas" for an Edit, from the thread's setting; `None` for anything
    /// else. It rides on the job's params next to `blueprintId`, never in `values` (#407).
    pub(crate) keep_untouched: Option<KeepUntouchedParams>,
    /// The size a `generate_image` call asked for and what it became, for the tool result;
    /// `None` when it asked for none. The queue never reads it: `width` and `height` in
    /// `values` carry the size.
    pub(crate) size: Option<Box<size::SizeChoice>>,
}

/// What to queue when the first job of a [`ToolStep::QueueThen`] finishes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FollowUp {
    /// Inpaint the area the Select by name job found.
    InpaintAfterMask(inpaint::InpaintAfterMask),
}

/// A tool's answer when it queued nothing, or its jobs were refused.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToolResult {
    /// A plain message to pass on: nothing installed can do it, the picture isn't in the
    /// Gallery, or the queue refused the job for a reason other than safety.
    Message(String),
    /// The only Blueprints that can edit have stricter licence terms than the thread's: ask
    /// the user before switching `from` → `to` (Blueprint ids).
    NeedsConfirmation {
        /// The thread's Blueprint.
        from: String,
        /// The Blueprint the Edit would run on.
        to: String,
        /// The thread's Blueprint's terms.
        from_terms: Terms,
        /// The stricter terms of `to`.
        to_terms: Terms,
    },
    /// The model the call needs isn't installed: the chat shows an Install card for it, and
    /// the model hears why ([`NeedsModel::message`]), so it can tell the user in a line.
    NeedsModel(NeedsModel),
    /// A safety check refused it ([`is_safety_block`]): the turn ends, and nothing else is
    /// queued on any Blueprint.
    Blocked {
        /// The check's own words ([`PROMPT_REFUSED`] or [`IMAGE_BLOCKED`]).
        reason: String,
    },
}

/// What [`queue`] did with a step.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Queued {
    /// The jobs were queued; their ids, in order.
    Jobs(Vec<String>),
    /// The first job was queued; queue `then` when job `job_id` finishes.
    JobThen {
        /// The queued job's id.
        job_id: String,
        /// What to queue when it is done.
        then: FollowUp,
    },
    /// Nothing more was queued: pass this result on.
    Result(ToolResult),
}

/// What the tools need to know about the thread.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ToolContext<'a> {
    /// The thread's picture handles.
    pub(crate) handles: &'a HandleTable,
    /// The thread's Blueprint and its "keep untouched areas" setting.
    pub(crate) settings: &'a ChatThreadSettings,
    /// The Blueprint the user said yes to after a [`ToolResult::NeedsConfirmation`]: the
    /// message that answered it carries its id. An Edit that would ask about switching to
    /// exactly this Blueprint runs on it instead.
    pub(crate) approved_blueprint_id: Option<&'a str>,
}

/// Why a tool's plan stopped early.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Stop {
    /// The call is wrong: send this back to the model for its retry.
    Retry(String),
    /// The call is fine but nothing can be queued: pass this result on.
    Result(ToolResult),
}

impl Stop {
    /// A plain message to pass on, such as a lookup the host couldn't make.
    pub(crate) fn message(msg: impl Into<String>) -> Self {
        Self::Result(ToolResult::Message(msg.into()))
    }

    /// The model the call needs isn't installed: the chat offers `needs` to install.
    pub(crate) fn needs(needs: NeedsModel) -> Self {
        Self::Result(ToolResult::NeedsModel(needs))
    }
}

/// What to do for `call` in a thread described by `ctx`.
///
/// # Errors
/// A short message for the model's one retry: an unknown tool, a missing argument, a value
/// that doesn't convert ([`args::check`]), or a picture handle the thread doesn't have.
pub(crate) fn plan(
    call: &ToolCall,
    ctx: &ToolContext<'_>,
    host: &impl ToolHost,
) -> Result<ToolStep, String> {
    let planned = match args::check(call)? {
        ToolArgs::Generate {
            prompt,
            aspect,
            size,
            count,
            native,
            upscale,
        } => {
            let wish = generate::SizeWish {
                aspect,
                size,
                native,
                upscale,
            };
            generate::plan(&prompt, wish, count, ctx, host)
        }
        ToolArgs::Edit { image, instruction } => edit::plan(&image, &instruction, ctx, host),
        ToolArgs::Inpaint {
            image,
            area,
            prompt,
            strength,
        } => inpaint::plan(&image, &area, &prompt, strength, ctx, host),
        ToolArgs::RemoveBackground { image } => remove_background::plan(&image, ctx, host),
        ToolArgs::Upscale { image, refine } => upscale::plan(&image, refine, ctx, host),
    };
    match planned {
        Ok(step) => Ok(step),
        Err(Stop::Retry(msg)) => Err(msg),
        Err(Stop::Result(result)) => Ok(ToolStep::Result(result)),
    }
}

/// Queue `step`'s jobs through `host`: all of [`ToolStep::Queue`], or the first job of
/// [`ToolStep::QueueThen`]. A refusal stops there and comes back as a result: a safety block
/// as [`ToolResult::Blocked`], anything else as a plain message.
pub(crate) fn queue(step: ToolStep, host: &impl ToolHost) -> Queued {
    match step {
        ToolStep::Result(result) => Queued::Result(result),
        ToolStep::Queue(specs) => {
            let mut ids = Vec::new();
            for spec in &specs {
                match queue_one(spec, host) {
                    Ok(queued) => ids.extend(queued),
                    Err(result) => return Queued::Result(result),
                }
            }
            Queued::Jobs(ids)
        }
        ToolStep::QueueThen { first, then } => match queue_one(&first, host) {
            Ok(ids) => match ids.into_iter().next() {
                Some(job_id) => Queued::JobThen { job_id, then },
                None => Queued::Result(ToolResult::Message("Nothing was queued.".into())),
            },
            Err(result) => Queued::Result(result),
        },
    }
}

/// Queue one spec; its job ids, or the refusal as a result.
fn queue_one(spec: &JobSpec, host: &impl ToolHost) -> Result<Vec<String>, ToolResult> {
    let queued = match spec {
        JobSpec::Generate(spec) => host.queue_generate(spec),
        JobSpec::SelectMask { image_path, area } => {
            host.queue_select_mask(image_path, area).map(|id| vec![id])
        }
        JobSpec::RemoveBackground { source_id } => {
            host.queue_remove_background(source_id).map(|id| vec![id])
        }
        JobSpec::Upscale { source_id, request } => {
            host.queue_upscale(source_id, request).map(|id| vec![id])
        }
    };
    queued.map_err(refusal)
}

/// A queue refusal `err` as a tool result.
fn refusal(err: String) -> ToolResult {
    if is_safety_block(&err) {
        ToolResult::Blocked { reason: err }
    } else {
        ToolResult::Message(err)
    }
}

/// True when `err` is a safety check's refusal: exactly [`PROMPT_REFUSED`] (the prompt
/// filter, from `check_before_queue` at queue time) or [`IMAGE_BLOCKED`] (the image check,
/// on a job that ran). Never matched on words: a message that only mentions safety is not a
/// block.
pub(crate) fn is_safety_block(err: &str) -> bool {
    err == PROMPT_REFUSED || err == IMAGE_BLOCKED
}

/// The Blueprint a new picture or an inpaint (`purpose`) runs on: the thread's own, else
/// the first installed image Blueprint of `blueprints`.
///
/// # Errors
/// - The thread's Blueprint isn't installed: [`ToolResult::NeedsModel`] for it, so the chat
///   offers to install it again.
/// - The thread has none and no image Blueprint is installed: [`ToolResult::NeedsModel`] for
///   the one [`recommend_blueprint`] picks on a card with `vram_gb`, or
///   [`NO_IMAGE_BLUEPRINT`] when the Catalog lists none.
/// - A plain message when the thread's Blueprint is gone from the Catalog, or makes
///   something other than pictures.
pub(crate) fn thread_blueprint<'a>(
    settings: &ChatThreadSettings,
    blueprints: &'a [Blueprint],
    vram_gb: Option<f64>,
    purpose: ModelPurpose,
) -> Result<&'a Blueprint, Stop> {
    let usable = |bp: &Blueprint| bp.category == MediaCategory::Image && is_installed(bp);
    match settings.blueprint_id.as_deref() {
        Some(id) => {
            let Some(bp) = blueprints.iter().find(|bp| bp.id == id) else {
                return Err(Stop::message(format!(
                    "This chat's Blueprint is no longer in the Catalog. {PICK_IN_PICKER}"
                )));
            };
            if bp.category != MediaCategory::Image {
                return Err(Stop::message(format!(
                    "{} doesn't make pictures. {PICK_IN_PICKER}",
                    bp.name
                )));
            }
            if !is_installed(bp) {
                return Err(Stop::needs(NeedsModel::blueprint(bp, purpose)));
            }
            Ok(bp)
        }
        None => blueprints.iter().find(|bp| usable(bp)).ok_or_else(|| {
            match recommend_blueprint(None, blueprints, vram_gb, false) {
                Some(bp) => Stop::needs(NeedsModel::blueprint(bp, purpose)),
                None => Stop::message(NO_IMAGE_BLUEPRINT),
            }
        }),
    }
}

/// The picture behind a handle as a Generate job reads it: its file path, and its Gallery
/// id when it has one.
///
/// # Errors
/// A plain message when the host can't find the Gallery item any more.
pub(crate) fn picture_source(
    picture: &PictureRef,
    host: &impl ToolHost,
) -> Result<(String, Option<String>), Stop> {
    match picture {
        PictureRef::Gallery(id) => {
            let path = host.gallery_path(id).map_err(Stop::message)?;
            Ok((path, Some(id.clone())))
        }
        PictureRef::ChatAsset(path) => Ok((path.to_string_lossy().into_owned(), None)),
        PictureRef::Deleted(_) => Err(Stop::message(args::PICTURE_DELETED)),
    }
}

#[cfg(test)]
pub(crate) mod tests;
