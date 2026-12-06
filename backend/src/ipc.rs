//! Shared IPC event/status DTOs (and helpers) used by emitters + Specta export.
//!
//! Command bindings + most types come from tauri-specta (`bun run ipc:types` /
//! debug export). Every host event is a typed tauri-specta event: the payload type
//! derives `Event` with its `event_name`, is listed in `commands::specta_builder`'s
//! `collect_events!`, and is sent with `Event::emit`. The screens listen through the
//! generated `events`, so an event's name and payload live in one place. Stage, status
//! and kind fields are enums here and string unions in TypeScript.

use crate::db::{GalleryItem, Job, JobKind, JobStatus, PageCursor, RuntimeInstall};
use crate::prompt_tools::PromptToolsResult;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

/// Where a Catalog row (a Blueprint or a LoRA pack) comes from. A Blueprint shows it as its
/// origin pill; a LoRA pack shows none, since the LoRA picker lists only Mine packs (an
/// Official LoRA is a helper its Blueprint offers in its own LoRA panel).
/// Mine rows live in the library's `user` folder: that folder name is the only place the
/// app still says "user" for them.
///
/// Ordered Official before Mine (the order a sort by this field gives).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "camelCase")]
pub enum CatalogOrigin {
    /// Ships with the app (the `official` folder).
    Official,
    /// Made or added by the user (the `user` folder).
    Mine,
}

impl CatalogOrigin {
    /// The text the screens get (`official` or `mine`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Official => "official",
            Self::Mine => "mine",
        }
    }
}

/// What a `jobs://progress` event reports about a GPU job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum JobStage {
    /// Installing a custom node or model the job needs (an upscale node, the ControlNet
    /// preprocessors, IP-Adapter).
    Upscale,
    /// Getting the job ready: starting (or restarting) ComfyUI, freeing VRAM.
    Start,
    /// Sending the prompt to ComfyUI.
    Queue,
    /// ComfyUI took the prompt and is running it.
    Run,
    /// A sampler step finished, or a Prompt Tools run wrote more of its answer (`step` /
    /// `max` are set).
    Step,
    /// A new live-preview frame was written (`preview_path` is set).
    Preview,
    /// Pause was asked for; the job keeps the GPU lane until its work stops.
    Pausing,
    /// Cancel was asked for; the job keeps the GPU lane until its work stops.
    Cancelling,
    /// The job stopped and was parked as paused (final for this run).
    Paused,
    /// The job stopped and was cancelled (final).
    Cancelled,
    /// The job finished (final; Prompt Tools jobs carry `text` / `result`).
    Done,
    /// The job failed (final; `message` says why).
    Error,
}

/// `jobs://progress` payload (generate, upscale, Prompt Tools, Select by name and Remove
/// background).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "jobs://progress")]
#[serde(rename_all = "camelCase")]
pub struct JobProgress {
    /// Host job id this event belongs to.
    pub job_id: String,
    /// Which pipeline the job runs. The screens route on it, so a Prompt Tools event never
    /// reaches the image-generation handlers (even before they know the job id).
    pub kind: JobKind,
    /// What happened.
    pub stage: JobStage,
    /// Human-readable status line for the toast / runtime strip.
    pub message: String,
    /// When `stage` is `step`: the current sampler step, or for Prompt Tools the tokens
    /// written so far (reasoning included).
    #[serde(default)]
    pub step: Option<u32>,
    /// When `stage` is `step`: the sampler step count, or for Prompt Tools the most tokens
    /// the run may write. The model usually stops well before it.
    #[serde(default)]
    pub max: Option<u32>,
    /// Live-preview frame under the live-preview folder (`tmp/`) when `stage` is `preview`.
    #[serde(default)]
    pub preview_path: Option<String>,
    /// Prompt-tools text result when the job produced a string.
    #[serde(default)]
    pub text: Option<String>,
    /// Structured prompt-tools result (enhance / image-to-prompt).
    #[serde(default)]
    pub result: Option<PromptToolsResult>,
    /// The mask a Select by name job made, when `stage` is `done`: a grey PNG upload (white
    /// is selected) for the mask editor to load. The editor deletes it once loaded
    /// (`discard_temp_tool_image`), and a leftover one is swept at the next launch. `None`
    /// on a `done` that found nothing; `message` then says "Couldn't find …".
    #[serde(default)]
    pub mask_path: Option<String>,
    /// The model's reasoning, when a Prompt Tools job with Think first on finished (`stage`
    /// is `done`) and the model wrote some. Sent only on this event: never saved with the
    /// job, so History and a restart don't have it.
    #[serde(default)]
    pub reasoning: Option<String>,
    /// The chat message whose turn queued the job, from its params. `None` for a job the
    /// Image screens queued. The screens route a marked event to the chat, never to Image.
    #[serde(default)]
    pub chat: Option<ChatJobRef>,
}

impl JobProgress {
    /// Progress event for `job` with no step / preview / result yet. It carries the job's
    /// chat marker ([`crate::gpu_jobs::job_chat_ref`]), so every event of a chat job says so.
    pub fn new(job: &Job, stage: JobStage, message: impl Into<String>) -> Self {
        Self {
            chat: crate::gpu_jobs::job_chat_ref(job),
            ..Self::unmarked(&job.id, job.kind, stage, message)
        }
    }

    /// Progress event for a Prompt Tools run, which reports under its job id alone. Chat never
    /// queues Prompt Tools jobs, so it has no chat marker.
    pub fn prompt_tools(job_id: &str, stage: JobStage, message: impl Into<String>) -> Self {
        Self::unmarked(job_id, JobKind::PromptTools, stage, message)
    }

    fn unmarked(job_id: &str, kind: JobKind, stage: JobStage, message: impl Into<String>) -> Self {
        Self {
            job_id: job_id.to_string(),
            kind,
            stage,
            message: message.into(),
            step: None,
            max: None,
            preview_path: None,
            text: None,
            result: None,
            mask_path: None,
            reasoning: None,
            chat: None,
        }
    }
}

