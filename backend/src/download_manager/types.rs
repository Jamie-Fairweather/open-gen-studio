use crate::db::{DownloadKind, DownloadStatus, DownloadStepKind};
use crate::download::FileCheckProgress;
use crate::providers::ProviderKind;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

/// One Catalog row to install: what the screens ask `ensure_download` for, and what every
/// download job records (`download_jobs.spec_json`) and reports back as
/// `DownloadJobView.spec`. The `kind` tag has the same values as `DownloadKind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DownloadSpec {
    /// An Official or user Blueprint's models and custom nodes, by its list id.
    #[serde(rename = "blueprint")]
    Blueprint { id: String },
    /// One arch variant of a LoRA pack.
    #[serde(rename = "lora")]
    Lora {
        id: String,
        arch: crate::recipe::RecipeArch,
    },
    /// An upscale model by catalog id, or the Ultimate SD Upscale custom node (`usdu`).
    #[serde(rename = "upscale")]
    Upscale { id: String },
    /// A ControlNet model or a style reference's models, by catalog id.
    #[serde(rename = "control-model")]
    ControlModel { id: String },
    /// A custom node that ControlNet or style reference installs on first use, by its pin
    /// id (`controlnet_aux`, `ipadapter`).
    #[serde(rename = "custom-node")]
    CustomNode { id: String },
    /// The Prompt Tools model, asked for by any of its tool provider ids.
    #[serde(rename = "prompt-tools")]
    PromptTools { provider: String },
    /// The ComfyUI runtime.
    #[serde(rename = "runtime")]
    Runtime { engine: String },
}

impl DownloadSpec {
    /// What a job for this spec installs.
    pub fn kind(&self) -> DownloadKind {
        match self {
            Self::Blueprint { .. } => DownloadKind::Blueprint,
            Self::Lora { .. } => DownloadKind::Lora,
            Self::Upscale { .. } => DownloadKind::Upscale,
            Self::ControlModel { .. } => DownloadKind::ControlModel,
            Self::CustomNode { .. } => DownloadKind::CustomNode,
            Self::PromptTools { .. } => DownloadKind::PromptTools,
            Self::Runtime { .. } => DownloadKind::Runtime,
        }
    }
}

/// Stored as its JSON. A spec that doesn't parse is a read error, never a guess.
impl ToSql for DownloadSpec {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        serde_json::to_string(self)
            .map(ToSqlOutput::from)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
    }
}

impl FromSql for DownloadSpec {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        serde_json::from_str(value.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// How to queue a managed download. There is deliberately no "wait until done" option: a
/// command that blocked on a download would hold its thread for as long as the download runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnsureOpts {
    /// Skip the ready check and re-run install steps (e.g. GPU vendor change / Reinstall).
    /// HTTP steps still skip when the archive is already on disk (shown as done).
    #[serde(default)]
    pub force: bool,
}

/// What `ensure_download` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EnsureStatus {
    /// Already installed; no job was queued.
    Ready,
    /// A download job is in the queue (it may already be running or paused). Follow it by
    /// `job_id` on the download events.
    Queued,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnsureResult {
    pub status: EnsureStatus,
    pub job_id: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStepView {
    pub id: String,
    pub idx: i64,
    pub step_kind: DownloadStepKind,
    pub label: String,
    pub status: DownloadStatus,
    pub bytes_done: i64,
    pub bytes_total: Option<i64>,
    pub error: Option<String>,
    /// A file this step is checking against its pinned SHA-256 right now (a finished
    /// download, a file already on disk, the ComfyUI archive before Extract), and how far
    /// the check has got. `None` while no check runs.
    pub checking: Option<FileCheckProgress>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJobView {
    pub id: String,
    /// The Catalog row this job installs, as it was asked for (aliases already resolved).
    pub spec: DownloadSpec,
    pub title: String,
    /// `spec.kind`, kept for the screens that only sort jobs by kind.
    pub kind: DownloadKind,
    pub status: DownloadStatus,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub steps: Vec<DownloadStepView>,
    pub active_label: Option<String>,
    pub downloaded: i64,
    pub total: Option<i64>,
    /// Hosts the job's unfinished files come from that take an API key (Hugging Face,
    /// CivitAI), each once. Lets Downloads ask for a key only when a download needs it.
    pub providers: Vec<ProviderKind>,
}

/// `downloads://manager` event (and `list_downloads` result): the whole download queue.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
#[tauri_specta(event_name = "downloads://manager")]
pub struct DownloadSnapshot {
    /// The job the worker is running now (one at a time), if any.
    pub active: Option<DownloadJobView>,
    /// Paused jobs, in queue order. Each waits for Resume (or Install on its card).
    pub paused: Vec<DownloadJobView>,
    /// Jobs waiting their turn, in the order they will run.
    pub queued: Vec<DownloadJobView>,
    /// Finished jobs (done, failed, cancelled), newest first.
    pub history: Vec<DownloadJobView>,
}
