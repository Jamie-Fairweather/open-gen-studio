use crate::media::MediaCategory;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Where a GPU job (generate or Prompt Tools) is in its life. `jobs.status` holds
/// [`JobStatus::as_str`], and every change is checked by [`JobStatus::can_transition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum JobStatus {
    /// Waiting for the GPU worker.
    Queued,
    /// The GPU worker is running it.
    Running,
    /// Stopped part-way (by the user, a data-folder move, or a quit or crash). Holds the GPU
    /// lane until it is resumed or cancelled.
    Paused,
    /// Finished and saved its output.
    Completed,
    /// Stopped with an error (a crash included).
    Failed,
    /// Cancelled by the user.
    Cancelled,
}

impl JobStatus {
    /// Value stored in `jobs.status`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// Parse the stored column; unknown values read as `Failed`, so they never run or hold
    /// the GPU lane.
    pub fn parse(s: &str) -> Self {
        match s {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "cancelled" => Self::Cancelled,
            _ => Self::Failed,
        }
    }

    /// The only rule for which status changes are allowed:
    ///
    /// - `queued` → `running` (the worker takes it) or `cancelled`
    /// - `running` → `completed`, `failed`, `cancelled` or `paused` (also at launch, for a job
    ///   a quit or crash interrupted)
    /// - `paused` → `queued` (resume) or `cancelled`
    /// - `completed`, `failed`, `cancelled` → nothing
    ///
    /// So a worker that finishes after Cancel can't mark the job completed, and Cancel on a
    /// finished job can't mark it cancelled.
    pub fn can_transition(self, to: Self) -> bool {
        use JobStatus::*;
        matches!(
            (self, to),
            (Queued, Running | Cancelled)
                | (Running, Completed | Failed | Cancelled | Paused)
                | (Paused, Queued | Cancelled)
        )
    }
}

/// Store an enum as its `as_str` text and read it back with `parse`. `total` enums parse
/// every text (unknown values fall back to a safe variant); `strict` enums only parse the
/// values the host ever wrote, and any other text is a read error.
macro_rules! sql_text_enum {
    ($ty:ty, total) => {
        sql_text_enum!(@to_sql $ty);
        impl rusqlite::types::FromSql for $ty {
            fn column_result(
                v: rusqlite::types::ValueRef<'_>,
            ) -> rusqlite::types::FromSqlResult<Self> {
                v.as_str().map(<$ty>::parse)
            }
        }
    };
    ($ty:ty, strict) => {
        sql_text_enum!(@to_sql $ty);
        impl rusqlite::types::FromSql for $ty {
            fn column_result(
                v: rusqlite::types::ValueRef<'_>,
            ) -> rusqlite::types::FromSqlResult<Self> {
                let s = v.as_str()?;
                <$ty>::parse(s).ok_or_else(|| {
                    rusqlite::types::FromSqlError::Other(
                        format!("unknown {} value: {s}", stringify!($ty)).into(),
                    )
                })
            }
        }
    };
    (@to_sql $ty:ty) => {
        impl rusqlite::types::ToSql for $ty {
            fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
                Ok(self.as_str().into())
            }
        }
    };
}

/// Lets the other `db` modules store their own enums the same way (`db::chat`).
pub(super) use sql_text_enum;

/// Which pipeline runs a GPU job (the `jobs.kind` column). Only the host writes job rows,
/// always with one of these, so any other text is a read error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum JobKind {
    /// Image generation from a Blueprint.
    Generate,
    /// Image to Prompt or Prompt Enhancer.
    PromptTools,
    /// Upscale (and optionally refine) an image already in the gallery.
    Upscale,
    /// Select by name: mask what a phrase names in the mask editor's picture.
    SelectMask,
    /// Remove background: save a copy of a gallery image with only its subject kept.
    RemoveBackground,
    /// One reply of Chat mode's language model. Hidden from History (the thread shows what
    /// the agent did); the pictures it asks for are ordinary jobs of the kinds above.
    Chat,
}

impl JobKind {
    /// Value stored in `jobs.kind` (the same text the screens get).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Generate => "generate",
            Self::PromptTools => "prompt-tools",
            Self::Upscale => "upscale",
            Self::SelectMask => "select-mask",
            Self::RemoveBackground => "remove-background",
            Self::Chat => "chat",
        }
    }

    /// Parse `jobs.kind`; `None` for a kind the worker can't run.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "generate" => Some(Self::Generate),
            "prompt-tools" => Some(Self::PromptTools),
            "upscale" => Some(Self::Upscale),
            "select-mask" => Some(Self::SelectMask),
            "remove-background" => Some(Self::RemoveBackground),
            "chat" => Some(Self::Chat),
            _ => None,
        }
    }
}

sql_text_enum!(JobKind, strict);

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub status: JobStatus,
    pub kind: JobKind,
    pub params_json: String,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Where the next page of a newest-first list starts: the sort key of the last row the