/// How a Catalog install ended ([`CatalogProgress`]). Its job's row sends exactly one, when
/// the job ends; the bytes and steps along the way are on the download-manager events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum InstallStage {
    /// Installed and ready.
    Done,
    /// The install failed; `message` says why.
    Error,
    /// The install was cancelled. Steps it finished stay installed.
    Cancelled,
}

/// `catalog://progress` payload: how the install of one Catalog row (a Blueprint, a LoRA
/// variant, an upscale model or node, Prompt Tools, the ComfyUI runtime) ended. Every row
/// sends one when its job is done, fails or is cancelled (a queued or paused job too), and
/// none for a pause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "catalog://progress")]
#[serde(rename_all = "camelCase")]
pub struct CatalogProgress {
    /// The row whose job ended, as its job records it.
    pub spec: crate::download_manager::DownloadSpec,
    /// How the install ended.
    pub stage: InstallStage,
    /// Status line: the row's ready line when `stage` is `done` (a Blueprint's name, "Ready"
    /// for a LoRA), the error text when it is `error`.
    pub message: String,
}

/// `loras://updated` payload: the id of a LoRA pack that was installed, saved or removed.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "loras://updated")]
pub struct LorasUpdated(pub String);

/// `upscale://updated` payload: the id of an upscale model or node that was installed or
/// removed.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "upscale://updated")]
pub struct UpscaleUpdated(pub String);

/// `custom-nodes://updated` payload: the pin id of a custom node ControlNet or style
/// reference uses (`controlnet_aux`, `ipadapter`) that was installed or removed.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "custom-nodes://updated")]
pub struct CustomNodesUpdated(pub String);

/// `blueprints://updated` payload: the id of a Blueprint that was installed, saved or removed,
/// or empty when a setting changed which model files every Blueprint picks.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "blueprints://updated")]
pub struct BlueprintsUpdated(pub String);

/// `gallery://added` payload: a gallery row a generate just saved. It belongs at the top of
/// the gallery whatever the gallery is filtered to, so the stage can show it.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "gallery://added")]
pub struct GalleryAdded(pub GalleryItem);

/// `gallery://updated` payload: a gallery row that was rewritten (e.g. its thumbnail was
/// made). Only patches a row the screen already lists, never adds one.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "gallery://updated")]
pub struct GalleryUpdated(pub GalleryItem);

/// `gallery://deleted` payload: the id of a gallery row that was removed.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "gallery://deleted")]
pub struct GalleryDeleted(pub String);

/// `runtimes://updated` payload: a runtime install row after its install or process state
/// changed.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "runtimes://updated")]
pub struct RuntimeUpdated(pub RuntimeInstall);

/// `data-dir://close-blocked` payload: why closing the window was refused (a move is running).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "data-dir://close-blocked")]
pub struct DataDirCloseBlocked(pub String);

/// `chat://thread-updated` payload: a chat thread was made, changed (its head moved, a
/// branch was deleted) or deleted. The screens read it again with `chat_get_thread`, or drop
/// it when `deleted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "chat://thread-updated")]
#[serde(rename_all = "camelCase")]
pub struct ChatThreadUpdated {
    /// The thread (`chat_threads.id`).
    pub thread_id: String,
    /// The thread is gone.
    pub deleted: bool,
}

/// `chat://message-updated` payload: a running turn wrote its message (its status, text,
/// parts or error) or listed a new picture on it. Sent once per step, never per token. The
/// screens show `message` as it is, and read the thread again with `chat_get_thread` for
/// its pictures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "chat://message-updated")]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageUpdated {
    /// The thread (`chat_threads.id`).
    pub thread_id: String,
    /// The message as it now reads.
    pub message: crate::db::ChatMessage,
}

/// What a generate job stores in `jobs.params_json`: the Blueprint and the control values the
/// Studio sent. The seed is resolved before the job is stored, and the upscale request is
/// filled in (filename, scale, kind) once the run starts.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GenerateParams {
    /// Blueprint to run.
    pub blueprint_id: String,
    /// Control values by control id (prompt, seed, size, steps, `loras`, `upscale`, …).
    #[serde(default)]
    pub values: crate::JsonMap,
    /// Set when this job is one image of a batch (one Generate with a batch count above 1).
    #[serde(default)]
    pub batch: Option<GenerateBatch>,
    /// The chat message whose turn queued this job; `None` for a job from the Image screens.
    /// Its events and its saved pictures carry it too.
    #[serde(default)]
    pub chat: Option<ChatJobRef>,
    /// The user's own words, when Chat's agent rewrote them into this job's prompt. Set
    /// only with `chat`.
    #[serde(default)]
    pub instruction: Option<String>,
    /// How "keep untouched areas" runs on this job's pictures: a chat Edit's pass settings,
    /// from the thread. Set only with `chat`, and only an Edit runs it. It sits here, never
    /// in `values`: everything in `values` is copied into the gallery record, Reuse and the
    /// prompt history, and its keys go to the Blueprint compiler.
    #[serde(default)]
    pub keep_untouched: Option<crate::chat::keep_untouched::KeepUntouchedParams>,
}

/// Where one generate job sits in its batch. A batch count of N queues N jobs that share an
/// `id`, each with its own seed (random, or the next one after a fixed seed), so every image
/// keeps the seed that makes it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GenerateBatch {
    /// Shared by every job (and every gallery image) of one batch.
    pub id: String,
    /// This job's place in the batch, from 0.
    pub index: u32,
    /// How many jobs the batch queued.
    pub count: u32,
}

impl GenerateParams {
    /// Read a generate job's stored params.
    ///
    /// # Errors
    /// When the text is not a generate job's params (no `blueprintId`).
    pub fn parse(params_json: &str) -> Result<Self, String> {
        serde_json::from_str(params_json).map_err(|e| format!("invalid generate job params: {e}"))
    }

