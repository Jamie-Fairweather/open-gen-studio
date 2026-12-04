//! What commands do to GPU jobs: enqueue, cancel, pause, resume, reorder and clear. Each one
//! is a checked status change in the DB plus a wake-up for the worker, and each sends the
//! typed `jobs://…` events for what changed.

use super::lane::global;
use super::queue::{display_order, reordered_queue, restore_plan, JobKind};
use super::summary::{label_for_job_cached, summarize_params};
use crate::comfy;
use crate::commands::AppState;
use crate::db::{Db, Job, JobStatus, RuntimeInstall, Transition};
use crate::generate;
use crate::ipc::{JobHistoryChanged, JobProgress, JobQueueItem, JobQueueSnapshot, JobUpdated};
use crate::relocating;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

const CANCELLED_BY_USER: &str = "Cancelled by user";

/// The one "can ComfyUI run jobs?" check, used when a job is queued and again when it starts.
///
/// # Errors
/// A user-facing reason when ComfyUI is not installed or its install is not usable.
pub(super) fn installed_runtime(db: &Mutex<Db>) -> Result<RuntimeInstall, String> {
    let runtime = lock_db(db)?
        .get_runtime_by_engine(comfy::ENGINE)?
        .ok_or_else(|| "ComfyUI is not installed - open Settings to install".to_string())?;
    runtime.ensure_installed()?;
    Ok(runtime)
}

fn lock_db(db: &Mutex<Db>) -> Result<MutexGuard<'_, Db>, String> {
    db.lock().map_err(|e| e.to_string())
}

/// Queue chip labels by job id. Blueprint names come from disk, so each is looked up once.
fn labels() -> MutexGuard<'static, HashMap<String, String>> {
    static LABELS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    LABELS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Tell the frontend that finished jobs changed (History reloads).
pub fn emit_history_changed(app: &AppHandle) {
    let _ = JobHistoryChanged.emit(app);
}

/// Queue a new job at the back of the GPU queue and wake the worker. `label` names it on
/// the queue chip.
///
/// # Errors
/// While the data folder moves, when ComfyUI can't run jobs, or on a DB error.
pub fn enqueue(
    app: &AppHandle,
    kind: JobKind,
    params_json: &str,
    label: String,
) -> Result<Job, String> {
    relocating::ensure_not_relocating()?;
    let state = app.state::<AppState>();
    installed_runtime(&state.db)?;
    let job = lock_db(&state.db)?.create_job(kind.as_str(), params_json)?;
    labels().insert(job.id.clone(), label);
    let _ = JobUpdated(job.clone()).emit(app);
    emit_snapshot(app);
    global().wake();
    Ok(job)
}

fn transition(
    state: &AppState,
    id: &str,
    to: JobStatus,
    error: Option<&str>,
) -> Result<Transition, String> {
    lock_db(&state.db)?.transition_job(id, to, error)
}

/// Stop ComfyUI's current prompt. `/interrupt` is global, so only call this for the job the
/// worker is running, and only on the ComfyUI we spawned.
fn interrupt_comfy(state: &AppState) {
    if let Ok(Some(port)) = comfy::live_port(&state.processes) {
        let _ = generate::interrupt(port);
    }
}

/// Cancel a queued, running or paused job. A job that already finished is returned as it
/// is: Cancel never rewrites a finished job.
///
/// # Errors
/// When the job does not exist, or on a DB error.
pub fn cancel(app: &AppHandle, id: &str) -> Result<Job, String> {
    let state = app.state::<AppState>();
    let (from, job) = match transition(&state, id, JobStatus::Cancelled, Some(CANCELLED_BY_USER))? {
        Transition::Refused(job) => return Ok(job),
        Transition::Moved { from, job } => (from, job),
    };
    // A waiting or paused job has no live run, so ComfyUI's current prompt is left alone.
    if from == JobStatus::Running && global().cancel_running(id) {
        interrupt_comfy(&state);
    }
    let _ = JobUpdated(job.clone()).emit(app);
    emit_history_changed(app);
    let _ = JobProgress::new(id, "cancelled", "Cancelled").emit(app);
    emit_snapshot(app);
    // A cancelled paused job no longer holds the lane.
    global().wake();
    Ok(job)
}

