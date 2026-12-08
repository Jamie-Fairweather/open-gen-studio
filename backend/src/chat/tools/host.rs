//! What the tools need from the app: lookups of what is installed, and the four queue
//! functions. [`ToolHost`] is a trait so the tests run every tool against a fake;
//! [`AppToolHost`] is the app's version.

use super::aspect::SizeLimits;
use super::GenerateSpec;
use crate::blueprints::Blueprint;
use crate::commands::AppState;
use crate::generate::{
    queue_generate, queue_remove_background_for_chat, queue_select_mask_for_chat,
    queue_upscale_for_chat, QueueGenerate,
};
use crate::ipc::ChatJobRef;
use crate::model_assets::InstalledModels;
use crate::recipe::{value_i64, SizeCaps};
use crate::upscale::{UpscaleModelInfo, UpscaleRequest};
use tauri::{AppHandle, Manager};

/// Bytes in a GB, as the app's VRAM figures count them.
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// What a Gallery lookup says when the item is gone.
const GALLERY_ITEM_GONE: &str = "That picture is no longer in your Gallery.";

/// A Blueprint's default picture size, whose area `generate_image`'s aspect ratios keep,
/// the limits of its size controls ([`super::aspect::size_for_aspect`]), and the largest
/// new picture it makes well.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BlueprintSize {
    /// Default width, in pixels.
    pub(crate) width: u32,
    /// Default height, in pixels.
    pub(crate) height: u32,
    /// The smallest and largest width and height its size controls take.
    pub(crate) limits: SizeLimits,
    /// The largest new picture it makes well, and its grid (#468): the detail's
    /// `size_caps`.
    pub(crate) caps: SizeCaps,
}

/// What the tools ask of the app.
pub(crate) trait ToolHost {
    /// Every Blueprint the app lists (installed or not), in list order.
    ///
    /// # Errors
    /// When the list can't be read.
    fn blueprints(&self) -> Result<Vec<Blueprint>, String>;

    /// The default size of Blueprint `blueprint_id`.
    ///
    /// # Errors
    /// When the Blueprint can't be read.
    fn blueprint_size(&self, blueprint_id: &str) -> Result<BlueprintSize, String>;

    /// The GPU's memory in GB; `None` when unknown.
    fn vram_gb(&self) -> Option<f64>;

    /// The upscale catalog, with what is installed.
    ///
    /// # Errors
    /// When what is installed can't be read.
    fn upscalers(&self) -> Result<Vec<UpscaleModelInfo>, String>;

    /// True when WeVisOne-VL, the model Select by name and Remove background run on
    /// ([`crate::control_models::segmentation_entry`]), is installed.
    ///
    /// # Errors
    /// When what is installed can't be read.
    fn segmentation_ready(&self) -> Result<bool, String>;

    /// The file of Gallery item `id`.
    ///
    /// # Errors
    /// When the item is gone or the Gallery can't be read.
    fn gallery_path(&self, id: &str) -> Result<String, String>;

    /// Queue a Generate batch; the jobs' ids, in batch order.
    ///
    /// # Errors
    /// The queue's refusal, such as [`crate::safety::prompt_filter::PROMPT_REFUSED`].
    fn queue_generate(&self, spec: &GenerateSpec) -> Result<Vec<String>, String>;

    /// Queue a Select by name job for `area` in the picture at `image_path`; its id.
    ///
    /// # Errors
    /// The queue's refusal.
    fn queue_select_mask(&self, image_path: &str, area: &str) -> Result<String, String>;

    /// Queue an Upscale job for Gallery item `source_id`; its id.
    ///
    /// # Errors
    /// The queue's refusal.
    fn queue_upscale(&self, source_id: &str, request: &UpscaleRequest) -> Result<String, String>;

    /// Queue a Remove background job for Gallery item `source_id`; its id.
    ///
    /// # Errors
    /// The queue's refusal.
    fn queue_remove_background(&self, source_id: &str) -> Result<String, String>;
}

/// The app's [`ToolHost`] for one turn: every job it queues carries the turn's chat message
/// and the user's own words, and goes next in line ahead of waiting Image-mode work.
pub(crate) struct AppToolHost<'a> {
    /// The app.
    app: &'a AppHandle,
    /// The thread and the assistant message whose turn queues the jobs.
    chat: ChatJobRef,
    /// What the user wrote, kept with each job as its `instruction`.
    instruction: Option<String>,
}

impl<'a> AppToolHost<'a> {
    /// A host whose jobs carry `chat` and the user's words `instruction`.
    pub(crate) fn new(app: &'a AppHandle, chat: ChatJobRef, instruction: Option<String>) -> Self {
        Self {
            app,
            chat,
            instruction,
        }
    }
}