    /// The params as stored in `jobs.params_json`.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

/// What an Upscale job stores in `jobs.params_json`: the gallery image to enlarge and how.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpscaleImageParams {
    /// Gallery row of the image. The run reads it again, so a deleted image fails the job
    /// instead of upscaling a stale copy.
    pub source_id: String,
    /// The image's file when the job was queued, for the queue and History.
    pub source_path: String,
    /// The image's prompt when the job was queued, for the queue and History.
    #[serde(default)]
    pub prompt: String,
    /// Which upscale model, and whether Ultimate SD Upscale refines after it.
    pub upscale: crate::upscale::UpscaleRequest,
    /// The chat message whose turn queued this job; `None` for a job from the Image screens.
    /// Its events and its saved pictures carry it too.
    #[serde(default)]
    pub chat: Option<ChatJobRef>,
    /// The user's own words, when Chat's agent rewrote them into this job's prompt. Set
    /// only with `chat`.
    #[serde(default)]
    pub instruction: Option<String>,
}

impl UpscaleImageParams {
    /// Read an Upscale job's stored params.
    ///
    /// # Errors
    /// When the text is not an Upscale job's params.
    pub fn parse(params_json: &str) -> Result<Self, String> {
        serde_json::from_str(params_json).map_err(|e| format!("invalid upscale job params: {e}"))
    }

    /// The params as stored in `jobs.params_json`.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

/// What a Select by name job stores in `jobs.params_json`: the picture the mask editor is
/// open over, and the phrase naming what to select.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SelectMaskParams {
    /// The picture: a gallery image or an upload (the Vary start image). The queue keeps an
    /// upload while the job reads it.
    pub image_path: String,
    /// What to select, trimmed (`recipe::segment::select_query`).
    pub query: String,
    /// The chat message whose turn queued this job; `None` for a job from the Image screens.
    /// Its events and its saved pictures carry it too.
    #[serde(default)]
    pub chat: Option<ChatJobRef>,
    /// The user's own words, when Chat's agent rewrote them into this job's prompt. Set
    /// only with `chat`.
    #[serde(default)]
    pub instruction: Option<String>,
}

impl SelectMaskParams {
    /// Read a Select by name job's stored params.
    ///
    /// # Errors
    /// When the text is not a Select by name job's params.
    pub fn parse(params_json: &str) -> Result<Self, String> {
        serde_json::from_str(params_json)
            .map_err(|e| format!("invalid select-by-name job params: {e}"))
    }

    /// The params as stored in `jobs.params_json`.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

/// What a Remove background job stores in `jobs.params_json`: the gallery image to cut out.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoveBackgroundParams {
    /// Gallery row of the image. The run reads it again, so a deleted image fails the job.
    pub source_id: String,
    /// The image's file when the job was queued, for the queue and History.
    pub source_path: String,
    /// The image's prompt when the job was queued, for the queue and History.
    #[serde(default)]
    pub prompt: String,
    /// The chat message whose turn queued this job; `None` for a job from the Image screens.
    /// Its events and its saved pictures carry it too.
    #[serde(default)]
    pub chat: Option<ChatJobRef>,
    /// The user's own words, when Chat's agent rewrote them into this job's prompt. Set
    /// only with `chat`.
    #[serde(default)]
    pub instruction: Option<String>,
}

impl RemoveBackgroundParams {
    /// Read a Remove background job's stored params.
    ///
    /// # Errors
    /// When the text is not a Remove background job's params.
    pub fn parse(params_json: &str) -> Result<Self, String> {
        serde_json::from_str(params_json)
            .map_err(|e| format!("invalid remove-background job params: {e}"))
    }

    /// The params as stored in `jobs.params_json`.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

/// What a saved generate image stores in `gallery_items.metadata_json`. Rows saved by older
/// builds may miss fields, so the screens read it as a partial.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GalleryMetadata {
    /// Layout version of this record.
    pub version: u32,
    /// Blueprint that made the image.
    pub blueprint_id: String,
    /// Blueprint name when the image was made.
    pub blueprint_name: String,
    /// The media the Blueprint made. The gallery reads a row's tab from it
    /// (`gallery_items.category`).
    pub category: crate::media::MediaCategory,
    /// Runtime that ran it (`comfyui`).
    pub runtime: String,
    /// Positive prompt.
    pub prompt: String,
    /// ComfyUI prompt id of the run.
    pub prompt_id: String,
    /// ComfyUI's output filename.
    pub filename: String,
    /// Upscale model id, when Refine was on.
    pub upscale_model: Option<String>,
    /// Ultimate SD Upscale was on.
    pub usdu_enabled: bool,
    /// Every control value used for this generate (prompt, seed, size, steps, …).
    pub values: crate::JsonMap,
    /// The batch this image belongs to, when it was made with a batch count above 1.
    #[serde(default)]
    pub batch: Option<GenerateBatch>,
    /// The gallery image this one came from. An Upscale job's image copies the other fields
    /// from it, with `upscale_model`, `usdu_enabled` and `values.upscale` set to what this run
    /// used. A Vary started from it (`values.img2img`, when the start image was a gallery
    /// image). A Remove background job's image copies its fields as they are, with
    /// `background_removed` set.
    #[serde(default)]
    pub source_id: Option<String>,
    /// Made by Remove background: `source_id`'s picture with only its subject kept (a PNG
    /// with alpha).
    #[serde(default)]
    pub background_removed: bool,
    /// SHA-256 of the Blueprint's main model file (its checkpoint, else its diffusion model)
    /// as the manifest pins it, when it pins one. Exports write it as A1111's `Model hash`,
    /// which Civitai links to the model. Each LoRA's hash is in its `values.loras` entry.
    #[serde(default)]
    pub model_sha256: Option<String>,
    /// The user's own words, when Chat mode's agent rewrote them into `prompt`.
    #[serde(default)]
    pub instruction: Option<String>,
    /// How the "keep untouched areas" pass went on a chat Edit: blended against the
    /// original, or skipped and why.
    #[serde(default)]
    pub keep_untouched: Option<KeepUntouchedRecord>,
    /// The chat message that made this picture. `gallery_items.chat_thread_id` is generated
    /// from `chat.threadId` (V18).
    #[serde(default)]
    pub chat: Option<ChatJobRef>,
}