/// previous page returned. Treat it as opaque and send it back unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PageCursor {
    /// Timestamp the list sorts by (`created_at` for the gallery, `updated_at` for History).
    pub at: i64,
    /// SQLite `rowid`, which breaks ties between rows written in the same second.
    pub seq: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GalleryItem {
    pub id: String,
    pub job_id: Option<String>,
    pub path: String,
    pub thumbnail_path: Option<String>,
    /// Goes up each time the thumbnail file is written again. Thumbnail URLs carry it, so
    /// the screens load the new file instead of the webview's cached copy.
    pub thumbnail_rev: u32,
    pub metadata_json: String,
    pub created_at: i64,
    /// Starred by the user; the gallery can show only these.
    pub favorite: bool,
    /// The studio tab the row shows on: the category its metadata names, else the one its
    /// file type implies. Read from the DB, so every screen and filter agrees on it.
    pub category: MediaCategory,
}

/// Which gallery rows `list_gallery` returns. Every field narrows the list; the default
/// (all empty) lists every row. Each one is answered from an index, never a full scan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct GalleryFilter {
    /// Only rows of this studio tab.
    pub category: Option<MediaCategory>,
    /// Words the prompt must hold, each matched as the start of a word, in any order and
    /// any case ("red ca" finds "a red car"). Blank means any prompt.
    pub query: Option<String>,
    /// Only images made with this Blueprint id.
    pub blueprint_id: Option<String>,
    /// Only images saved at or after this time (unix seconds).
    pub since: Option<i64>,
    /// Only images saved before this time (unix seconds).
    pub until: Option<i64>,
    /// Only favourite images.
    pub favorites_only: bool,
    /// Show, keep only or hide the pictures Chat mode made (`gallery_items.chat_thread_id`).
    /// `None` shows them, like [`GalleryChatFilter::All`].
    pub chat: Option<GalleryChatFilter>,
}

/// What the gallery's "From chat" filter does with the pictures Chat mode made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum GalleryChatFilter {
    /// Chat pictures list with the rest (the default).
    #[default]
    All,
    /// Only pictures made in a chat.
    Only,
    /// Every picture except the ones made in a chat.
    Hide,
}

/// One Blueprint the gallery holds images from, for the gallery's Blueprint filter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GalleryBlueprint {
    /// Blueprint id the images store (it may no longer be installed).
    pub id: String,
    /// Blueprint name saved with its newest image.
    pub name: String,
    /// The category of its newest image (`gallery_items.category`).
    pub category: MediaCategory,
    /// How many gallery images it made.
    pub count: u32,
}

/// Whether the runtime files on disk are usable. Only `failed` / `installing` gate the studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum RuntimeInstallState {
    /// Files are in place; the runtime can be started.
    Installed,
    /// A runtime download job is running (or paused) and may be wiping the folder.
    Installing,
    /// The last install job failed; `RuntimeInstall::error` says why.
    Failed,
}

impl RuntimeInstallState {
    /// Value stored in `runtime_installs.install_state`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Installing => "installing",
            Self::Failed => "failed",
        }
    }

    /// Parse the stored column; unknown values read as `Failed` so they never pass as usable.
    pub fn parse(s: &str) -> Self {
        match s {
            "installed" => Self::Installed,
            "installing" => Self::Installing,
            _ => Self::Failed,
        }
    }
}

/// ComfyUI process state. Kept apart from install state so a failed start never looks like a broken install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum RuntimeStatus {
    /// Not running (never started, stopped, or the last start failed).
    Stopped,
    /// Spawned and waiting for `/system_stats`.
    Starting,
    /// Healthy.
    Running,
}

impl RuntimeStatus {
    /// Value stored in `runtime_installs.status`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Running => "running",
        }
    }

    /// Parse the stored column; unknown values read as `Stopped`.
    pub fn parse(s: &str) -> Self {
        match s {
            "starting" => Self::Starting,
            "running" => Self::Running,
            _ => Self::Stopped,
        }
    }
}

/// One installed runtime engine (ComfyUI): install state plus a separate process state.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInstall {
    pub id: String,
    pub engine: String,
    pub version: String,
    pub install_path: String,
    /// Port of the latest launch, for display only. ComfyUI gets a free port each launch;
    /// code that talks to it reads the live port from the process state, never from here.
    pub port: Option<i64>,
    pub install_state: RuntimeInstallState,
    pub status: RuntimeStatus,
    /// Why the last install failed. Only set while `install_state` is `failed`.
    pub error: Option<String>,
    /// Why ComfyUI went down without being stopped: a failed start, or a crash after it was
    /// running. Cleared by the next start; never gates the studio.
    pub last_start_error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl RuntimeInstall {
    /// `Ok` when the install can run jobs or be started.
    ///
    /// # Errors
    /// A user-facing reason when there is no install path, an install is running, or it failed.
    pub fn ensure_installed(&self) -> Result<(), String> {
        match self.install_state {
            RuntimeInstallState::Installing => {
                Err("ComfyUI is being installed - wait for it to finish (see Downloads)".into())
            }
            RuntimeInstallState::Failed => {
                Err("ComfyUI install failed - open Settings to reinstall".into())
            }
            RuntimeInstallState::Installed if self.install_path.is_empty() => {
                Err("ComfyUI install is not ready - open Settings".into())
            }
            RuntimeInstallState::Installed => Ok(()),
        }
    }
}