/// The Generate request for `spec`, queued by the turn of chat message `chat` for the
/// user's words `instruction`: the prompt runs as written (no wildcards, since the model
/// may write braces), and an Edit's "keep untouched areas" settings ride along from the
/// thread (#407 keeps them on each job's params).
pub(crate) fn queue_request(
    spec: &GenerateSpec,
    chat: &ChatJobRef,
    instruction: Option<&str>,
) -> QueueGenerate {
    QueueGenerate {
        blueprint_id: spec.blueprint_id.clone(),
        values: spec.values.clone(),
        count: spec.count,
        wildcards: false,
        chat: Some(chat.clone()),
        instruction: instruction.map(str::to_string),
        keep_untouched: spec.keep_untouched.clone(),
    }
}

impl ToolHost for AppToolHost<'_> {
    fn blueprints(&self) -> Result<Vec<Blueprint>, String> {
        crate::blueprints::list_blueprints(self.app, false)
    }

    fn blueprint_size(&self, blueprint_id: &str) -> Result<BlueprintSize, String> {
        let detail = crate::blueprints::get_detail(self.app, blueprint_id)?;
        let control = |id: &str| detail.controls.iter().find(|control| control.id == id);
        // The size controls' defaults: the manifest's, else the arch's native size.
        let side = |id: &str| {
            control(id)
                .and_then(|control| control.default.as_ref())
                .and_then(value_i64)
                .and_then(|side| u32::try_from(side).ok())
                .filter(|side| *side > 0)
        };
        // Their limits, as Image mode reads them (`sizeLimitsOf`). Sizes stay on the
        // Blueprint's own grid (`size_caps.step`), not the controls' 8 px step: that is
        // ComfyUI's floor for every arch, finer than the 16 px patches most of them work in.
        let min = |id: &str| {
            control(id)
                .and_then(|c| c.min)
                .map(|v| v.max(0.0).ceil() as u32)
        };
        let max = |id: &str| {
            control(id)
                .and_then(|c| c.max)
                .map(|v| v.max(0.0).floor() as u32)
        };
        match (side("width"), side("height")) {
            (Some(width), Some(height)) => Ok(BlueprintSize {
                width,
                height,
                limits: SizeLimits {
                    min_width: min("width"),
                    max_width: max("width"),
                    min_height: min("height"),
                    max_height: max("height"),
                },
                caps: detail.size_caps,
            }),
            _ => Err(format!("{} has no picture size.", detail.name)),
        }
    }

    fn vram_gb(&self) -> Option<f64> {
        crate::gpu::vram_bytes(&crate::gpu::detect_gpus()).map(|bytes| bytes as f64 / GIB)
    }

    fn upscalers(&self) -> Result<Vec<UpscaleModelInfo>, String> {
        crate::upscale::list_upscalers(self.app)
    }

    fn segmentation_ready(&self) -> Result<bool, String> {
        Ok(crate::control_models::entry_ready(
            &InstalledModels::load(self.app)?,
            crate::control_models::segmentation_entry(),
        ))
    }

    fn gallery_path(&self, id: &str) -> Result<String, String> {
        let state = self.app.state::<AppState>();
        let item = state
            .db
            .lock()
            .map_err(|e| e.to_string())?
            .get_gallery_item(id)?;
        item.map(|item| item.path)
            .ok_or_else(|| GALLERY_ITEM_GONE.to_string())
    }

    fn queue_generate(&self, spec: &GenerateSpec) -> Result<Vec<String>, String> {
        let jobs = queue_generate(
            self.app,
            queue_request(spec, &self.chat, self.instruction.as_deref()),
        )?;
        Ok(jobs.into_iter().map(|job| job.id).collect())
    }

    fn queue_select_mask(&self, image_path: &str, area: &str) -> Result<String, String> {
        queue_select_mask_for_chat(
            self.app,
            image_path,
            area,
            self.chat.clone(),
            self.instruction.clone(),
        )
        .map(|job| job.id)
    }

    fn queue_upscale(&self, source_id: &str, request: &UpscaleRequest) -> Result<String, String> {
        queue_upscale_for_chat(
            self.app,
            source_id,
            request.clone(),
            self.chat.clone(),
            self.instruction.clone(),
        )
        .map(|job| job.id)
    }

    fn queue_remove_background(&self, source_id: &str) -> Result<String, String> {
        queue_remove_background_for_chat(
            self.app,
            source_id,
            self.chat.clone(),
            self.instruction.clone(),
        )
        .map(|job| job.id)
    }
}