impl GalleryMetadata {
    /// The record of a picture whose job Chat queued: `chat` names the message, and
    /// `instruction` (the user's own words, from the job's params) goes with it. A job with
    /// no chat marker leaves the record as it is, so an instruction is never written alone.
    pub fn from_chat(mut self, chat: Option<&ChatJobRef>, instruction: Option<&str>) -> Self {
        if let Some(chat) = chat {
            self.chat = Some(chat.clone());
            self.instruction = instruction.map(str::to_string);
        }
        self
    }
}

/// Which chat message a job or a picture belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatJobRef {
    /// The thread (`chat_threads.id`).
    pub thread_id: String,
    /// The assistant message whose turn queued the job (`chat_messages.id`).
    pub message_id: String,
}

/// What the "keep untouched areas" pass did to a chat Edit's picture
/// ([`GalleryMetadata::keep_untouched`]). A pass that skipped early has no measurements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct KeepUntouchedRecord {
    /// The original's pixels were put back outside what changed. False when it skipped.
    pub applied: bool,
    /// Why it skipped, in the words the screens show ("the picture moved"). `None` when
    /// applied.
    #[serde(default)]
    pub skipped_reason: Option<String>,
    /// Share of the picture marked changed, 0 to 1.
    #[serde(default)]
    pub changed_fraction: Option<f64>,
    /// Colour difference (ΔE) above which a pixel counted as changed.
    #[serde(default)]
    pub threshold: Option<f64>,
    /// How far the change mask was grown, in pixels at the original's size.
    #[serde(default)]
    pub grow: Option<f64>,
    /// How far the mask's edge was softened, in pixels at the original's size.
    #[serde(default)]
    pub feather: Option<f64>,
    /// The gallery picture it compared against: the first picture of the Edit chain, or the
    /// picture this Edit started from when the pass fell back to it because most of the
    /// picture had changed since the original. `None` when that was a dropped-in upload with
    /// no gallery row.
    #[serde(default)]
    pub original_id: Option<String>,
}

/// Version written into [`GalleryMetadata::version`].
pub const GALLERY_METADATA_VERSION: u32 = 1;

/// Return type of `comfyui_status`.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ComfyStatus {
    /// The ComfyUI process this app spawned is running (may still be booting).
    pub process_alive: bool,
    /// `/system_stats` on `port` answered and identified as the ComfyUI this app spawned.
    pub healthy: bool,
    /// Free port picked for this launch; `None` while none of ours is running.
    pub port: Option<u16>,
    /// DB row for this install, when one exists.
    pub runtime: Option<crate::db::RuntimeInstall>,
}

/// Return type of `comfyui_update_check`: a ComfyUI update waiting for the user's go-ahead.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ComfyUpdateCheck {
    /// A working ComfyUI is installed but this release pins another build. Launch no longer
    /// replaces it by itself; the screens ask first.
    pub update_ready: bool,
    /// Pin of the installed build (`v0.28.0|nvidia`), when known.
    pub installed: Option<String>,
    /// Pin this release wants (`v0.46.0|nvidia`).
    pub expected: String,
    /// Why the drives can't hold the update right now (in plain words), if they can't.
    pub space_problem: Option<String>,
}

/// What the user asked the running GPU job to do. It keeps running, and holding the GPU lane,
/// until its work returns; the worker then records how it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum JobStopRequest {
    /// Pause: parked as `paused` if the work stopped, `completed` if it had already finished.
    Pause,
    /// Cancel: recorded as `cancelled` once the work stops.
    Cancel,
}

/// One entry in the serial ComfyUI work queue (`jobs://queue`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobQueueItem {
    /// Host job id.
    pub job_id: String,
    /// Which pipeline runs it.
    pub kind: JobKind,
    /// Short chip label.
    pub label: String,
    /// `running` or `paused` for the job holding the GPU lane, `queued` for the rest.
    pub status: JobStatus,
    /// Set while the running job was asked to pause or cancel and has not stopped yet. It
    /// keeps the GPU lane until then.
    pub stopping: Option<JobStopRequest>,
    /// Truncated positive prompt (generate / enhance), when known.
    pub prompt: Option<String>,
    /// Compact settings line, e.g. `1024×1024 · seed 0`.
    pub meta: Option<String>,
    /// The batch a generate job belongs to, when it was queued with a batch count above 1.
    pub batch: Option<GenerateBatch>,
    /// The chat message whose turn queued the job; `None` for a job from the Image screens.
    #[serde(default)]
    pub chat: Option<ChatJobRef>,
}

/// `jobs://queue` payload: generate, upscale and Prompt Tools jobs waiting for / holding the GPU
/// lane.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "jobs://queue")]
#[serde(rename_all = "camelCase")]
pub struct JobQueueSnapshot {
    /// Rises with every snapshot the host takes. The `jobs://queue` event and a command's
    /// returned snapshot can arrive in either order, so a listener drops one older than what
    /// it already shows.
    pub seq: u32,
    /// Queue in display order (running or paused first, then waiting in queue order).
    pub items: Vec<JobQueueItem>,
}

/// `jobs://updated` payload: a GPU job row after its status or fields changed, with the
/// job's chat marker beside its fields.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "jobs://updated")]
#[serde(rename_all = "camelCase")]
pub struct JobUpdated {
    /// The job row, its fields sent at the top level.
    #[serde(flatten)]
    pub job: Job,
    /// The chat message whose turn queued the job, from its params. `None` for a job the
    /// Image screens queued. The screens route a marked update to the chat, never to Image.
    #[serde(default)]
    pub chat: Option<ChatJobRef>,
}

impl JobUpdated {
    /// Update event for `job`. It carries the job's chat marker
    /// ([`crate::gpu_jobs::job_chat_ref`]), like every [`JobProgress`] of the job.
    pub fn new(job: Job) -> Self {
        let chat = crate::gpu_jobs::job_chat_ref(&job);
        Self { job, chat }
    }
}

/// `jobs://history` (no payload): finished jobs changed, so History should reload.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "jobs://history")]
pub struct JobHistoryChanged;

