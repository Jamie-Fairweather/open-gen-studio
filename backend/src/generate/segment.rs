//! Select by name and Remove background jobs: run ComfyUI's `WeVisOneDetect` on a picture
//! with the catalog's WeVisOne-VL model (graphs in [`crate::recipe::segment`]).
//!
//! - Select by name masks what a phrase names in the mask editor's picture. The mask comes
//!   back as an upload (a grey PNG, white is selected) for the editor to paint on; when
//!   nothing matches, the job still completes, with "Couldn't find …" and no mask.
//! - Remove background saves a new gallery image: the picture with only its main subject
//!   kept, as a PNG with alpha, whose record names the image it came from
//!   ([`GalleryMetadata::source_id`]) and says it was cut out
//!   ([`GalleryMetadata::background_removed`]).
//!
//! The model is installed from its Catalog row, never by a run: both are refused at once
//! while it is missing, so a job that would fail is never queued.

use super::gallery::ensure_under_gallery;
use super::img2img::input_image_in;
use super::run::{run_workflow, save_run_images, JobRun};
use super::upscale::SourceRecord;
use super::{enqueue_job, GenerateOutput};
use crate::comfy::ProcessState;
use crate::commands::AppState;
use crate::db::{Db, GalleryItem, Job, JobKind, RuntimeInstall};
use crate::gpu_jobs::CancelToken;
use crate::ipc::{
    ChatJobRef, GalleryMetadata, RemoveBackgroundParams, SelectMaskParams, GALLERY_METADATA_VERSION,
};
use crate::media::MediaCategory;
use crate::model_assets::InstalledModels;
use crate::recipe::segment::{build_remove_background, build_select_mask, select_query};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// File name stem of a cut-out image whose source names no Blueprint.
const CUTOUT_STEM: &str = "cutout";

/// Prefix of the graphs' saved picture in ComfyUI's output folder (with the job id).
const OUTPUT_STEM: &str = "segment";

/// A mask or alpha value at least this high counts as selected (half way, on 0 to 255):
/// the model's soft edge fades out around what it found, and an answer of "nothing"
/// leaves every pixel at 0.
const SELECTED_LEVEL: u8 = 128;

/// Label of a Select by name job in the queue and History.
pub const SELECT_MASK_LABEL: &str = "Select by name";

/// Label of a Remove background job in the queue and History.
pub const REMOVE_BACKGROUND_LABEL: &str = "Remove background";

/// Error unless the catalog's WeVisOne-VL model is installed. `feature` names what needs it.
fn check_model(app: &AppHandle, feature: &str) -> Result<(), String> {
    let entry = crate::control_models::segmentation_entry();
    if crate::control_models::entry_ready(&InstalledModels::load(app)?, entry) {
        return Ok(());
    }
    Err(format!(
        "{feature} needs {}. Download it first, then try again.",
        entry.name
    ))
}

/// The `clip_name` the graphs load the model by.
fn clip_name() -> &'static str {
    crate::control_models::segmentation_file().filename
}

/// The picture a Select by name job masks: the mask editor's start image or a chat
/// thread's picture, so a gallery image, an upload or a chat input (see
/// [`super::img2img::input_image_file`]).
fn select_image_file(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    select_image_in(&crate::app_paths::app_data_dir(app)?, path)
}

/// [`select_image_file`] in the library at `library`.
fn select_image_in(library: &Path, path: &str) -> Result<PathBuf, String> {
    input_image_in(
        library,
        path,
        "The picture to select in is gone. Pick it again.",
        "Select by name only works on a gallery image or an image you dropped, pasted or \
         picked.",
    )
}

/// True when the grey or alpha `levels` select anything (see [`SELECTED_LEVEL`]).
fn selects_anything(mut levels: impl Iterator<Item = u8>) -> bool {
    levels.any(|v| v >= SELECTED_LEVEL)
}

/// True when the mask PNG `bytes` selects anything.
fn mask_selects_anything(bytes: &[u8]) -> Result<bool, String> {
    let mask = image::load_from_memory(bytes)
        .map_err(|e| format!("couldn't read the mask ComfyUI made: {e}"))?
        .to_luma8();
    Ok(selects_anything(mask.into_raw().into_iter()))
}

