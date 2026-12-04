//! Persistent Download Manager: SQLite-backed queue, pause/resume, shared ensure API.
//! What each Catalog row installs, and how, lives in [`catalog`].

mod api;
mod catalog;
mod control;
mod plan;
mod runtime_job;
mod steps;
mod types;
mod worker;

pub(crate) const HISTORY_KEEP: i64 = 50;

pub use api::{cancel_job, clear_history, ensure, pause_job, resume_job, snapshot, uninstall};
pub(crate) use api::{
    cancel_matching, download_dests, job_unfinished, unfinished_download_dests, unfinished_specs,
};
pub use types::{DownloadSnapshot, DownloadSpec, EnsureOpts, EnsureResult};
pub use worker::{start_worker, worker_busy};