/// Finished job row for the expand History view (with linked gallery items).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobHistoryItem {
    /// Host job id.
    pub job_id: String,
    /// Which pipeline ran it.
    pub kind: JobKind,
    /// Short history-row label.
    pub label: String,
    /// Terminal status (`completed`, `failed`, `cancelled`).
    pub status: JobStatus,
    /// Failure text when `status` is `failed`.
    pub error: Option<String>,
    /// Unix seconds when the job was created.
    pub created_at: i64,
    /// Unix seconds of the last status write.
    pub updated_at: i64,
    /// Gallery rows produced by this job (empty if none / deleted).
    pub gallery_items: Vec<crate::db::GalleryItem>,
    /// What History shows for this job, read here from its stored params and first image so
    /// the screens never parse the params themselves.
    pub summary: JobHistorySummary,
}

/// What one History row shows: the prompt, size and seed, or a Prompt Tools run's input and
/// output, and whether the job can be queued again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobHistorySummary {
    /// Generate prompt, or the Prompt Tools text to show (the result, or an enhance's idea
    /// when it made no result).
    pub prompt: Option<String>,
    /// Prompt Enhancer input (the original idea).
    pub input_prompt: Option<String>,
    /// Prompt Tools output (the enhanced prompt, or Image to Prompt's prompt).
    pub output_prompt: Option<String>,
    /// Image to Prompt's or an Upscale job's source image.
    pub input_image_path: Option<String>,
    /// A Prompt Enhancer run, shown as its input and output.
    pub is_enhance: bool,
    /// `1024×768`, when the size is known.
    pub size_label: Option<String>,
    /// The seed, when known.
    pub seed_label: Option<String>,
    /// One-line settings for the row (`1024×768 · seed 7`, `general · expand`).
    pub meta_line: Option<String>,
    /// A failed or cancelled generate or upscale whose params can be queued again with
    /// `retry_job`.
    pub can_retry: bool,
}

/// One page of finished jobs for History (`list_job_history`), newest first.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobHistoryPage {
    /// This page's rows, each with only its own gallery rows.
    pub items: Vec<JobHistoryItem>,
    /// Pass back as `before` for the next page; `None` on the last page.
    pub next: Option<PageCursor>,
    /// Finished jobs across every page.
    pub total: u32,
    /// Failed or cancelled jobs across every page (what Purge removes).
    pub purgeable: u32,
}

/// One page of the gallery (`list_gallery`), newest first.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GalleryPage {
    /// This page's rows.
    pub items: Vec<crate::db::GalleryItem>,
    /// Pass back as `before` for the next page; `None` on the last page.
    pub next: Option<PageCursor>,
    /// Rows the filter keeps across every page (not only from `before` on), for an exact
    /// count while older pages are still unloaded.
    pub total: u32,
}

/// What `rescan_gallery_folder` found in the gallery folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GalleryRescan {
    /// Files that had no gallery row and were added back.
    pub added: u32,
    /// Of those, how many held the prompt and settings they were made with (the rest list
    /// with no prompt, as files from elsewhere do).
    pub with_metadata: u32,
}

/// What `export_gallery_items` copied into the folder the user picked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GalleryExport {
    /// The folder the images were copied into.
    pub folder: String,
    /// Images copied.
    pub exported: u32,
    /// Images that could not be copied (missing, or outside the gallery folder), with why.
    pub failed: Vec<String>,
}

/// A picture a gallery image was made from that is still there, for Reuse all settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReuseImage {
    /// The file: a gallery image, or an image the user dropped, pasted or picked (an upload).
    pub path: String,
    /// The gallery row, when it was found as a gallery image; null for any other file.
    pub source_id: Option<String>,
}

/// What `find_reuse_images` found of the pictures a gallery image was made from. Each is
/// null when the image was made without it or it is gone: the Studio tells the two apart by
/// the image's stored values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReuseImages {
    /// The image it started from (Edit, Vary, inpaint or outpaint).
    pub start_image: Option<ReuseImage>,
    /// The inpaint mask painted over it (only with its start image).
    pub mask_path: Option<String>,
    /// The ControlNet control image that steered it.
    pub control_image: Option<ReuseImage>,
    /// The picture whose look it took (style reference).
    pub style_image: Option<ReuseImage>,
}

/// First line of the consts appended after the Specta output; everything from here is ours.
const GENERATED_CONSTS_MARKER: &str = "/** Closed set of recipe arch ids";