/// Pause the running job. It stays first in the queue and holds the lane until resumed.
/// Pausing a job that is already paused returns it unchanged.
///
/// # Errors
/// When the job is not running, does not exist, or on a DB error.
pub fn pause(app: &AppHandle, id: &str) -> Result<Job, String> {
    let state = app.state::<AppState>();
    let job = match transition(&state, id, JobStatus::Paused, None)? {
        Transition::Refused(job) if job.status == JobStatus::Paused => return Ok(job),
        Transition::Refused(_) => return Err("only the running job can be paused".into()),
        Transition::Moved { job, .. } => job,
    };
    if global().cancel_running(id) {
        interrupt_comfy(&state);
    }
    let _ = JobUpdated(job.clone()).emit(app);
    let _ = JobProgress::new(id, "paused", "Paused").emit(app);
    emit_snapshot(app);
    Ok(job)
}

/// Pause whatever job the worker is running (before a data-folder move). Returns its id when
/// one was paused.
pub fn pause_running(app: &AppHandle) -> Option<String> {
    let id = global().running_id()?;
    match pause(app, &id) {
        Ok(job) if job.status == JobStatus::Paused => Some(id),
        // It finished (or was cancelled) in the meantime: nothing to resume later.
        _ => None,
    }
}

/// Put a paused job back at the front of the queue and wake the worker.
///
/// # Errors
/// While the data folder moves, when the job is not paused or does not exist, or on a DB
/// error.
pub fn resume(app: &AppHandle, id: &str) -> Result<Job, String> {
    relocating::ensure_not_relocating()?;
    let state = app.state::<AppState>();
    let job = {
        let db = lock_db(&state.db)?;
        match db.transition_job(id, JobStatus::Queued, None)? {
            Transition::Refused(_) => return Err("job is not paused".into()),
            Transition::Moved { job, .. } => {
                db.move_job_to_front(id)?;
                job
            }
        }
    };
    let _ = JobUpdated(job.clone()).emit(app);
    emit_snapshot(app);
    global().wake();
    Ok(job)
}

/// Reorder the waiting jobs. `ordered_ids` must be every queued job, each once. The order is
/// stored for the whole queue, the running or paused job included.
///
/// # Errors
/// When `ordered_ids` is not the waiting jobs, or on a DB error.
pub fn reorder(app: &AppHandle, ordered_ids: &[String]) -> Result<JobQueueSnapshot, String> {
    let state = app.state::<AppState>();
    {
        let db = lock_db(&state.db)?;
        let order = reordered_queue(&db.list_active_jobs()?, ordered_ids)?;
        db.set_queue_orders(&order)?;
    }
    let snap = snapshot(app)?;
    let _ = snap.emit(app);
    Ok(snap)
}

/// Cancel every queued, running and paused job.
///
/// # Errors
/// On a DB error.
pub fn cancel_all(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    // All rows change under one DB lock, so the worker can't start the next job in between.
    let cancelled: Vec<Job> = {
        let db = lock_db(&state.db)?;
        let mut cancelled = Vec::new();
        for job in db.list_active_jobs()? {
            if let Transition::Moved { job, .. } =
                db.transition_job(&job.id, JobStatus::Cancelled, Some(CANCELLED_BY_USER))?
            {
                cancelled.push(job);
            }
        }
        cancelled
    };
    if let Some(running) = global().running_id() {
        if cancelled.iter().any(|j| j.id == running) && global().cancel_running(&running) {
            interrupt_comfy(&state);
        }
    }
    // One empty snapshot first, so no "next job is running" flashes up.
    emit_snapshot(app);
    for job in &cancelled {
        let _ = JobUpdated(job.clone()).emit(app);
        let _ = JobProgress::new(&job.id, "cancelled", "Cancelled").emit(app);
    }
    if !cancelled.is_empty() {
        emit_history_changed(app);
    }
    global().wake();
    Ok(())
}

/// The GPU queue as the frontend shows it, read from the DB.
///
/// # Errors
/// On a DB error.
pub fn snapshot(app: &AppHandle) -> Result<JobQueueSnapshot, String> {
    let state = app.state::<AppState>();
    let jobs = display_order(lock_db(&state.db)?.list_active_jobs()?);
    let mut labels = labels();
    labels.retain(|id, _| jobs.iter().any(|j| &j.id == id));
    let mut blueprint_names = HashMap::new();
    let items = jobs
        .into_iter()
        .map(|job| {
            let label = labels
                .entry(job.id.clone())
                .or_insert_with(|| label_for_job_cached(app, &job, &mut blueprint_names))
                .clone();
            let (prompt, meta) = summarize_params(&job.kind, &job.params_json);
            JobQueueItem {
                job_id: job.id,
                kind: job.kind,
                label,
                status: job.status,
                prompt,
                meta,
            }
        })
        .collect();
    Ok(JobQueueSnapshot { items })
}

