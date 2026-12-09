//! `edit_image`: change a picture as told, then run "keep untouched areas" (spec section 7).
//!
//! The Edit runs on the Blueprint [`choose_edit_blueprint`] picks: the thread's own when it
//! can edit, else one whose licence terms are no stricter. Its answers become:
//! - [`Choice::Use`]: one Generate job with `img2img: {path, sourceId, edit: true}` and the
//!   user's instruction as the prompt;
//! - [`Choice::NeedsConfirmation`]: [`ToolResult::NeedsConfirmation`], so the user is asked
//!   before their picture moves onto stricter terms. Once they said yes, the message that
//!   answered carries that Blueprint ([`ToolContext::approved_blueprint_id`]) and the Edit
//!   runs on it;
//! - [`Choice::Install`]: none installed can edit, so [`ToolResult::NeedsModel`] for the one
//!   to install, and the chat shows an Install card for it (#476). The Catalog's install
//!   asks for a Hugging Face token or a licence acceptance first when the Blueprint needs
//!   one. The agent never falls back to Vary;
//! - [`Choice::NoneInstalled`]: the Catalog lists none that can edit either, so its plain
//!   message ([`NO_EDIT_BLUEPRINT`]).
//!
//! The job's spec carries "keep untouched areas" with the thread's setting
//! ([`KeepUntouchedParams::on`]), and the host passes it to the queue
//! ([`super::host::queue_request`]).
//!
//! [`NO_EDIT_BLUEPRINT`]: crate::chat::choice::blueprint::NO_EDIT_BLUEPRINT

use super::args::picture;
use super::ToolStep;
use super::{picture_source, GenerateSpec, JobSpec, Stop, ToolContext, ToolHost, ToolResult};
use crate::chat::agent::handles::PictureTool;
use crate::chat::choice::blueprint::{choose_edit_blueprint, Choice};
use crate::chat::keep_untouched::KeepUntouchedParams;
use crate::recipe::{Img2ImgRequest, IMG2IMG_KEY};
use serde_json::json;
use std::collections::HashMap;

/// The plan for `edit_image` on picture `image` with `instruction`.
///
/// # Errors
/// [`Stop::Retry`] for an unknown handle. [`Stop::Result`] when no installed Blueprint can
/// edit, the host can't read what it needs or the Gallery picture is gone.
pub(crate) fn plan(
    image: &str,
    instruction: &str,
    ctx: &ToolContext<'_>,
    host: &impl ToolHost,
) -> Result<ToolStep, Stop> {
    let picture = picture(ctx.handles, image, PictureTool::EditImage)?;
    let blueprints = host.blueprints().map_err(Stop::message)?;
    let current = ctx
        .settings
        .blueprint_id
        .as_deref()
        .and_then(|id| blueprints.iter().find(|bp| bp.id == id));
    let blueprint_id = match choose_edit_blueprint(current, &blueprints, host.vram_gb()) {
        Choice::Use(id) => id,
        Choice::NeedsConfirmation { to, .. } if ctx.approved_blueprint_id == Some(to.as_str()) => {
            to
        }
        Choice::NeedsConfirmation {
            from,
            to,
            from_terms,
            to_terms,
        } => {
            return Err(Stop::Result(ToolResult::NeedsConfirmation {
                from,
                to,
                from_terms,
                to_terms,
            }))
        }
        Choice::Install(needs) => return Err(Stop::needs(needs)),
        Choice::NoneInstalled(msg) => return Err(Stop::message(msg)),
    };
    let (path, source_id) = picture_source(picture, host)?;
    let img2img = Img2ImgRequest {
        path,
        denoise: None,
        source_id,
        mask_path: None,
        outpaint: None,
        inpaint_area: None,
        edit: true,
    };
    let values = HashMap::from([
        ("prompt".to_string(), json!(instruction)),
        ("seed".to_string(), json!(0)),
        (IMG2IMG_KEY.to_string(), json!(img2img)),
    ]);
    Ok(ToolStep::Queue(vec![JobSpec::Generate(GenerateSpec {
        blueprint_id,
        values: values.into(),
        count: 1,
        size: None,
        keep_untouched: Some(KeepUntouchedParams {
            on: ctx.settings.keep_untouched,
            ..KeepUntouchedParams::default()
        }),
    })]))
}