/// Append Rust-owned consts (`RECIPE_ARCHES`, `RECIPE_ARCH_DEFAULTS`, `RECIPE_ARCH_PROFILES`,
/// `FALLBACK_ARCH_DEFAULTS`, `DEFAULT_UPSCALE_MODEL_ID`, `SAVED_DEFAULT_RANGES`,
/// `GENERATE_BATCH_MAX`, the `IMG2IMG_DENOISE_*` range, the `CONTROLNET_*` strength range and models folder,
/// the `LAYOUT_*` limits, `IMAGE_TO_PROMPT_SECTIONS`) to a Specta-generated TypeScript file.
///
/// # Errors
///
/// Returns an error if the file cannot be read or rewritten.
pub fn append_generated_consts(ts_path: &std::path::Path) -> Result<(), String> {
    use crate::recipe::RecipeArch;
    use std::fs;
    use std::io::Write;

    let mut body = fs::read_to_string(ts_path).map_err(|e| e.to_string())?;
    // Drop a previous stamp if regenerating over an existing file.
    if let Some(idx) = body.find(GENERATED_CONSTS_MARKER) {
        body.truncate(idx);
    } else if let Some(idx) = body.find("export const RECIPE_ARCHES") {
        body.truncate(idx);
    }
    body = body.trim_end().to_string();
    body.push('\n');

    let items = RecipeArch::ALL
        .iter()
        .map(|a| format!("  \"{}\"", a.as_str()))
        .collect::<Vec<_>>()
        .join(",\n");

    let mut file = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(ts_path)
        .map_err(|e| e.to_string())?;

    writeln!(
        file,
        "{body}\n\
         /** Closed set of recipe arch ids - generated from `RecipeArch::ALL`. */\n\
         export const RECIPE_ARCHES = [\n{items}\n] as const satisfies readonly RecipeArch[]\n\n\
         {defaults}\n\n\
         {profiles}\n\n\
         {saved_ranges}\n\n\
         /** Most images one Generate can queue - generated from `generate::BATCH_MAX`. */\n\
         export const GENERATE_BATCH_MAX = {batch_max}\n\n\
         {img2img}\n\n\
         {inpaint}\n\n\
         {controlnet}\n\n\
         {style_reference}\n\n\
         {layout}\n\n\
         {segment}\n\n\
         /** Most images one Image to Prompt run reads - generated from `prompt_tools::IMAGE_TO_PROMPT_MAX_IMAGES`. */\n\
         export const IMAGE_TO_PROMPT_MAX_IMAGES = {prompt_images_max}\n\n\
         {sections}",
        defaults = crate::recipe::typescript_defaults_consts().trim_end(),
        profiles = crate::recipe::typescript_profiles_const().trim_end(),
        saved_ranges = crate::recipe::typescript_saved_default_ranges_const().trim_end(),
        batch_max = crate::generate::BATCH_MAX,
        img2img = crate::recipe::typescript_img2img_consts().trim_end(),
        inpaint = crate::recipe::typescript_inpaint_consts().trim_end(),
        controlnet = crate::recipe::typescript_controlnet_consts().trim_end(),
        style_reference = crate::recipe::typescript_style_reference_consts().trim_end(),
        layout = crate::recipe::typescript_layout_consts().trim_end(),
        segment = crate::recipe::segment::typescript_segment_consts().trim_end(),
        prompt_images_max = crate::prompt_tools::IMAGE_TO_PROMPT_MAX_IMAGES,
        sections = crate::prompt_tools::typescript_sections_const().trim_end()
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Export TypeScript bindings (commands + types + generated consts) into
/// `frontend/lib/generated/`. Only the `export-ipc` binary (`bun run ipc:types`)
/// should call this; tests use a temp dir so they never touch tracked files.
///
/// # Errors
///
/// Returns an error if Specta export fails or the generated files cannot be written.
pub fn export_typescript_bindings() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../frontend/lib/generated");
    export_typescript_bindings_to(&dir)
}

/// Write `bindings.ts` (+ generated consts) into `dir`.
fn export_typescript_bindings_to(dir: &Path) -> Result<(), String> {
    use specta_typescript::Typescript;

    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let out = dir.join("bindings.ts");

    let builder = crate::commands::specta_builder()
        .dangerously_cast_bigints_to_number()
        .disable_serde_phases();
    builder
        .export(Typescript::default(), &out)
        .map_err(|e| e.to_string())?;

    append_generated_consts(&out)
}

use std::fs;
use std::path::Path;

#[cfg(test)]
mod wire_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stages_go_out_as_the_text_the_screens_compare() {
        let text = |v: serde_json::Value| v.as_str().unwrap().to_string();
        assert_eq!(text(json!(JobStage::Cancelling)), "cancelling");
        assert_eq!(text(json!(InstallStage::Cancelled)), "cancelled");
        assert_eq!(
            text(json!(crate::comfy::RuntimeStage::PythonDeps)),
            "python-deps"
        );
        assert_eq!(
            text(json!(crate::app_paths::DataDirStage::Copying)),
            "copying"
        );
        assert_eq!(text(json!(JobKind::PromptTools)), "prompt-tools");
        // The origin pill: the screens say Mine, never the `user` folder name.
        for origin in [CatalogOrigin::Official, CatalogOrigin::Mine] {
            assert_eq!(text(json!(origin)), origin.as_str());
        }
        assert_eq!(CatalogOrigin::Mine.as_str(), "mine");
    }

    fn job(id: &str, kind: JobKind, params_json: &str) -> Job {
        Job {
            id: id.into(),
            status: JobStatus::Running,
            kind,
            params_json: params_json.into(),
            error: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn job_progress_says_which_pipeline_the_job_runs() {
        let p = JobProgress::prompt_tools("j1", JobStage::Run, "Enhancing prompt…");
        let v = json!(p);
        assert_eq!(v["jobId"], "j1");
        assert_eq!(v["kind"], "prompt-tools");
        assert_eq!(v["stage"], "run");
        assert_eq!(v["chat"], json!(null));
        let generate = job(
            "j2",
            JobKind::Generate,
            r#"{"blueprintId":"b","values":{}}"#,
        );
        assert_eq!(
            json!(JobProgress::new(&generate, JobStage::Done, "")).get("kind"),
            Some(&json!("generate"))
        );
    }

    #[test]
    fn every_event_of_a_chat_job_carries_its_chat_message() {
        let chat = ChatJobRef {
            thread_id: "t1".into(),
            message_id: "m1".into(),
        };
        let marked = [
            (
                JobKind::Generate,
                r#"{"blueprintId":"b","values":{},"chat":{"threadId":"t1","messageId":"m1"},"instruction":"make it red"}"#,
            ),
            (
                JobKind::Upscale,
                r#"{"sourceId":"g1","sourcePath":"a.png","upscale":{"modelId":"x"},"chat":{"threadId":"t1","messageId":"m1"}}"#,
            ),
            (
                JobKind::SelectMask,
                r#"{"imagePath":"a.png","query":"the sky","chat":{"threadId":"t1","messageId":"m1"}}"#,
            ),
            (
                JobKind::RemoveBackground,
                r#"{"sourceId":"g1","sourcePath":"a.png","chat":{"threadId":"t1","messageId":"m1"}}"#,
            ),
        ];
        for (kind, params) in marked {
            let job = job("j1", kind, params);
            for stage in [
                JobStage::Start,
                JobStage::Step,
                JobStage::Done,
                JobStage::Error,
            ] {
                let p = JobProgress::new(&job, stage, "");
                assert_eq!(p.chat.as_ref(), Some(&chat), "{kind:?} {stage:?}");
            }
            let v = json!(JobProgress::new(&job, JobStage::Done, ""));
            assert_eq!(v["chat"], json!({ "threadId": "t1", "messageId": "m1" }));
        }

        // An Image-mode job, a job stored before chat existed, and params that don't parse.
        for (kind, params) in [
            (
                JobKind::Generate,
                r#"{"blueprintId":"b","values":{},"chat":null}"#,
            ),
            (
                JobKind::Upscale,
                r#"{"sourceId":"g1","sourcePath":"a.png","upscale":{"modelId":"x"}}"#,
            ),
            (JobKind::PromptTools, r#"{"prompt":"a fox"}"#),
            (JobKind::Generate, "not json"),
        ] {
            let job = job("j1", kind, params);
            assert_eq!(
                JobProgress::new(&job, JobStage::Done, "").chat,
                None,
                "{params}"
            );
        }
    }

    #[test]
    fn a_job_update_sends_the_row_flat_with_its_chat_marker() {
        let marked = job(
            "j1",
            JobKind::Generate,
            r#"{"blueprintId":"b","values":{},"chat":{"threadId":"t1","messageId":"m1"}}"#,
        );
        let v = json!(JobUpdated::new(marked));
        // The row's own fields stay at the top level, where the screens read them.
        assert_eq!(v["id"], "j1");
        assert_eq!(v["kind"], "generate");
        assert!(v["paramsJson"].is_string());
        assert!(v.get("job").is_none());
        assert_eq!(v["chat"], json!({ "threadId": "t1", "messageId": "m1" }));

        let plain = job(
            "j2",
            JobKind::Upscale,
            r#"{"sourceId":"g1","sourcePath":"a.png","upscale":{"modelId":"x"}}"#,
        );
        let update = JobUpdated::new(plain);
        assert_eq!(update.chat, None);
        assert_eq!(json!(update)["chat"], json!(null));

        // The chat model's own turn is a Chat job with no picture marker.
        let turn = JobUpdated::new(job("j3", JobKind::Chat, "{}"));
        assert_eq!(turn.chat, None);
        assert_eq!(json!(turn)["kind"], "chat");
    }

    #[test]
    fn catalog_progress_names_the_row_by_its_download_spec() {
        let p = CatalogProgress {
            spec: crate::download_manager::DownloadSpec::Lora {
                id: "l1".into(),
                arch: crate::recipe::RecipeArch::ZImage,
            },
            stage: InstallStage::Cancelled,
            message: "Cancelled".into(),
        };
        assert_eq!(
            json!(p),
            json!({
                "spec": { "kind": "lora", "id": "l1", "arch": "z-image" },
                "stage": "cancelled",
                "message": "Cancelled",
            })
        );
    }

    #[test]
    fn newtype_events_send_the_bare_payload() {
        assert_eq!(json!(GalleryDeleted("g1".into())), json!("g1"));
        assert_eq!(json!(LorasUpdated("l1".into())), json!("l1"));
    }

    #[test]
    fn generate_params_round_trip_through_the_stored_text() {
        let mut values = std::collections::HashMap::new();
        values.insert("prompt".to_string(), json!("a cat"));
        values.insert("seed".to_string(), json!(7));
        let params = GenerateParams {
            blueprint_id: "bp".into(),
            values: values.into(),
            ..GenerateParams::default()
        };
        let stored = params.to_json();
        let back = GenerateParams::parse(&stored).unwrap();
        assert_eq!(back.blueprint_id, "bp");
        assert_eq!(back.values.0["seed"], json!(7));
        assert_eq!(back.batch, None);
        let batched = GenerateParams {
            batch: Some(GenerateBatch {
                id: "b1".into(),
                index: 2,
                count: 4,
            }),
            ..params
        };
        let back = GenerateParams::parse(&batched.to_json()).unwrap();
        assert_eq!(
            back.batch,
            Some(GenerateBatch {
                id: "b1".into(),
                index: 2,
                count: 4
            })
        );
        // Same layout older builds stored with `json!`.
        let old = GenerateParams::parse(r#"{"blueprintId":"x","values":{"steps":4}}"#).unwrap();
        assert_eq!(old.values.0["steps"], json!(4));
        assert_eq!(old.keep_untouched, None);
        assert!(GenerateParams::parse(r#"{"values":{}}"#).is_err());
    }

    /// A record as builds before Chat mode wrote it: none of the chat fields.
    const OLD_GALLERY_RECORD: &str = r#"{"version":1,"blueprintId":"bp","blueprintName":"Portrait","category":"image","runtime":"comfyui","prompt":"a fox","promptId":"p1","filename":"bp_00001_.png","upscaleModel":null,"usduEnabled":false,"values":{"seed":7}}"#;

    #[test]
    fn a_gallery_record_from_before_chat_still_reads() {
        let old: GalleryMetadata = serde_json::from_str(OLD_GALLERY_RECORD).unwrap();
        assert_eq!(old.prompt, "a fox");
        assert_eq!(old.instruction, None);
        assert_eq!(old.keep_untouched, None);
        assert_eq!(old.chat, None);
    }

    #[test]
    fn a_chat_pictures_record_round_trips() {
        let mut record: GalleryMetadata = serde_json::from_str(OLD_GALLERY_RECORD).unwrap();
        record.instruction = Some("make the raincoat red".into());
        record.chat = Some(ChatJobRef {
            thread_id: "t1".into(),
            message_id: "m1".into(),
        });
        record.keep_untouched = Some(KeepUntouchedRecord {
            applied: true,
            skipped_reason: None,
            changed_fraction: Some(0.14),
            threshold: Some(6.5),
            grow: Some(12.0),
            feather: Some(6.0),
            original_id: Some("g0".into()),
        });
        let stored = serde_json::to_value(&record).unwrap();
        // The keys V18's generated `gallery_items.chat_thread_id` column and the screens read.
        assert_eq!(stored.pointer("/chat/threadId"), Some(&json!("t1")));
        assert_eq!(stored.pointer("/chat/messageId"), Some(&json!("m1")));
        assert_eq!(
            stored["keepUntouched"],
            json!({
                "applied": true,
                "skippedReason": null,
                "changedFraction": 0.14,
                "threshold": 6.5,
                "grow": 12.0,
                "feather": 6.0,
                "originalId": "g0",
            })
        );
        let back: GalleryMetadata = serde_json::from_value(stored.clone()).unwrap();
        assert_eq!(back.instruction, record.instruction);
        assert_eq!(back.chat, record.chat);
        assert_eq!(back.keep_untouched, record.keep_untouched);
        assert_eq!(serde_json::to_value(&back).unwrap(), stored);

        // A pass that skipped before measuring anything keeps only its reason.
        let skipped: KeepUntouchedRecord =
            serde_json::from_str(r#"{"applied":false,"skippedReason":"the original was deleted"}"#)
                .unwrap();
        assert!(!skipped.applied);
        assert_eq!(
            skipped.skipped_reason.as_deref(),
            Some("the original was deleted")
        );
        assert_eq!(skipped.changed_fraction, None);
        assert_eq!(skipped.original_id, None);
    }
}

#[cfg(test)]
mod export_tests {
    use std::fs;

    /// Export into a temp dir (never `frontend/lib/generated/`) and check the
    /// files look like real bindings.
    ///
    /// When `OGS_IPC_EXPORT_DIR` is set, also writes the bindings there. CI uses this to
    /// check the committed bindings without building the `export-ipc` program. Never point
    /// it at `frontend/lib/generated/`: `prompt_tools::sections` reads that file while the
    /// tests run, and could catch it half-written.
    #[test]
    fn export_ipc_types_to_temp_dir() {
        let dir = std::env::temp_dir().join(format!("ogs-ipc-export-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        super::export_typescript_bindings_to(&dir).expect("export TypeScript IPC bindings");

        let bindings = fs::read_to_string(dir.join("bindings.ts")).expect("bindings.ts written");
        assert!(bindings.contains("export const commands"));
        assert!(bindings.contains("export type RecipeArch"));
        assert_eq!(bindings.matches("export const RECIPE_ARCHES").count(), 1);
        assert!(bindings.contains("export type ArchDefaults"));
        assert!(bindings.contains("export type ArchProfile"));
        assert_eq!(
            bindings
                .matches("export const RECIPE_ARCH_PROFILES")
                .count(),
            1
        );
        assert_eq!(
            bindings
                .matches("export const RECIPE_ARCH_DEFAULTS")
                .count(),
            1
        );
        assert_eq!(
            bindings
                .matches("export const DEFAULT_UPSCALE_MODEL_ID")
                .count(),
            1
        );
        assert_eq!(
            bindings
                .matches("export const IMAGE_TO_PROMPT_SECTIONS")
                .count(),
            1
        );
        assert!(bindings.contains("export type SavedDefaultRange"));
        assert_eq!(
            bindings
                .matches("export const SAVED_DEFAULT_RANGES")
                .count(),
            1
        );
        // Only the bindings: the old `ipc.ts` re-export had no importers left.
        assert!(!dir.join("ipc.ts").exists());

        // Every event a Rust type declares is in the generated `events`, so the screens can
        // only listen through it.
        let names = declared_event_names();
        assert!(names.len() >= 15, "found only {names:?}");
        for name in &names {
            assert!(
                bindings.contains(&format!("(\"{name}\")")),
                "event {name} is declared but missing from collect_events!"
            );
        }

        let _ = fs::remove_dir_all(&dir);

        if let Some(out) = std::env::var_os("OGS_IPC_EXPORT_DIR") {
            super::export_typescript_bindings_to(std::path::Path::new(&out))
                .expect("export TypeScript IPC bindings to OGS_IPC_EXPORT_DIR");
        }
    }

    /// Every `.rs` file under `src/`, with its path.
    fn sources() -> Vec<(std::path::PathBuf, String)> {
        fn walk(dir: &std::path::Path, out: &mut Vec<(std::path::PathBuf, String)>) {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = fs::read_to_string(&path).unwrap();
                    out.push((path, text));
                }
            }
        }
        let mut out = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut out,
        );
        out
    }

    /// Names (`area://what`) in every `tauri_specta(event_name = …)` attribute.
    fn declared_event_names() -> Vec<String> {
        let marker = concat!("event_name", " = \"");
        let mut names = Vec::new();
        for (_, text) in sources() {
            for part in text.split(marker).skip(1) {
                if let Some(name) = part.split('"').next().filter(|n| n.contains("://")) {
                    names.push(name.to_string());
                }
            }
        }
        names
    }

    /// Host events only go out through typed `Event::emit`: tauri's raw emitter trait sends a
    /// string name and a hand-built payload, which could drift from what the screens expect.
    /// Any mention of that trait (however it is imported) or a string-named emit fails.
    #[test]
    fn no_event_is_emitted_by_a_string_name() {
        let raw = [
            concat!("Emit", "ter"),
            concat!("emit", "(\""),
            concat!("emit_to", "("),
            concat!("emit_filter", "("),
        ];
        for (path, text) in sources() {
            for pattern in raw {
                assert!(
                    !text.contains(pattern),
                    "{} uses `{pattern}`; declare a typed tauri-specta event instead",
                    path.display()
                );
            }
        }
    }

    /// The install-end event is built in one place: the download manager's Catalog rows,
    /// once per job, when the job ends. A step that sent its own (the custom node installer
    /// did) toasted "Upscale model ready" for QwenVL during Prompt Tools, and twice for
    /// Ultimate SD Upscale; per-kind events let Prompt Tools and the runtime skip cancels.
    #[test]
    fn only_catalog_rows_send_install_events() {
        let payload = concat!("Catalog", "Progress {");
        let catalog = std::path::Path::new("download_manager").join("catalog.rs");
        let mut built_in_catalog = 0;
        for (path, text) in sources() {
            let built = text.matches(payload).count()
                - text.matches(&format!("pub struct {payload}")).count();
            if path.ends_with(&catalog) {
                built_in_catalog += built;
            } else if !path.ends_with("ipc.rs") {
                assert_eq!(
                    built,
                    0,
                    "{} builds `{payload}`; report the install from its Catalog row",
                    path.display()
                );
            }
        }
        assert_eq!(built_in_catalog, 1, "one place builds the install event");
        // The per-kind install events are gone for good.
        let names = declared_event_names();
        for old in [
            "loras://progress",
            "upscale://progress",
            "blueprints://progress",
            "prompt-tools://progress",
        ] {
            assert!(!names.iter().any(|n| n == old), "{old} is back");
        }
    }
}
