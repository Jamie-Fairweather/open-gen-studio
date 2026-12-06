//! Upscale jobs: enlarge an image that is already in the gallery, and optionally refine it
//! with Ultimate SD Upscale, without generating it again. The result is a new gallery image
//! whose record names the image it came from ([`GalleryMetadata::source_id`]).

use super::gallery::ensure_under_gallery;
use super::run::{check_lora_support, run_workflow, save_run_images, JobRun};
use super::{enqueue_job, GenerateOutput};
use crate::blueprints::{self, ManifestFile};
use crate::comfy::ProcessState;
use crate::commands::AppState;
use crate::db::{Db, GalleryItem, Job, JobKind, RuntimeInstall};
use crate::gpu_jobs::{self, CancelToken};
use crate::ipc::{ChatJobRef, GalleryMetadata, UpscaleImageParams, GALLERY_METADATA_VERSION};
use crate::media::MediaCategory;
use crate::upscale::UpscaleRequest;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// File name stem of an upscaled image whose source names no Blueprint.
const UPSCALED_STEM: &str = "upscaled";

/// The parts of a gallery image's record an Upscale (or Remove background) job reads. Rows
/// older builds saved may miss any field, so each one is read on its own and a missing one
/// reads as empty.
#[derive(Debug, Default, PartialEq)]
pub(super) struct SourceRecord {
    pub(super) blueprint_id: String,
    pub(super) blueprint_name: String,
    /// The row's own media kind (`GalleryItem::category`), which the DB works out from its
    /// record or, failing that, its file type.
    pub(super) category: MediaCategory,
    pub(super) runtime: String,
    pub(super) prompt: String,
    pub(super) values: HashMap<String, Value>,
    /// The main model's hash ([`GalleryMetadata::model_sha256`]); the upscaled image keeps it.
    pub(super) model_sha256: Option<String>,
}

impl SourceRecord {
    /// The record of gallery row `item`.
    pub(super) fn of(item: &GalleryItem) -> Self {
        Self {
            category: item.category,
            ..Self::read(&item.metadata_json)
        }
    }

