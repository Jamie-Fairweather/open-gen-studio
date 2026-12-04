//! The Run / Pause / Cancel control of each job the worker has taken, by job id, and the
//! pause / resume / cancel requests that act on a job.
//!
//! A job's control is registered *before* the worker claims the job and dropped only after
//! the job's final status is written, so while a row reads `running` its control is here.
//! Requests read the row and act under the library lock, and the worker claims with a
//! conditional update under the same lock: a request either lands on the queued row (and the
//! claim then fails) or finds the job running and signals its control. It is never lost.

use super::types::DownloadSpec;
use crate::db::{Db, DownloadStatus};
use crate::download::JobControl;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use super::HISTORY_KEEP;

static RUNNING: LazyLock<Mutex<HashMap<String, JobControl>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn running() -> std::sync::MutexGuard<'static, HashMap<String, JobControl>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps a job's control registered until dropped.
pub(crate) struct Registered(String);

impl Drop for Registered {
    fn drop(&mut self) {
        running().remove(&self.0);
    }
}

/// Register `control` as the control of `job_id` until the returned guard drops.
pub(crate) fn register(job_id: &str, control: &JobControl) -> Registered {
    running().insert(job_id.to_string(), control.clone());
    Registered(job_id.to_string())
}

/// The control of `job_id`, while the worker has the job.
fn control_of(job_id: &str) -> Option<JobControl> {
    running().get(job_id).cloned()
}

/// What a request changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Requested {
    /// The job is running: its worker was told and records the outcome itself.
    Signalled,
    /// The stored row was updated now (a queued or paused job).
    Settled {
        /// What the job installs.
        spec: DownloadSpec,
    },
    /// Nothing to do in the job's current state.
    Unchanged,
}

fn job_or_err(db: &Db, job_id: &str) -> Result<crate::db::DownloadJobRow, String> {
    db.get_download_job(job_id)?
        .ok_or_else(|| "download job not found".to_string())
}

/// Pause `job_id`: a running job stops at its next check (keeping finished steps and its
/// `.part` files); a queued job is parked until resumed.
///
/// # Errors
/// The job does not exist, or the library could not be read or written.
pub(crate) fn request_pause(db: &Db, job_id: &str) -> Result<Requested, String> {
    let job = job_or_err(db, job_id)?;
    match job.status {
        DownloadStatus::Running => {
            if let Some(control) = control_of(job_id) {
                control.pause();
            }
            Ok(Requested::Signalled)
        }
        DownloadStatus::Queued => {
            db.update_download_job_status(job_id, DownloadStatus::Paused, None)?;
            Ok(Requested::Settled { spec: job.spec })
        }
        _ => Ok(Requested::Unchanged),
    }
}

/// Put a paused job back in the queue; its paused steps run again from where they stopped.
///
/// # Errors
/// The job does not exist, or the library could not be read or written.
pub(crate) fn request_resume(db: &Db, job_id: &str) -> Result<Requested, String> {
    let job = job_or_err(db, job_id)?;
    if job.status != DownloadStatus::Paused {
        return Ok(Requested::Unchanged);
    }
    db.update_download_job_status(job_id, DownloadStatus::Queued, None)?;
    for step in db.list_download_steps(job_id)? {
        if step.status == DownloadStatus::Paused {
            db.update_download_step_status(&step.id, DownloadStatus::Queued, None, None, None)?;
        }
    }
    Ok(Requested::Settled { spec: job.spec })
}

/// Cancel `job_id`: a running job stops at its next check; a queued or paused job is marked
/// cancelled now, with every unfinished step.
///
/// # Errors
/// The job does not exist, or the library could not be read or written.
pub(crate) fn request_cancel(db: &Db, job_id: &str) -> Result<Requested, String> {
    let job = job_or_err(db, job_id)?;
    match job.status {
        DownloadStatus::Running => {
            if let Some(control) = control_of(job_id) {
                control.cancel();
            }
            Ok(Requested::Signalled)
        }
        DownloadStatus::Queued | DownloadStatus::Paused => {
            mark_cancelled(db, job_id)?;
            Ok(Requested::Settled { spec: job.spec })
        }
        _ => Ok(Requested::Unchanged),
    }
}

/// Mark `job_id` and its unfinished steps cancelled, then prune history.
pub(crate) fn mark_cancelled(db: &Db, job_id: &str) -> Result<(), String> {
    db.update_download_job_status(job_id, DownloadStatus::Cancelled, Some("cancelled"))?;
    for step in db.list_download_steps(job_id)? {
        if !step.status.is_finished() {
            db.update_download_step_status(
                &step.id,
                DownloadStatus::Cancelled,
                Some("cancelled"),
                None,
                None,
            )?;
        }
    }
    let _ = db.prune_download_history(HISTORY_KEEP);
    Ok(())
}