/// True when the cut-out PNG `bytes` keeps anything (any pixel opaque enough).
fn cutout_keeps_anything(bytes: &[u8]) -> Result<bool, String> {
    let image = image::load_from_memory(bytes)
        .map_err(|e| format!("couldn't read the picture ComfyUI made: {e}"))?
        .to_rgba8();
    Ok(selects_anything(image.pixels().map(|p| p.0[3])))
}

/// What Select by name says when the model found nothing for `query`.
fn not_found(query: &str) -> String {
    format!("Couldn't find \"{query}\". Try other words, or paint it with the brush.")
}

/// Queue a Select by name job: mask what `query` names in the picture at `image_path`.
/// Refused at once when the phrase is empty, the picture can't be read, or the model isn't
/// installed.
///
/// # Errors
/// What is wrong, in plain words.
pub fn queue_select_mask(app: &AppHandle, image_path: &str, query: &str) -> Result<Job, String> {
    queue_select_mask_as(app, image_path, query, None, None)
}

/// [`queue_select_mask`] for a turn of Chat: the job carries the chat message `chat` and the
/// user's own words (`instruction`), which its events carry, and goes next in line ahead of
/// waiting Image-mode work.
///
/// # Errors
/// What is wrong, in plain words.
#[expect(
    dead_code,
    reason = "the chat tool host calls it once the turn loop (#410) runs"
)]
pub fn queue_select_mask_for_chat(
    app: &AppHandle,
    image_path: &str,
    query: &str,
    chat: ChatJobRef,
    instruction: Option<String>,
) -> Result<Job, String> {
    queue_select_mask_as(app, image_path, query, Some(chat), instruction)
}

/// The body of [`queue_select_mask`] and [`queue_select_mask_for_chat`].
fn queue_select_mask_as(
    app: &AppHandle,
    image_path: &str,
    query: &str,
    chat: Option<ChatJobRef>,
    instruction: Option<String>,
) -> Result<Job, String> {
    let query = select_query(query)?;
    select_image_file(app, image_path)?;
    check_model(app, SELECT_MASK_LABEL)?;
    let for_chat = chat.is_some();
    let params = SelectMaskParams {
        image_path: image_path.to_string(),
        query,
        instruction: instruction.filter(|_| for_chat),
        chat,
    };
    enqueue_job(
        app,
        JobKind::SelectMask,
        &params.to_json(),
        SELECT_MASK_LABEL.into(),
        for_chat,
    )
}

/// How a Select by name run ended: the mask it made, or that nothing matched. Finding nothing
/// is an answer, not a failure: the job completes and the editor says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectMaskOutcome {
    /// The mask's upload (grey PNG, white is selected); `None` when nothing matched.
    pub mask_path: Option<String>,
    /// What the editor shows: "Selected", or "Couldn't find …".
    pub message: String,
}

impl SelectMaskOutcome {
    /// The model found nothing for `query`.
    fn not_found(query: &str) -> Self {
        Self {
            mask_path: None,
            message: not_found(query),
        }
    }

    /// The mask was saved as the upload at `path`.
    fn selected(path: String) -> Self {
        Self {
            mask_path: Some(path),
            message: "Selected".into(),
        }
    }
}

/// Run a Select by name job (blocking) - the GPU worker calls it through the job runner.
/// Returns the mask's upload, or "Couldn't find …" when nothing matches. Returns
/// `Err("cancelled")` soon after `cancel` is set.
pub fn run_select_mask(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    cancel: &CancelToken,
    job: &Job,
    params: &SelectMaskParams,
    runtime: &RuntimeInstall,
) -> Result<SelectMaskOutcome, String> {
    if cancel.stop_requested() {
        return Err("cancelled".into());
    }
    let query = select_query(&params.query)?;
    let file = select_image_file(app, &params.image_path)?;
    check_model(app, SELECT_MASK_LABEL)?;

    // Deleted when this run ends, however it ends.
    let staged = crate::prompt_tools::stage_segment_input(app, &file)?;
    let mut workflow = build_select_mask(clip_name(), &staged.filename(), &query);
    crate::recipe::stamp_output_prefix(&mut workflow, OUTPUT_STEM, &job.id);

    let run = JobRun {
        app,
        db,
        processes,
        cancel,
        job,
        runtime,
    };
    let comfy = run_workflow(&run, &workflow)?;
    let bytes = comfy.first_image_bytes(&run);
    comfy.discard_outputs(runtime);
    let bytes = bytes?;
    if cancel.cancel_requested() {
        return Err("cancelled".into());
    }
    if !mask_selects_anything(&bytes)? {
        return Ok(SelectMaskOutcome::not_found(&query));
    }
    crate::prompt_tools::save_temp_image(app, &bytes).map(SelectMaskOutcome::selected)
}

