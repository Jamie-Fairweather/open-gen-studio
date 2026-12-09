//! `remove_background`: cut out a picture's main subject on a transparent background.
//!
//! Gallery pictures only: the job loads its source by Gallery id, so a picture the user
//! dropped into the chat gets [`super::args::GALLERY_ONLY`]. It runs on WeVisOne-VL, and
//! without it the result is [`super::ToolResult::NeedsModel`]: the chat shows an Install
//! card for it (#476).

use super::args::picture;
use super::{JobSpec, Stop, ToolContext, ToolHost, ToolStep};
use crate::chat::agent::handles::{PictureRef, PictureTool};
use crate::chat::choice::missing::{ModelPurpose, NeedsModel};

/// The plan for `remove_background` on picture `image`.
///
/// # Errors
/// [`Stop::Retry`] for an unknown handle. [`Stop::Result`] for a picture that isn't in the
/// Gallery, when WeVisOne-VL isn't installed (its Install card), or when the host can't
/// tell.
pub(crate) fn plan(
    image: &str,
    ctx: &ToolContext<'_>,
    host: &impl ToolHost,
) -> Result<ToolStep, Stop> {
    let source_id = gallery_id(picture(ctx.handles, image, PictureTool::RemoveBackground)?)?;
    if !host.segmentation_ready().map_err(Stop::message)? {
        return Err(Stop::needs(NeedsModel::segmentation(
            ModelPurpose::RemoveBackground,
        )));
    }
    Ok(ToolStep::Queue(vec![JobSpec::RemoveBackground {
        source_id,
    }]))
}

/// The Gallery id of `picture`, which the handle table has already let through for a
/// Gallery-only tool.
///
/// # Errors
/// [`super::args::GALLERY_ONLY`] for a chat input, should one ever get this far.
pub(crate) fn gallery_id(picture: &PictureRef) -> Result<String, Stop> {
    match picture {
        PictureRef::Gallery(id) => Ok(id.clone()),
        PictureRef::ChatAsset(_) => Err(Stop::message(super::args::GALLERY_ONLY)),
        PictureRef::Deleted(_) => Err(Stop::message(super::args::PICTURE_DELETED)),
    }
}
