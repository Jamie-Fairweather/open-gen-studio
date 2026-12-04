//! Persistent Download Manager: SQLite-backed queue, pause/resume, shared ensure API.

mod api;
mod control;
mod plan;
mod runtime_job;
mod steps;
mod types;
mod worker;

pub(crate) const HISTORY_KEEP: i64 = 50;

pub use api::{cancel_job, clear_history, ensure, pause_job, resume_job, snapshot};
pub(crate) use api::{cancel_matching, download_dests, job_unfinished, unfinished_download_dests};
#[allow(unused_imports)]
pub use types::{
    DownloadJobView, DownloadSnapshot, DownloadSpec, DownloadStepView, EnsureOpts, EnsureResult,
    EnsureStatus,
};
pub use worker::{start_worker, worker_busy};