/// Error unless the source is a still image: video and audio have no background to remove.
fn check_category(source: &SourceRecord) -> Result<(), String> {
    match source.category {
        MediaCategory::Image => Ok(()),
        MediaCategory::Video | MediaCategory::Audio => {
            Err("Only images can have their background removed.".into())
        }
    }
}

/// The gallery row `id` and its file (checked to be inside the gallery folder).
fn load_source(
    db: &Mutex<Db>,
    app: &AppHandle,
    id: &str,
) -> Result<(GalleryItem, PathBuf), String> {
    let item = db
        .lock()
        .map_err(|e| e.to_string())?
        .get_gallery_item(id)?
        .ok_or_else(|| "The image is no longer in the gallery.".to_string())?;
    let path = ensure_under_gallery(app, Path::new(&item.path))
        .map_err(|e| format!("The image can't be read: {e}"))?;
    Ok((item, path))
}

impl SourceRecord {
    /// Stem of the cut-out image's file name (`{stem}_00001_.png`).
    fn cutout_stem(&self) -> String {
        if self.blueprint_id.is_empty() {
            CUTOUT_STEM.to_string()
        } else {
            format!("{}-{CUTOUT_STEM}", self.blueprint_id)
        }
    }

    /// The cut-out image's record: the source's as it is (the same Blueprint, prompt and
    /// settings made the picture), with a link back to `params.source_id` and
    /// `background_removed` set. A job Chat queued also records its chat message and the
    /// user's words; the source's own chat fields are never copied.
    fn cutout_metadata(
        &self,
        params: &RemoveBackgroundParams,
        prompt_id: &str,
        filename: &str,
    ) -> GalleryMetadata {
        GalleryMetadata {
            version: GALLERY_METADATA_VERSION,
            blueprint_id: self.blueprint_id.clone(),
            blueprint_name: self.blueprint_name.clone(),
            category: self.category,
            runtime: if self.runtime.is_empty() {
                "comfyui".into()
            } else {
                self.runtime.clone()
            },
            prompt: self.prompt.clone(),
            prompt_id: prompt_id.to_string(),
            filename: filename.to_string(),
            upscale_model: None,
            usdu_enabled: false,
            values: self.values.clone().into(),
            batch: None,
            source_id: Some(params.source_id.clone()),
            background_removed: true,
            model_sha256: self.model_sha256.clone(),
            instruction: None,
            keep_untouched: None,
            chat: None,
        }
        .from_chat(params.chat.as_ref(), params.instruction.as_deref())
    }
}

/// Queue a Remove background job for gallery image `source_id`. Refused at once when the
/// image is gone or not a picture, or the model isn't installed.
///
/// # Errors
/// What is wrong, in plain words.
pub fn queue_remove_background(app: &AppHandle, source_id: &str) -> Result<Job, String> {
    queue_remove_background_as(app, source_id, None, None)
}

/// [`queue_remove_background`] for a turn of Chat: the job carries the chat message `chat`
/// and the user's own words (`instruction`), which its events and its picture record, and
/// goes next in line ahead of waiting Image-mode work.
///
/// # Errors
/// What is wrong, in plain words.
#[expect(
    dead_code,
    reason = "the chat tool host calls it once the turn loop (#410) runs"
)]
pub fn queue_remove_background_for_chat(
    app: &AppHandle,
    source_id: &str,
    chat: ChatJobRef,
    instruction: Option<String>,
) -> Result<Job, String> {
    queue_remove_background_as(app, source_id, Some(chat), instruction)
}

