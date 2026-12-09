//! `upscale`: make a picture bigger, and with `refine` re-detail it with Ultimate SD
//! Upscale.
//!
//! Gallery pictures only: the job loads its source by Gallery id, so a picture the user
//! dropped into the chat gets [`super::args::GALLERY_ONLY`]. The tool has no model or scale
//! argument: [`choose_upscaler`] picks an installed upscaler that suits the request (a plain
//! SR one for `refine`). When none does, the result is [`ToolResult::NeedsModel`]: the
//! chat shows an Install card for the one to install, and the model hears that it can't
//! install it itself. The size comes from the upscaler itself; a refine enlarges 2×, the
//! default.
//!
//! [`ToolResult::NeedsModel`]: super::ToolResult::NeedsModel

use super::args::picture;
use super::remove_background::gallery_id;
use super::{JobSpec, Stop, ToolContext, ToolHost, ToolStep};
use crate::chat::agent::handles::PictureTool;
use crate::chat::choice::upscaler::choose_upscaler;
use crate::upscale::UpscaleRequest;

/// The plan for `upscale` on picture `image`, re-detailing it when `refine`.
///
/// # Errors
/// [`Stop::Retry`] for an unknown handle. [`Stop::Result`] for a picture that isn't in the
/// Gallery, when no installed upscaler suits ([`super::ToolResult::NeedsModel`]), or when
/// the host can't read the catalog.
pub(crate) fn plan(
    image: &str,
    refine: bool,
    ctx: &ToolContext<'_>,
    host: &impl ToolHost,
) -> Result<ToolStep, Stop> {
    let source_id = gallery_id(picture(ctx.handles, image, PictureTool::Upscale)?)?;
    let upscalers = host.upscalers().map_err(Stop::message)?;
    let model_id = choose_upscaler(&upscalers, refine).map_err(Stop::needs)?;
    Ok(ToolStep::Queue(vec![JobSpec::Upscale {
        source_id,
        request: UpscaleRequest {
            model_id,
            usdu: refine,
            ..UpscaleRequest::default()
        },
    }]))
}