/// Send the current queue on `jobs://queue`.
pub(super) fn emit_snapshot(app: &AppHandle) {
    match snapshot(app) {
        Ok(snap) => {
            let _ = snap.emit(app);
        }
        Err(e) => log::warn!("GPU queue snapshot: {e}"),
    }
}

/// At launch, before the worker starts: a job a quit or crash interrupted comes back paused
/// instead of running again by itself, and only one job stays paused (see
/// [`restore_plan`]).
///
/// # Errors
/// On a DB error.
pub fn restore_on_startup(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let db = lock_db(&state.db)?;
    restore_jobs(&db)
}

fn restore_jobs(db: &Db) -> Result<(), String> {
    let active = db.list_active_jobs()?;
    let statuses: Vec<JobStatus> = active.iter().map(|j| j.status).collect();
    for (job, target) in active.iter().zip(restore_plan(&statuses)) {
        let mut path = Vec::new();
        if job.status == JobStatus::Running {
            path.push(JobStatus::Paused);
        }
        if target == JobStatus::Queued && job.status != JobStatus::Queued {
            path.push(JobStatus::Queued);
        }
        for to in path {
            if let Transition::Refused(now) = db.transition_job(&job.id, to, None)? {
                log::warn!(
                    "restore job {}: {} -> {} refused",
                    job.id,
                    now.status.as_str(),
                    to.as_str()
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::{temp_db, walk};

    fn status(db: &Db, id: &str) -> JobStatus {
        db.get_job(id).unwrap().unwrap().status
    }

    #[test]
    fn launch_restores_the_interrupted_job_as_paused_and_nothing_starts() {
        let t = temp_db();
        let running = t.db.create_job("generate", "{}").unwrap().id;
        let waiting = t.db.create_job("generate", "{}").unwrap().id;
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, running);
        // The app quits or crashes here.

        restore_jobs(&t.db).unwrap();
        assert_eq!(status(&t.db, &running), JobStatus::Paused);
        assert_eq!(status(&t.db, &waiting), JobStatus::Queued);
        assert!(
            t.db.start_next_job().unwrap().is_none(),
            "the paused job holds the lane, so nothing re-runs by itself"
        );
    }

    #[test]
    fn launch_keeps_the_stored_order_including_the_running_job() {
        let t = temp_db();
        let a = t.db.create_job("generate", "{}").unwrap().id;
        let b = t.db.create_job("generate", "{}").unwrap().id;
        let c = t.db.create_job("generate", "{}").unwrap().id;
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, a);
        let order =
            reordered_queue(&t.db.list_active_jobs().unwrap(), &[c.clone(), b.clone()]).unwrap();
        t.db.set_queue_orders(&order).unwrap();

        restore_jobs(&t.db).unwrap();
        let shown: Vec<String> = display_order(t.db.list_active_jobs().unwrap())
            .into_iter()
            .map(|j| j.id)
            .collect();
        assert_eq!(shown, vec![a.clone(), c.clone(), b]);

        // Resume picks the interrupted job up first, then the reordered queue.
        walk(&t.db, &a, &[JobStatus::Queued]);
        t.db.move_job_to_front(&a).unwrap();
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, a);
        walk(&t.db, &a, &[JobStatus::Completed]);
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, c);
    }

    #[test]
    fn launch_requeues_extra_paused_jobs() {
        let t = temp_db();
        let first = t.db.create_job("generate", "{}").unwrap().id;
        let second = t.db.create_job("generate", "{}").unwrap().id;
        for id in [&first, &second] {
            walk(&t.db, id, &[JobStatus::Running, JobStatus::Paused]);
        }
        restore_jobs(&t.db).unwrap();
        assert_eq!(status(&t.db, &first), JobStatus::Paused);
        assert_eq!(status(&t.db, &second), JobStatus::Queued);
    }
}