    /// The fields of a stored record; `category` is left as `Image` (see [`Self::of`]).
    fn read(metadata_json: &str) -> Self {
        let meta: Value = serde_json::from_str(metadata_json).unwrap_or(Value::Null);
        let text = |key: &str| {
            meta.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let values: HashMap<String, Value> = meta
            .get("values")
            .and_then(Value::as_object)
            .map(|v| v.clone().into_iter().collect())
            .unwrap_or_default();
        let prompt = meta
            .get("prompt")
            .and_then(Value::as_str)
            .or_else(|| values.get("prompt").and_then(Value::as_str))
            .unwrap_or_default()
            .to_string();
        Self {
            blueprint_id: text("blueprintId"),
            blueprint_name: text("blueprintName"),
            category: MediaCategory::Image,
            runtime: text("runtime"),
            prompt,
            values,
            model_sha256: meta
                .get("modelSha256")
                .and_then(Value::as_str)
                .map(str::to_string),
        }
    }

    /// The control values the job compiles and stores: the image's own (its prompt, seed and
    /// LoRAs are what Ultimate SD Upscale refines with), with `upscale` set to `request`.
    fn upscale_values(&self, request: &UpscaleRequest) -> Result<HashMap<String, Value>, String> {
        let mut values = self.values.clone();
        if !self.prompt.is_empty() {
            values
                .entry("prompt".into())
                .or_insert_with(|| json!(self.prompt));
        }
        let request = serde_json::to_value(request).map_err(|e| e.to_string())?;
        values.insert("upscale".into(), request);
        Ok(values)
    }

    /// Name for the Blueprint in messages.
    fn blueprint_label(&self) -> &str {
        if !self.blueprint_name.is_empty() {
            &self.blueprint_name
        } else if !self.blueprint_id.is_empty() {
            &self.blueprint_id
        } else {
            "Its Blueprint"
        }
    }

    /// Stem of the upscaled image's file name (`{stem}_00001_.png`).
    fn file_stem(&self) -> String {
        if self.blueprint_id.is_empty() {
            UPSCALED_STEM.to_string()
        } else {
            format!("{}-{UPSCALED_STEM}", self.blueprint_id)
        }
    }

    /// The upscaled image's record: the source's, with this run's upscale and a link back to
    /// `params.source_id`. A job Chat queued also records its chat message and the user's
    /// words; the source's own chat fields are never copied.
    fn upscaled_metadata(
        &self,
        params: &UpscaleImageParams,
        values: &HashMap<String, Value>,
        prompt_id: &str,
        filename: &str,
    ) -> GalleryMetadata {
        let upscale = values.get("upscale");
        let or = |value: &str, fallback: &str| {
            if value.is_empty() {
                fallback.to_string()
            } else {
                value.to_string()
            }
        };
        GalleryMetadata {
            version: GALLERY_METADATA_VERSION,
            blueprint_id: self.blueprint_id.clone(),
            blueprint_name: self.blueprint_name.clone(),
            category: self.category,
            runtime: or(&self.runtime, "comfyui"),
            prompt: self.prompt.clone(),
            prompt_id: prompt_id.to_string(),
            filename: filename.to_string(),
            upscale_model: upscale
                .and_then(|u| u.get("modelId"))
                .and_then(Value::as_str)
                .map(str::to_string),
            usdu_enabled: upscale
                .and_then(|u| u.get("usdu"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            values: values.clone().into(),
            batch: None,
            source_id: Some(params.source_id.clone()),
            background_removed: false,
            model_sha256: self.model_sha256.clone(),
            instruction: None,
            keep_untouched: None,
            chat: None,
        }
        .from_chat(params.chat.as_ref(), params.instruction.as_deref())
    }
}

/// Error unless the source image is a still image: video and audio have nothing to upscale.
fn check_category(source: &SourceRecord) -> Result<(), String> {
    match source.category {
        MediaCategory::Image => Ok(()),
        MediaCategory::Video | MediaCategory::Audio => Err("Only images can be upscaled.".into()),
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
        .ok_or_else(|| "The image to upscale is no longer in the gallery.".to_string())?;
    let path = ensure_under_gallery(app, Path::new(&item.path))
        .map_err(|e| format!("The image to upscale can't be read: {e}"))?;
    Ok((item, path))
}

/// Resolve the job's values (the upscale model must be installed) and pick its Blueprint.
/// Ultimate SD Upscale refines with the Blueprint that made the image, so that Blueprint, its
/// models and its LoRAs must be installed; a plain upscale model, SeedVR2 or SUPIR needs no Blueprint.
fn prepare(
    app: &AppHandle,
    source: &SourceRecord,
    request: &UpscaleRequest,
) -> Result<(HashMap<String, Value>, Option<ManifestFile>), String> {
    check_category(source)?;
    let mut values = source.upscale_values(request)?;
    crate::upscale::resolve_for_generate(app, &mut values)?;
    let refines = crate::upscale::parse_upscale_opts(&values).is_some_and(|o| o.usdu);
    if !refines {
        return Ok((values, None));
    }

    let name = source.blueprint_label();
    if source.blueprint_id.is_empty() {
        return Err(
            "This image doesn't say which Blueprint made it, so Ultimate SD Upscale \
                    can't refine it. Turn the refine off to upscale it."
                .into(),
        );
    }
    let detail = blueprints::get_detail(app, &source.blueprint_id).map_err(|_| {
        format!(
            "{name} isn't installed, so Ultimate SD Upscale can't refine this image. Turn \
             the refine off to upscale it."
        )
    })?;
    if detail.model_count > 0 && detail.models_ready < detail.model_count {
        return Err(format!(
            "Install {name}'s models first ({}/{}): Ultimate SD Upscale refines with them.",
            detail.models_ready, detail.model_count
        ));
    }
    let blueprints::Located {
        manifest,
        source: origin,
        ..
    } = blueprints::locate(app, &source.blueprint_id)?;
    crate::recipe::check_values(&manifest, &values)?;
    check_lora_support(manifest.capabilities.loras, &values)?;
    if manifest.capabilities.loras {
        let target = crate::loras::StackTarget::of(&manifest, origin);
        crate::loras::resolve_stack_for_generate(app, target, &mut values)?;
    }
    Ok((values, Some(manifest)))
}

/// Queue an Upscale job for gallery image `source_id`. Everything the run needs is checked
/// first (the image, the upscale model, and for a refine the Blueprint, its models and
/// LoRAs), so a job that would fail is refused now instead of after waiting its turn.
///
/// # Errors
/// What is missing, in plain words.
pub fn queue_upscale(
    app: &AppHandle,
    source_id: &str,
    request: UpscaleRequest,
) -> Result<Job, String> {
    queue_upscale_as(app, source_id, request, None, None)
}

/// [`queue_upscale`] for a turn of Chat: the job carries the chat message `chat` and the
/// user's own words (`instruction`), which its events and its picture record, and goes next
/// in line ahead of waiting Image-mode work.
///
/// # Errors
/// What is missing, in plain words.
#[expect(
    dead_code,
    reason = "the chat tool host calls it once the turn loop (#410) runs"
)]
pub fn queue_upscale_for_chat(
    app: &AppHandle,
    source_id: &str,
    request: UpscaleRequest,
    chat: ChatJobRef,
    instruction: Option<String>,
) -> Result<Job, String> {
    queue_upscale_as(app, source_id, request, Some(chat), instruction)
}

/// The body of [`queue_upscale`] and [`queue_upscale_for_chat`].
fn queue_upscale_as(
    app: &AppHandle,
    source_id: &str,
    request: UpscaleRequest,
    chat: Option<ChatJobRef>,
    instruction: Option<String>,
) -> Result<Job, String> {
    let state = app.state::<AppState>();
    let (item, _path) = load_source(&state.db, app, source_id)?;
    let source = SourceRecord::of(&item);
    prepare(app, &source, &request)?;
    let for_chat = chat.is_some();
    let params = UpscaleImageParams {
        source_id: item.id,
        source_path: item.path,
        prompt: source.prompt,
        upscale: request,
        instruction: instruction.filter(|_| for_chat),
        chat,
    };
    let label = gpu_jobs::upscale_label(&params.upscale).to_string();
    enqueue_job(app, JobKind::Upscale, &params.to_json(), label, for_chat)
}

/// Run an Upscale job (blocking) - the GPU worker calls it through the job runner. Loads the
/// source image into ComfyUI, runs only the upscale tail on it and saves the result as a new
/// gallery image. Returns `Err("cancelled")` soon after `cancel` is set.
#[allow(clippy::too_many_arguments)]
pub fn run_upscale(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    cancel: &CancelToken,
    job: &Job,
    params: &UpscaleImageParams,
    runtime: &RuntimeInstall,
) -> Result<GenerateOutput, String> {
    if cancel.stop_requested() {
        return Err("cancelled".into());
    }
    let (item, path) = load_source(db, app, &params.source_id)?;
    let source = SourceRecord::of(&item);
    let (values, manifest) = prepare(app, &source, &params.upscale)?;

    // Deleted when this run ends, however it ends.
    let staged = crate::prompt_tools::stage_upscale_input(app, &path)?;
    let mut compile_values = values.clone();
    crate::upscale::set_source_image(&mut compile_values, &staged.filename())?;
    let mut workflow = crate::recipe::compile_upscale(manifest.as_ref(), &compile_values)?;
    let stem = source.file_stem();
    // Per-job save prefix: ComfyUI must never answer an identical graph from its cache.
    crate::recipe::stamp_output_prefix(&mut workflow, &stem, &job.id);

    let run = JobRun {
        app,
        db,
        processes,
        cancel,
        job,
        runtime,
    };
    let comfy = run_workflow(&run, &workflow)?;
    // An upscale is not checked: its image is already in the gallery.
    save_run_images(&run, &comfy, &stem, None, None, |image| {
        source.upscaled_metadata(params, &values, &comfy.prompt_id, &image.filename)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        "usduEnabled": false,
        "values": {
            "prompt": "a red fox",
            "seed": 42,
            "steps": 30,
            "upscale": { "modelId": "4x-ultrasharp", "filename": "4x-UltraSharp.pth" }
        }
    }"#;

    /// An Upscale job's params for gallery row `source_id`, from Image mode.
    fn params(source_id: &str, upscale: UpscaleRequest) -> UpscaleImageParams {
        UpscaleImageParams {
            source_id: source_id.into(),
            source_path: "a.png".into(),
            prompt: String::new(),
            upscale,
            chat: None,
            instruction: None,
        }
    }

    fn request(model_id: &str, usdu: bool) -> UpscaleRequest {
        UpscaleRequest {
            model_id: model_id.into(),
            usdu,
            usdu_scale: usdu.then_some(4),
            ..UpscaleRequest::default()
        }
    }

    #[test]
    fn the_source_record_is_read_field_by_field() {
        let source = SourceRecord::read(RECORD);
        assert_eq!(source.blueprint_id, "sdxl-base");
        assert_eq!(source.blueprint_label(), "SDXL Base");
        assert_eq!(source.prompt, "a red fox");
        assert_eq!(source.values["seed"], 42);
        assert_eq!(source.file_stem(), "sdxl-base-upscaled");

        // An older row with only a path's worth of metadata still upscales.
        let bare = SourceRecord::read("{}");
        assert_eq!(bare, SourceRecord::default());
        assert_eq!(bare.file_stem(), "upscaled");
        assert_eq!(bare.blueprint_label(), "Its Blueprint");
        assert_eq!(SourceRecord::read("not json"), SourceRecord::default());
        // The prompt falls back to the one in the values.
        let from_values = SourceRecord::read(r#"{"values":{"prompt":"a cat"}}"#);
        assert_eq!(from_values.prompt, "a cat");
    }

    #[test]
    fn the_job_keeps_the_images_settings_and_replaces_its_upscale() {
        let source = SourceRecord::read(RECORD);
        let values = source
            .upscale_values(&request("realesrgan-x2plus", true))
            .unwrap();
        assert_eq!(values["seed"], 42);
        assert_eq!(values["steps"], 30);
        assert_eq!(values["upscale"]["modelId"], "realesrgan-x2plus");
        assert_eq!(values["upscale"]["usdu"], true);
        assert_eq!(values["upscale"]["usduScale"], 4);
        // The old run's resolved file is not carried over.
        assert!(values["upscale"].get("filename").is_none());

        // A record with only the top-level prompt still sends it (SUPIR prompts with it).
        let older = SourceRecord::read(r#"{"prompt":"a dog"}"#);
        let values = older.upscale_values(&request("", false)).unwrap();
        assert_eq!(values["prompt"], "a dog");
    }

    #[test]
    fn the_upscaled_image_links_back_to_its_source() {
        let source = SourceRecord::read(RECORD);
        let mut values = source
            .upscale_values(&request("realesrgan-x2plus", true))
            .unwrap();
        values.insert(
            "upscale".into(),
            json!({ "modelId": "realesrgan-x2plus", "usdu": true, "filename": "x2.pth" }),
        );
        let job = params("src-1", request("realesrgan-x2plus", true));
        let meta = source.upscaled_metadata(&job, &values, "p2", "out.png");
        assert_eq!(meta.source_id.as_deref(), Some("src-1"));
        assert_eq!(meta.blueprint_id, "sdxl-base");
        assert_eq!(meta.prompt, "a red fox");
        assert_eq!(meta.prompt_id, "p2");
        assert_eq!(meta.upscale_model.as_deref(), Some("realesrgan-x2plus"));
        assert!(meta.usdu_enabled);
        assert_eq!(meta.values.0["seed"], 42);
        assert!(meta.batch.is_none());
        assert_eq!(
            meta.model_sha256.as_deref(),
            Some("31e35c80fc4829d14f90153f4c74cd59c90b779f6afe05a74cd6ffd78bb02ab3"),
            "the same model made it"
        );

        // Saved and read back the way the screens read it.
        let stored = serde_json::to_value(&meta).unwrap();
        assert_eq!(stored["sourceId"], "src-1");

        let bare = SourceRecord::default().upscaled_metadata(&job, &values, "p", "f.png");
        assert_eq!(bare.category, MediaCategory::Image);
        assert_eq!(bare.runtime, "comfyui");
    }

    #[test]
    fn a_chat_upscale_records_its_chat_message_and_the_users_words() {
        let source = SourceRecord::read(RECORD);
        let values = source
            .upscale_values(&request("realesrgan-x2plus", false))
            .unwrap();
        let chat = ChatJobRef {
            thread_id: "t1".into(),
            message_id: "m1".into(),
        };
        let job = UpscaleImageParams {
            chat: Some(chat.clone()),
            instruction: Some("make it bigger".into()),
            ..params("src-1", request("realesrgan-x2plus", false))
        };
        let meta = source.upscaled_metadata(&job, &values, "p2", "out.png");
        assert_eq!(meta.chat, Some(chat));
        assert_eq!(meta.instruction.as_deref(), Some("make it bigger"));
        let stored = serde_json::to_value(&meta).unwrap();
        assert_eq!(stored["chat"]["threadId"], "t1");
        assert_eq!(stored["instruction"], "make it bigger");

        // From Image mode nothing changes, even when the source picture came from a chat.
        let from_chat =
            r#"{"prompt":"a fox","chat":{"threadId":"t0","messageId":"m0"},"instruction":"a fox"}"#;
        let image = params("src-1", request("realesrgan-x2plus", false));
        let meta = SourceRecord::read(from_chat).upscaled_metadata(&image, &values, "p", "f.png");
        assert_eq!(meta.chat, None);
        assert_eq!(meta.instruction, None);
    }

    #[test]
    fn only_images_are_upscaled() {
        let row = |category, path: &str, metadata_json: &str| GalleryItem {
            id: "g1".into(),
            job_id: None,
            path: path.into(),
            thumbnail_path: None,
            thumbnail_rev: 0,
            metadata_json: metadata_json.into(),
            created_at: 0,
            favorite: false,
            category,
        };
        let image = SourceRecord::of(&row(MediaCategory::Image, "a.png", RECORD));
        assert_eq!(image.blueprint_id, "sdxl-base", "the record is still read");
        assert!(check_category(&image).is_ok());

        // The row's own kind decides, not the record: a clip with no record is still video.
        for category in [MediaCategory::Video, MediaCategory::Audio] {
            let source = SourceRecord::of(&row(category, "clip.mp4", "{}"));
            assert!(check_category(&source).is_err(), "{category:?}");
        }
    }
}