/// The body of [`queue_remove_background`] and [`queue_remove_background_for_chat`].
fn queue_remove_background_as(
    app: &AppHandle,
    source_id: &str,
    chat: Option<ChatJobRef>,
    instruction: Option<String>,
) -> Result<Job, String> {
    let state = app.state::<AppState>();
    let (item, _path) = load_source(&state.db, app, source_id)?;
    let source = SourceRecord::of(&item);
    check_category(&source)?;
    check_model(app, REMOVE_BACKGROUND_LABEL)?;
    let for_chat = chat.is_some();
    let params = RemoveBackgroundParams {
        source_id: item.id,
        source_path: item.path,
        prompt: source.prompt,
        instruction: instruction.filter(|_| for_chat),
        chat,
    };
    enqueue_job(
        app,
        JobKind::RemoveBackground,
        &params.to_json(),
        REMOVE_BACKGROUND_LABEL.into(),
        for_chat,
    )
}

/// Run a Remove background job (blocking) - the GPU worker calls it through the job runner.
/// Saves the cut-out as a new gallery image linked to its source. Fails, saving nothing,
/// when the model kept nothing of the picture; returns `Err("cancelled")` soon after
/// `cancel` is set.
#[allow(clippy::too_many_arguments)]
pub fn run_remove_background(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    cancel: &CancelToken,
    job: &Job,
    params: &RemoveBackgroundParams,
    runtime: &RuntimeInstall,
) -> Result<GenerateOutput, String> {
    if cancel.stop_requested() {
        return Err("cancelled".into());
    }
    let (item, path) = load_source(db, app, &params.source_id)?;
    let source = SourceRecord::of(&item);
    check_category(&source)?;
    check_model(app, REMOVE_BACKGROUND_LABEL)?;

    // Deleted when this run ends, however it ends.
    let staged = crate::prompt_tools::stage_segment_input(app, &path)?;
    let mut workflow = build_remove_background(clip_name(), &staged.filename());
    crate::recipe::stamp_output_prefix(&mut workflow, OUTPUT_STEM, &job.id);

    let run = JobRun {
        app,
        db,
        processes,
        cancel,
        job,
        runtime,
    };
    let comfy = run_workflow(&run, &workflow)?;
    let kept = comfy
        .first_image_bytes(&run)
        .and_then(|bytes| cutout_keeps_anything(&bytes));
    if !matches!(kept, Ok(true)) {
        comfy.discard_outputs(runtime);
        kept?;
        return Err(
            "Couldn't find a subject to keep in this picture, so nothing was saved.".into(),
        );
    }
    // The cut-out only removes pixels from a picture already in the gallery, so like an
    // Upscale it has no picture check of its own.
    save_run_images(&run, &comfy, &source.cutout_stem(), None, None, |image| {
        source.cutout_metadata(params, &comfy.prompt_id, &image.filename)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, ImageFormat, Luma, Rgba, RgbaImage};

    fn png(image: impl Into<image::DynamicImage>) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image.into().write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn select_by_name_may_read_a_chat_input_but_no_other_file() {
        use super::super::img2img::tests::{at, library_with};
        let thread = "6f1c2a8e-4b1d-4c55-9a43-0c2d7e9b1f10";
        let input = format!("chat/{thread}/inputs/input_a.png");
        let library = library_with(&[
            &input,
            "gallery/2026-12-06/a.png",
            "prompt-tools/upload_a.png",
            "secret.png",
            "chat/not-a-thread/inputs/a.png",
        ]);
        for ok in [
            input.as_str(),
            "gallery/2026-12-06/a.png",
            "prompt-tools/upload_a.png",
        ] {
            assert!(select_image_in(&library, &at(&library, ok)).is_ok(), "{ok}");
        }
        for refused in ["secret.png", "chat/not-a-thread/inputs/a.png"] {
            let err = select_image_in(&library, &at(&library, refused)).unwrap_err();
            assert!(err.contains("only works on"), "{refused}: {err}");
        }
        let _ = std::fs::remove_dir_all(&library);
    }

    #[test]
    fn a_mask_selects_something_only_where_a_pixel_is_at_least_half_white() {
        // The model answered "None": every pixel is black.
        assert!(!mask_selects_anything(&png(GrayImage::new(4, 4))).unwrap());
        // Only a faint fringe: nothing is really selected.
        let faint = GrayImage::from_pixel(4, 4, Luma([SELECTED_LEVEL - 1]));
        assert!(!mask_selects_anything(&png(faint)).unwrap());
        // One pixel found.
        let mut found = GrayImage::new(4, 4);
        found.put_pixel(2, 1, Luma([255]));
        assert!(mask_selects_anything(&png(found)).unwrap());
        // `MaskToImage` writes RGB grey: read the same way.
        let rgb = RgbaImage::from_pixel(2, 2, Rgba([200, 200, 200, 255]));
        assert!(mask_selects_anything(&png(rgb)).unwrap());
        assert!(mask_selects_anything(b"not a png").is_err());
    }

    #[test]
    fn a_cutout_keeps_something_only_where_its_alpha_is_opaque_enough() {
        // Everything cut away (nothing found): all see-through, whatever the colours.
        let gone = RgbaImage::from_pixel(3, 3, Rgba([255, 0, 0, 0]));
        assert!(!cutout_keeps_anything(&png(gone)).unwrap());
        let mut subject = RgbaImage::from_pixel(3, 3, Rgba([0, 0, 0, 0]));
        subject.put_pixel(1, 1, Rgba([10, 20, 30, 255]));
        assert!(cutout_keeps_anything(&png(subject)).unwrap());
        assert!(cutout_keeps_anything(b"").is_err());
    }

    #[test]
    fn nothing_found_is_an_answer_that_names_the_phrase() {
        let none = SelectMaskOutcome::not_found("the dog");
        assert_eq!(none.mask_path, None);
        assert!(
            none.message.starts_with("Couldn't find \"the dog\""),
            "{}",
            none.message
        );
        let found = SelectMaskOutcome::selected("C:/lib/prompt-tools/upload_2.png".into());
        assert_eq!(
            found.mask_path.as_deref(),
            Some("C:/lib/prompt-tools/upload_2.png")
        );
    }

    const RECORD: &str = r#"{
        "version": 1,
        "blueprintId": "sdxl-base",
        "blueprintName": "SDXL Base",
        "category": "image",
        "runtime": "comfyui",
        "prompt": "a red fox",
        "modelSha256": "31e35c80fc4829d14f90153f4c74cd59c90b779f6afe05a74cd6ffd78bb02ab3",
        "promptId": "p1",
        "filename": "sdxl-base_00001_.png",
        "upscaleModel": "4x-ultrasharp",
        "usduEnabled": true,
        "values": { "prompt": "a red fox", "seed": 42 }
    }"#;

    fn row(category: MediaCategory, metadata_json: &str) -> GalleryItem {
        GalleryItem {
            id: "g1".into(),
            job_id: None,
            path: "a.png".into(),
            thumbnail_path: None,
            thumbnail_rev: 0,
            metadata_json: metadata_json.into(),
            created_at: 0,
            favorite: false,
            category,
        }
    }

    /// A Remove background job's params for gallery row `source_id`, from Image mode.
    fn cutout_params(source_id: &str) -> RemoveBackgroundParams {
        RemoveBackgroundParams {
            source_id: source_id.into(),
            source_path: "C:/gallery/a.png".into(),
            prompt: "a fox".into(),
            chat: None,
            instruction: None,
        }
    }

    #[test]
    fn the_cutout_links_back_to_its_source_and_says_it_was_cut_out() {
        let source = SourceRecord::of(&row(MediaCategory::Image, RECORD));
        assert_eq!(source.cutout_stem(), "sdxl-base-cutout");
        let meta = source.cutout_metadata(&cutout_params("g1"), "p2", "segment_j_00001_.png");
        assert_eq!(meta.source_id.as_deref(), Some("g1"));
        assert!(meta.background_removed);
        assert_eq!(meta.prompt_id, "p2");
        assert_eq!(meta.filename, "segment_j_00001_.png");
        // The picture is still the one its Blueprint, prompt and settings made.
        assert_eq!(meta.blueprint_id, "sdxl-base");
        assert_eq!(meta.prompt, "a red fox");
        assert_eq!(meta.values.0["seed"], 42);
        assert_eq!(meta.model_sha256, source.model_sha256);
        // No upscale ran in this job.
        assert_eq!(meta.upscale_model, None);
        assert!(!meta.usdu_enabled);
        let stored = serde_json::to_value(&meta).unwrap();
        assert_eq!(stored["sourceId"], "g1");
        assert_eq!(stored["backgroundRemoved"], true);

        // A row with no record still cuts out.
        let bare = SourceRecord::of(&row(MediaCategory::Image, "{}"));
        assert_eq!(bare.cutout_stem(), "cutout");
        let meta = bare.cutout_metadata(&cutout_params("g"), "p", "f.png");
        assert_eq!(meta.runtime, "comfyui");
        // Not from a chat: no chat fields.
        assert_eq!(meta.chat, None);
        assert_eq!(meta.instruction, None);
    }

    #[test]
    fn a_chat_cutout_records_its_chat_message_and_the_users_words() {
        let source = SourceRecord::of(&row(MediaCategory::Image, RECORD));
        let chat = ChatJobRef {
            thread_id: "t1".into(),
            message_id: "m1".into(),
        };
        let job = RemoveBackgroundParams {
            chat: Some(chat.clone()),
            instruction: Some("cut out the fox".into()),
            ..cutout_params("g1")
        };
        let meta = source.cutout_metadata(&job, "p2", "f.png");
        assert_eq!(meta.chat, Some(chat));
        assert_eq!(meta.instruction.as_deref(), Some("cut out the fox"));
        assert!(meta.background_removed);
        let stored = serde_json::to_value(&meta).unwrap();
        assert_eq!(stored["chat"]["messageId"], "m1");
        assert_eq!(stored["instruction"], "cut out the fox");
    }

    #[test]
    fn only_images_have_a_background_to_remove() {
        assert!(check_category(&SourceRecord::of(&row(MediaCategory::Image, RECORD))).is_ok());
        for category in [MediaCategory::Video, MediaCategory::Audio] {
            let source = SourceRecord::of(&row(category, "{}"));
            assert!(check_category(&source).is_err(), "{category:?}");
        }
    }

    #[test]
    fn job_params_round_trip() {
        let select = SelectMaskParams {
            image_path: "C:/lib/prompt-tools/upload_1.png".into(),
            query: "the dog".into(),
            chat: Some(ChatJobRef {
                thread_id: "t1".into(),
                message_id: "m1".into(),
            }),
            instruction: Some("repaint the dog".into()),
        };
        let read = SelectMaskParams::parse(&select.to_json()).unwrap();
        assert_eq!(read.image_path, select.image_path);
        assert_eq!(read.query, select.query);
        assert_eq!(read.chat, select.chat);
        assert_eq!(read.instruction, select.instruction);
        let stored: serde_json::Value = serde_json::from_str(&select.to_json()).unwrap();
        // The upload sweep and the queue read `imagePath`.
        assert_eq!(stored["imagePath"], "C:/lib/prompt-tools/upload_1.png");

        let cutout = cutout_params("g1");
        let read = RemoveBackgroundParams::parse(&cutout.to_json()).unwrap();
        assert_eq!(read.source_id, "g1");
        assert_eq!(read.source_path, "C:/gallery/a.png");
        assert_eq!(read.chat, None);
        // Params stored before chat existed still read, with no chat marker.
        let old = r#"{"sourceId":"g1","sourcePath":"a.png","prompt":"a fox"}"#;
        assert_eq!(RemoveBackgroundParams::parse(old).unwrap().chat, None);
        let old = r#"{"imagePath":"a.png","query":"the dog"}"#;
        assert_eq!(SelectMaskParams::parse(old).unwrap().instruction, None);
        assert!(RemoveBackgroundParams::parse("{}").is_err());
        assert!(SelectMaskParams::parse(r#"{"imagePath":"a.png"}"#).is_err());
    }
}
