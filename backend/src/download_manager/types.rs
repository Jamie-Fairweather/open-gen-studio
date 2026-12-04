use crate::db::{DownloadKind, DownloadStatus, DownloadStepKind};
use crate::providers::ProviderKind;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DownloadSpec {
    #[serde(rename = "blueprint")]
    Blueprint { id: String },
    #[serde(rename = "lora")]
    Lora {
        id: String,
        arch: crate::recipe::RecipeArch,
    },
    #[serde(rename = "upscale")]
    Upscale { id: String },
    #[serde(rename = "promptTools")]
    PromptTools { provider: String },
    #[serde(rename = "runtime")]
    Runtime { engine: String },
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
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJobView {
    pub id: String,
    pub job_key: String,
    pub title: String,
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
