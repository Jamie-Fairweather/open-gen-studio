//! `inpaint`: repaint one named area of a picture.
//!
//! It takes two jobs that can't be queued at once: the mask only exists once the Select by
//! name job finishes (its `done` event carries `maskPath`). So the plan is a
//! [`ToolStep::QueueThen`]: first the Select by name job, then
//! [`FollowUp::InpaintAfterMask`], which the turn driver turns into the inpaint job with
//! [`InpaintAfterMask::job_spec`] once the mask is there. The pair counts as one tool call.
//!
//! The inpaint runs on the thread's Blueprint ([`thread_blueprint`]): every model family can
//! inpaint. Its strength is the job's `denoise`, 1 by default (settled item 12), and it
//! samples around the mask (`inpaintArea: "mask"`). Inpaint keeps the pixels outside the
//! mask inside its own graph, so "keep untouched areas" doesn't run.
//!
//! Select by name needs WeVisOne-VL; without it, or without the thread's Blueprint
//! installed, the result is [`super::ToolResult::NeedsModel`] and the chat shows an Install
//! card for it (#476).

use super::args::picture;
use super::{
    picture_source, thread_blueprint, FollowUp, GenerateSpec, JobSpec, Stop, ToolContext, ToolHost,
    ToolStep,
};
use crate::chat::agent::handles::PictureTool;
use crate::chat::choice::missing::{ModelPurpose, NeedsModel};
use crate::recipe::{Img2ImgRequest, InpaintArea, IMG2IMG_KEY};
use serde_json::json;
use std::collections::HashMap;

/// The inpaint to queue once the Select by name job has made its mask.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct InpaintAfterMask {
    /// The Blueprint to inpaint with.
    pub(crate) blueprint_id: String,
    /// What the area should show.
    pub(crate) prompt: String,
    /// The picture: a Gallery file or a chat input, the one the mask was made from.
    pub(crate) path: String,
    /// The picture's Gallery id, when it has one.
    pub(crate) source_id: Option<String>,
    /// How much of the area is redrawn.
    pub(crate) denoise: f64,
}

impl InpaintAfterMask {
    /// The inpaint job, with the mask Select by name saved at `mask_path`.
    pub(crate) fn job_spec(&self, mask_path: &str) -> JobSpec {
        let img2img = Img2ImgRequest {
            path: self.path.clone(),
            denoise: Some(self.denoise),
            source_id: self.source_id.clone(),
            mask_path: Some(mask_path.to_string()),
            outpaint: None,
            inpaint_area: Some(InpaintArea::Mask),
            edit: false,
        };
        let values = HashMap::from([
            ("prompt".to_string(), json!(self.prompt)),
            ("seed".to_string(), json!(0)),
            (IMG2IMG_KEY.to_string(), json!(img2img)),
        ]);
        JobSpec::Generate(GenerateSpec {
            blueprint_id: self.blueprint_id.clone(),
            values: values.into(),
            count: 1,
            keep_untouched: None,
            size: None,
        })
    }
}

/// The plan for `inpaint` on picture `image`: repaint `area` as `prompt` says, at
/// `strength`.
///
/// # Errors
/// [`Stop::Retry`] for an unknown handle. [`Stop::Result`] when WeVisOne-VL isn't installed,
/// no installed Blueprint can paint ([`thread_blueprint`]), the host can't read what it
/// needs, or the Gallery picture is gone.
pub(crate) fn plan(
    image: &str,
    area: &str,
    prompt: &str,
    strength: f64,
    ctx: &ToolContext<'_>,
    host: &impl ToolHost,
) -> Result<ToolStep, Stop> {
    let picture = picture(ctx.handles, image, PictureTool::Inpaint)?;
    if !host.segmentation_ready().map_err(Stop::message)? {
        return Err(Stop::needs(NeedsModel::segmentation(
            ModelPurpose::SelectArea,
        )));
    }
    let blueprints = host.blueprints().map_err(Stop::message)?;
    let blueprint = thread_blueprint(
        ctx.settings,
        &blueprints,
        host.vram_gb(),
        ModelPurpose::Inpaint,
    )?;
    let (path, source_id) = picture_source(picture, host)?;
    Ok(ToolStep::QueueThen {
        first: JobSpec::SelectMask {
            image_path: path.clone(),
            area: area.to_string(),
        },
        then: FollowUp::InpaintAfterMask(InpaintAfterMask {
            blueprint_id: blueprint.id.clone(),
            prompt: prompt.to_string(),
            path,
            source_id,
            denoise: strength,
        }),
    })
}