/// Where a download job or one of its steps is (`download_jobs.status`,
/// `download_steps.status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DownloadStatus {
    /// Waiting for the download worker.
    Queued,
    /// The worker is running it.
    Running,
    /// Stopped by the user or a data-folder move; Resume queues it again.
    Paused,
    /// Finished.
    Done,
    /// Failed; the row's `error` says why.
    Error,
    /// Cancelled by the user.
    Cancelled,
}

impl DownloadStatus {
    /// Value stored in the `status` column (the same text the screens get).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Error => "error",
            Self::Cancelled => "cancelled",
        }
    }

    /// Parse the stored column; unknown values read as `Error`, so they never run.
    pub fn parse(s: &str) -> Self {
        match s {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "paused" => Self::Paused,
            "done" => Self::Done,
            "cancelled" => Self::Cancelled,
            _ => Self::Error,
        }
    }

    /// `done`, `error` or `cancelled`: the job is in history and never runs again.
    pub fn is_finished(self) -> bool {
        matches!(self, Self::Done | Self::Error | Self::Cancelled)
    }
}

sql_text_enum!(DownloadStatus, total);

/// What a download job installs (`download_jobs.kind`): one per `DownloadSpec` variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum DownloadKind {
    /// An Official or user Blueprint's models and custom nodes.
    Blueprint,
    /// One arch variant of a LoRA pack.
    Lora,
    /// An upscale model or upscale custom node.
    Upscale,
    /// A ControlNet model or a style reference's models.
    ControlModel,
    /// A custom node ControlNet or style reference installs on first use.
    CustomNode,
    /// The Prompt Tools model and its Python packages.
    PromptTools,
    /// The ComfyUI runtime.
    Runtime,
}

impl DownloadKind {
    /// Value stored in `download_jobs.kind` (the same text the screens get).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blueprint => "blueprint",
            Self::Lora => "lora",
            Self::Upscale => "upscale",
            Self::ControlModel => "control-model",
            Self::CustomNode => "custom-node",
            Self::PromptTools => "prompt-tools",
            Self::Runtime => "runtime",
        }
    }

    /// Parse `download_jobs.kind`; `None` for text no build ever wrote.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "blueprint" => Some(Self::Blueprint),
            "lora" => Some(Self::Lora),
            "upscale" => Some(Self::Upscale),
            "control-model" => Some(Self::ControlModel),
            "custom-node" => Some(Self::CustomNode),
            "prompt-tools" => Some(Self::PromptTools),
            "runtime" => Some(Self::Runtime),
            _ => None,
        }
    }
}

sql_text_enum!(DownloadKind, strict);

/// How the download worker runs one step (`download_steps.step_kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub enum DownloadStepKind {
    /// A file transfer, with byte progress.
    #[serde(rename = "http")]
    Http,
    /// Install a pinned custom node.
    #[serde(rename = "git_node")]
    GitNode,
    /// A pip install.
    #[serde(rename = "pip")]
    Pip,
    /// Other install work (extract, configure, custom nodes, …), with no byte progress.
    #[serde(rename = "action")]
    Action,
}

impl DownloadStepKind {
    /// Value stored in `download_steps.step_kind` (the same text the screens get).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::GitNode => "git_node",
            Self::Pip => "pip",
            Self::Action => "action",
        }
    }

    /// Parse `download_steps.step_kind`; `None` for text no build ever wrote.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "http" => Some(Self::Http),
            "git_node" => Some(Self::GitNode),
            "pip" => Some(Self::Pip),
            "action" => Some(Self::Action),
            _ => None,
        }
    }
}

sql_text_enum!(DownloadStepKind, strict);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJobRow {
    pub id: String,
    /// The Catalog row's key (see `download_manager::catalog`): at most one unfinished job
    /// per key. Only the host reads it; the screens get `spec`.
    pub job_key: String,
    pub title: String,
    /// What the job installs (`spec_json`; `kind` holds `spec.kind()`).
    pub spec: crate::download_manager::DownloadSpec,
    pub status: DownloadStatus,
    pub error: Option<String>,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStepRow {
    pub id: String,
    pub job_id: String,
    pub idx: i64,
    pub step_kind: DownloadStepKind,
    pub label: String,
    pub spec_json: String,
    pub status: DownloadStatus,
    pub bytes_done: i64,
    pub bytes_total: Option<i64>,
    pub error: Option<String>,
    pub updated_at: i64,
}
