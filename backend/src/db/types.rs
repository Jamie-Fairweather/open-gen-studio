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

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub status: JobStatus,
    pub kind: String,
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
    pub metadata_json: String,
    pub created_at: i64,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJobRow {
    pub id: String,
    pub job_key: String,
    pub title: String,
    pub kind: String,
    pub status: String,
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
    pub step_kind: String,
    pub label: String,
    pub spec_json: String,
    pub status: String,
    pub bytes_done: i64,
    pub bytes_total: Option<i64>,
    pub error: Option<String>,
    pub updated_at: i64,
}
