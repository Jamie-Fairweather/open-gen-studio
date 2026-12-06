//! What commands do to GPU jobs: enqueue, cancel, pause, resume, reorder and clear. Each one
//! is a checked status change in the DB plus a wake-up for the worker, and each sends the
//! typed `jobs://…` events for what changed.
//!
//! The running job is the exception: Pause and Cancel only ask it to stop (its
//! [`CancelToken`] plus a ComfyUI interrupt). It stays `running`, and keeps the lane, until its
//! work returns; the worker then records `paused`, `cancelled` or, for a pause that came too
//! late, `completed`. So the next job never starts while the old run is still going.

use super::lane::{global, CancelToken, Lane};
use super::queue::{display_order, moved_queue, restore_plan};
use super::summary::{generate_batch, job_chat_ref, label_for_job_cached, summarize_params};
use crate::chat::events::{self as chat_events, ChatJobEnding};
use crate::comfy;
use crate::commands::AppState;
use crate::db::JobKind;
use crate::db::{Db, Job, JobStatus, RuntimeInstall, Transition};
use crate::generate;
use crate::ipc::{
    JobHistoryChanged, JobProgress, JobQueueItem, JobQueueSnapshot, JobStage, JobStopRequest,
    JobUpdated,
};
use crate::relocating;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// The message a cancelled job keeps.
pub(super) const CANCELLED_BY_USER: &str = "Cancelled by user";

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
    enqueue_at(app, label, |db| Ok(vec![db.create_job(kind, params_json)?]))?
        .pop()
        .ok_or_else(|| "no job was queued".to_string())
}

/// Queue a new job first in line: right after the job holding the lane (running or paused),
/// ahead of every waiting job, and wake the worker. Chat's steps go here, so a turn never
/// waits behind an Image-mode batch; the batch carries on afterwards. Each call goes first;
/// several jobs that must keep their order go through [`enqueue_all_next`].
///
/// # Errors
/// While the data folder moves, when ComfyUI can't run jobs, or on a DB error.
pub fn enqueue_next(
    app: &AppHandle,
    kind: JobKind,
    params_json: &str,
    label: String,
) -> Result<Job, String> {
    enqueue_all_next(app, kind, &[params_json], label)?
        .pop()
        .ok_or_else(|| "no job was queued".to_string())
}

/// [`enqueue_next`] for several jobs at once (a chat batch): they go first in line together,
/// in the order given, under one DB lock, so the worker can't start one before the rest are
/// in place. All of them are queued or none.
///
/// # Errors
/// While the data folder moves, when ComfyUI can't run jobs, or on a DB error.
pub fn enqueue_all_next(
    app: &AppHandle,
    kind: JobKind,
    params_json: &[&str],
    label: String,
) -> Result<Vec<Job>, String> {
    enqueue_at(app, label, |db| db.create_jobs_next(kind, params_json))
}

/// The body of [`enqueue`] and [`enqueue_all_next`]: `create` inserts the jobs' rows, under
/// the DB lock, once the queue can take jobs.
fn enqueue_at(
    app: &AppHandle,
    label: String,
    create: impl FnOnce(&Db) -> Result<Vec<Job>, String>,
) -> Result<Vec<Job>, String> {
    relocating::ensure_not_relocating()?;
    let state = app.state::<AppState>();
    installed_runtime(&state.db)?;
    let jobs = create(&*lock_db(&state.db)?)?;
    for job in &jobs {
        labels().insert(job.id.clone(), label.clone());
        let _ = JobUpdated::new(job.clone()).emit(app);
    }
    emit_snapshot(app);
    global().wake();
    Ok(jobs)
}

/// Stop ComfyUI's current prompt. `/interrupt` is global, so only call this for the job the
/// worker is running, and only on the ComfyUI we spawned.
fn interrupt_comfy(state: &AppState) {
    if let Ok(Some(port)) = comfy::live_port(&state.processes) {
        let _ = generate::interrupt(port);
    }
}

/// What Pause or Cancel did to one job.
#[derive(Debug)]
enum StopOutcome {
    /// The running job was asked to stop. It stays `running`, and keeps the lane, until its
    /// worker confirms it stopped and records how it ended. The request is what the job is
    /// now doing: a Pause asked after a Cancel stays a Cancel.
    Asked(Job, JobStopRequest),
    /// A job with no live run (waiting or paused) changed status right away.
    Moved(Job),
    /// Nothing to do: the job already finished, or is already paused. The row as it is.
    Unchanged(Job),
}

/// Ask the running job `id` to pause or cancel, if it is the running job. Runs under the lane
/// lock (see [`Lane::with_running`]); `None` when `id` is not the running job.
fn ask_running(
    running: Option<(&str, &CancelToken)>,
    db: &Mutex<Db>,
    id: &str,
    request: JobStopRequest,
) -> Result<Option<StopOutcome>, String> {
    let Some((running_id, token)) = running.filter(|(running_id, _)| *running_id == id) else {
        return Ok(None);
    };
    let job = lock_db(db)?
        .get_job(running_id)?
        .ok_or_else(|| format!("job not found: {id}"))?;
    // The worker already recorded how it ended and is about to free the lane.
    if job.status != JobStatus::Running {
        return Ok(Some(StopOutcome::Unchanged(job)));
    }
    match request {
        JobStopRequest::Pause => token.pause(),
        JobStopRequest::Cancel => token.cancel(),
    }
    Ok(Some(StopOutcome::Asked(
        job,
        token.request().unwrap_or(request),
    )))
}

/// Cancel `id`: the running job is asked to stop (the worker records `cancelled` once it has),
/// a waiting or paused job is cancelled at once. Decided under the lane lock, so the worker
/// can't start a waiting job between the check and the change.
fn cancel_in(lane: &Lane, db: &Mutex<Db>, id: &str) -> Result<StopOutcome, String> {
    lane.with_running(|running| {
        if let Some(outcome) = ask_running(running, db, id, JobStopRequest::Cancel)? {
            return Ok(outcome);
        }
        Ok(
            match lock_db(db)?.transition_job(id, JobStatus::Cancelled, Some(CANCELLED_BY_USER))? {
                Transition::Moved { job, .. } => StopOutcome::Moved(job),
                Transition::Refused(job) => StopOutcome::Unchanged(job),
            },
        )
    })
}

/// Pause `id`, which must be the running job: it is asked to stop, and the worker parks it as
/// `paused` only if its work really stopped. A job that is already paused is left alone.
fn pause_in(lane: &Lane, db: &Mutex<Db>, id: &str) -> Result<StopOutcome, String> {
    lane.with_running(|running| {
        if let Some(outcome) = ask_running(running, db, id, JobStopRequest::Pause)? {
            return Ok(outcome);
        }
        let job = lock_db(db)?
            .get_job(id)?
            .ok_or_else(|| format!("job not found: {id}"))?;
        if job.status == JobStatus::Paused {
            Ok(StopOutcome::Unchanged(job))
        } else {
            Err("only the running job can be paused".into())
        }
    })
}

/// Resume `id`: a paused job becomes the first queued job in one DB transaction, before the
/// worker is woken, so the job that waited behind it can't take the lane first.
fn resume_in(lane: &Lane, db: &Mutex<Db>, id: &str) -> Result<Job, String> {
    let requeued = lock_db(db)?.requeue_at_front(id)?;
    match requeued {
        Transition::Moved { job, .. } => Ok(job),
        Transition::Refused(job)
            if job.status == JobStatus::Running && lane.stop_request(id).is_some() =>
        {
            Err("the job is still stopping - resume it once it shows as paused".into())
        }
        Transition::Refused(_) => Err("job is not paused".into()),
    }
}

/// Clear the queue. With `waiting_only`, cancel just the waiting jobs and leave the job holding
/// the lane (running or paused) alone. Otherwise cancel every job: waiting and paused jobs at
/// once, the running job by asking it to stop. Returns the running job when it was asked, and
/// the jobs cancelled at once. Decided under the lane lock, so no waiting job starts midway.
fn clear_in(
    lane: &Lane,
    db: &Mutex<Db>,
    waiting_only: bool,
) -> Result<(Option<Job>, Vec<Job>), String> {
    lane.with_running(|running| {
        let active = lock_db(db)?.list_active_jobs()?;
        let mut asked = None;
        let mut cancelled = Vec::new();
        for job in active {
            if waiting_only && job.status != JobStatus::Queued {
                continue;
            }
            if let Some(outcome) = ask_running(running, db, &job.id, JobStopRequest::Cancel)? {
                if let StopOutcome::Asked(job, _) = outcome {
                    asked = Some(job);
                }
                continue;
            }
            let moved = lock_db(db)?.transition_job(
                &job.id,
                JobStatus::Cancelled,
                Some(CANCELLED_BY_USER),
            )?;
            if let Transition::Moved { job, .. } = moved {
                cancelled.push(job);
            }
        }
        Ok((asked, cancelled))
    })
}

/// After the running job was asked to stop: interrupt ComfyUI, then show "Pausing…" /
/// "Cancelling…" on the job.
fn announce_stopping(app: &AppHandle, job: &Job, request: JobStopRequest) {
    signal_stopping(app, job, request);
    emit_snapshot(app);
}

/// [`announce_stopping`] without the queue snapshot, for callers that send their own.
fn signal_stopping(app: &AppHandle, job: &Job, request: JobStopRequest) {
    interrupt_comfy(&app.state::<AppState>());
    let progress = match request {
        JobStopRequest::Pause => JobProgress::new(job, JobStage::Pausing, "Pausing…"),
        JobStopRequest::Cancel => JobProgress::new(job, JobStage::Cancelling, "Cancelling…"),
    };
    let _ = progress.emit(app);
}

/// Cancel a queued, running or paused job. A waiting or paused job is cancelled at once; the
/// running job keeps the lane until its worker has stopped, and is then recorded as
/// cancelled. A job that already finished is returned as it is: Cancel never rewrites a
/// finished job.
///
/// # Errors
/// When the job does not exist, or on a DB error.
pub fn cancel(app: &AppHandle, id: &str) -> Result<Job, String> {
    let state = app.state::<AppState>();
    match cancel_in(global(), &state.db, id)? {
        StopOutcome::Asked(job, request) => {
            announce_stopping(app, &job, request);
            Ok(job)
        }
        StopOutcome::Moved(job) => {
            let _ = JobUpdated::new(job.clone()).emit(app);
            emit_history_changed(app);
            let _ = JobProgress::new(&job, JobStage::Cancelled, "Cancelled").emit(app);
            // A waiting or paused job never reaches the runner, which tells the chat channel
            // for the rest.
            chat_events::job_ended(&job, ChatJobEnding::Cancelled);
            emit_snapshot(app);
            // A cancelled paused job no longer holds the lane.
            global().wake();
            Ok(job)
        }
        StopOutcome::Unchanged(job) => Ok(job),
    }
}

/// Ask the running job to pause. It keeps the lane until its work stops; the worker then parks
/// it as `paused` (first in the queue, holding the lane until resumed or cancelled). If the
/// work had already finished, it completes instead: a late pause is a no-op. Pausing a job
/// that is already paused returns it unchanged.
///
/// # Errors
/// When the job is not running or paused, does not exist, or on a DB error.
pub fn pause(app: &AppHandle, id: &str) -> Result<Job, String> {
    pause_and_announce(app, id).map(|(job, _)| job)
}

/// [`pause`], also saying what the running job is now doing (`None` when it was not asked).
fn pause_and_announce(app: &AppHandle, id: &str) -> Result<(Job, Option<JobStopRequest>), String> {
    let state = app.state::<AppState>();
    match pause_in(global(), &state.db, id)? {
        StopOutcome::Asked(job, request) => {
            announce_stopping(app, &job, request);
            Ok((job, Some(request)))
        }
        StopOutcome::Moved(job) | StopOutcome::Unchanged(job) => Ok((job, None)),
    }
}

/// Ask whatever job the worker is running to pause (before a data-folder move, or when the
/// user stops ComfyUI). Returns its id when it was asked; wait for the lane to free before
/// resuming it.
pub fn pause_running(app: &AppHandle) -> Option<String> {
    let id = global().running_id()?;
    match pause_and_announce(app, &id) {
        Ok((_, Some(JobStopRequest::Pause))) => Some(id),
        // It finished, or was cancelled (or is being cancelled): nothing to resume later.
        _ => None,
    }
}

/// Put a paused job back at the front of the queue and wake the worker.
///
/// # Errors
/// While the data folder moves, when the job is not paused (or is still stopping) or does not
/// exist, or on a DB error.
pub fn resume(app: &AppHandle, id: &str) -> Result<Job, String> {
    relocating::ensure_not_relocating()?;
    let state = app.state::<AppState>();
    let job = resume_in(global(), &state.db, id)?;
    let _ = JobUpdated::new(job.clone()).emit(app);
    emit_snapshot(app);
    global().wake();
    Ok(job)
}

/// Move the waiting job `id` to `to_index` among the waiting jobs, in one DB lock (see
/// [`moved_queue`]). The worker takes jobs under the same lock, so it sees the old order or
/// the new one, never half of each.
fn move_in(db: &Db, id: &str, to_index: usize) -> Result<(), String> {
    let order = moved_queue(&db.list_active_jobs()?, id, to_index)?;
    db.set_queue_orders(&order)
}

/// Move one waiting job to `to_index` among the waiting jobs (past the end means last). The
/// order is stored for the whole queue, the running or paused job included. Returns the queue
/// after the move, which is also sent on `jobs://queue`.
///
/// # Errors
/// When the job is not waiting any more (it started, finished or was cancelled), or on a DB
/// error.
pub fn reorder(app: &AppHandle, id: &str, to_index: usize) -> Result<JobQueueSnapshot, String> {
    let state = app.state::<AppState>();
    move_in(&*lock_db(&state.db)?, id, to_index)?;
    let snap = snapshot(app)?;
    let _ = snap.emit(app);
    Ok(snap)
}

/// Clear the queue. With `waiting_only`, cancel only the waiting jobs and keep the running or
/// paused job. Otherwise cancel every queued, running and paused job; the running job keeps
/// the lane, shown as "Cancelling…", until its worker has stopped. Returns the queue after the
/// clear, which is also sent on `jobs://queue`.
///
/// # Errors
/// On a DB error.
pub fn clear(app: &AppHandle, waiting_only: bool) -> Result<JobQueueSnapshot, String> {
    let state = app.state::<AppState>();
    let (asked, cancelled) = clear_in(global(), &state.db, waiting_only)?;
    for job in &cancelled {
        let _ = JobUpdated::new(job.clone()).emit(app);
        let _ = JobProgress::new(job, JobStage::Cancelled, "Cancelled").emit(app);
        chat_events::job_ended(job, ChatJobEnding::Cancelled);
    }
    if !cancelled.is_empty() {
        emit_history_changed(app);
    }
    if let Some(job) = &asked {
        signal_stopping(app, job, JobStopRequest::Cancel);
    }
    let snap = snapshot(app)?;
    let _ = snap.emit(app);
    global().wake();
    Ok(snap)
}

/// The next `JobQueueSnapshot::seq`. Taken under the DB lock, so a higher number always means
/// a later read of the queue.
fn next_snapshot_seq() -> u32 {
    static SEQ: AtomicU32 = AtomicU32::new(0);
    SEQ.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

/// The GPU queue as the frontend shows it, read from the DB.
///
/// # Errors
/// On a DB error.
pub fn snapshot(app: &AppHandle) -> Result<JobQueueSnapshot, String> {
    let state = app.state::<AppState>();
    let (jobs, seq) = {
        let db = lock_db(&state.db)?;
        (display_order(db.list_active_jobs()?), next_snapshot_seq())
    };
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
            let stopping = match job.status {
                JobStatus::Running => global().stop_request(&job.id),
                _ => None,
            };
            queue_item(job, label, stopping)
        })
        .collect();
    Ok(JobQueueSnapshot { seq, items })
}

/// The queue's entry for active job `job`, named `label` on its chip.
fn queue_item(job: Job, label: String, stopping: Option<JobStopRequest>) -> JobQueueItem {
    let (prompt, meta) = summarize_params(job.kind, &job.params_json);
    let batch = generate_batch(job.kind, &job.params_json);
    let chat = job_chat_ref(&job);
    JobQueueItem {
        job_id: job.id,
        kind: job.kind,
        label,
        status: job.status,
        stopping,
        prompt,
        meta,
        batch,
        chat,
    }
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
    use crate::db::job_tests::{shared_db_with, temp_db, walk};

    fn status(db: &Db, id: &str) -> JobStatus {
        db.get_job(id).unwrap().unwrap().status
    }

    #[test]
    fn launch_restores_the_interrupted_job_as_paused_and_nothing_starts() {
        let t = temp_db();
        let running = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let waiting = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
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
        let a = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let b = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let c = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, a);
        move_in(&t.db, &c, 0).unwrap();

        restore_jobs(&t.db).unwrap();
        let shown: Vec<String> = display_order(t.db.list_active_jobs().unwrap())
            .into_iter()
            .map(|j| j.id)
            .collect();
        assert_eq!(shown, vec![a.clone(), c.clone(), b]);

        // Resume picks the interrupted job up first, then the reordered queue.
        t.db.requeue_at_front(&a).unwrap();
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, a);
        walk(&t.db, &a, &[JobStatus::Completed]);
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, c);
    }

    #[test]
    fn launch_requeues_extra_paused_jobs() {
        let t = temp_db();
        let first = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let second = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        for id in [&first, &second] {
            walk(&t.db, id, &[JobStatus::Running, JobStatus::Paused]);
        }
        restore_jobs(&t.db).unwrap();
        assert_eq!(status(&t.db, &first), JobStatus::Paused);
        assert_eq!(status(&t.db, &second), JobStatus::Queued);
    }

    fn shared_status(db: &Mutex<Db>, id: &str) -> JobStatus {
        status(&db.lock().unwrap(), id)
    }

    /// What the worker does when the run returns: record the ending, then free the lane.
    fn worker_records(
        lane: &Lane,
        db: &Mutex<Db>,
        id: &str,
        token: &CancelToken,
        run: Result<(), String>,
    ) {
        let ending = super::super::runner::ending(Ok(run), token.request());
        super::super::runner::record_ending(&db.lock().unwrap(), id, &ending, None);
        lane.finish(id);
    }

    #[test]
    fn cancel_during_start_up_keeps_the_lane_until_the_worker_stops() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        let (job, token) = lane.take_next(db).unwrap();

        // Cancel lands while the job is still starting ComfyUI.
        let outcome = cancel_in(&lane, db, &job.id).unwrap();
        assert!(
            matches!(outcome, StopOutcome::Asked(ref j, JobStopRequest::Cancel) if j.status == JobStatus::Running)
        );
        assert!(token.cancel_requested());
        assert_eq!(lane.stop_request(&job.id), Some(JobStopRequest::Cancel));
        assert_eq!(
            shared_status(db, &job.id),
            JobStatus::Running,
            "still running until its worker confirms it stopped"
        );
        assert!(
            lane.take_next(db).is_none(),
            "the next job does not start yet"
        );

        // The start-up loop sees the token and returns.
        worker_records(&lane, db, &job.id, &token, Err("stopped".into()));
        assert_eq!(shared_status(db, &job.id), JobStatus::Cancelled);
        let (next, _) = lane.take_next(db).unwrap();
        assert_eq!(next.id, ids[1]);
    }

    #[test]
    fn cancel_changes_a_waiting_or_paused_job_at_once_and_never_a_finished_one() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        {
            let db = db.lock().unwrap();
            walk(&db, &ids[0], &[JobStatus::Running, JobStatus::Completed]);
            walk(&db, &ids[1], &[JobStatus::Running, JobStatus::Paused]);
        }
        assert!(matches!(
            cancel_in(&lane, db, &ids[0]).unwrap(),
            StopOutcome::Unchanged(ref j) if j.status == JobStatus::Completed
        ));
        for id in &ids[1..] {
            assert!(matches!(
                cancel_in(&lane, db, id).unwrap(),
                StopOutcome::Moved(ref j) if j.status == JobStatus::Cancelled
            ));
        }
    }

    #[test]
    fn a_late_pause_completes_the_job_and_the_queue_moves_on() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        let (job, token) = lane.take_next(db).unwrap();

        // Pause lands while the images are being saved.
        assert!(matches!(
            pause_in(&lane, db, &job.id).unwrap(),
            StopOutcome::Asked(_, JobStopRequest::Pause)
        ));
        assert_eq!(shared_status(db, &job.id), JobStatus::Running);
        // ...but the work finishes anyway.
        worker_records(&lane, db, &job.id, &token, Ok(()));
        assert_eq!(shared_status(db, &job.id), JobStatus::Completed);
        let (next, _) = lane.take_next(db).unwrap();
        assert_eq!(
            next.id, ids[1],
            "nothing is parked, so nothing blocks the queue"
        );

        // Resume and Cancel of the finished job change nothing.
        assert!(resume_in(&lane, db, &job.id).is_err());
        assert!(matches!(
            cancel_in(&lane, db, &job.id).unwrap(),
            StopOutcome::Unchanged(ref j) if j.status == JobStatus::Completed
        ));
    }

    #[test]
    fn pause_parks_the_job_once_its_work_stopped() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        let (job, token) = lane.take_next(db).unwrap();
        assert!(
            pause_in(&lane, db, &ids[1]).is_err(),
            "only the running job can be paused"
        );

        pause_in(&lane, db, &job.id).unwrap();
        assert_eq!(
            resume_in(&lane, db, &job.id).unwrap_err(),
            "the job is still stopping - resume it once it shows as paused"
        );
        worker_records(&lane, db, &job.id, &token, Err("cancelled".into()));
        assert_eq!(shared_status(db, &job.id), JobStatus::Paused);
        assert!(
            lane.take_next(db).is_none(),
            "the paused job holds the lane"
        );
        // Pausing again leaves it as it is.
        assert!(matches!(
            pause_in(&lane, db, &job.id).unwrap(),
            StopOutcome::Unchanged(ref j) if j.status == JobStatus::Paused
        ));
    }

    #[test]
    fn a_job_stopped_by_a_data_folder_move_is_paused_and_comes_back_first() {
        use crate::download::{self, StepError};
        use crate::gpu_jobs::LaneHold;

        // How the run stops once the move asked: pip or git killed (a typed stop), ComfyUI's
        // start refused by the gate, or ComfyUI itself stopped under it.
        for stopped in [
            StepError::Paused.to_string(),
            crate::relocating::RELOCATING_MESSAGE.to_string(),
            "ComfyUI closed the connection".to_string(),
        ] {
            let lane = Lane::new();
            let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate]);
            let db = &t.db;
            let (job, token) = lane.take_next(db).unwrap();

            // The move holds the lane, then pauses the running job before the gate refuses
            // anything (`relocating::hold`).
            lane.set_hold(LaneHold::Relocate, true);
            assert!(matches!(
                pause_in(&lane, db, &job.id).unwrap(),
                StopOutcome::Asked(_, JobStopRequest::Pause)
            ));
            // Node installs inside the job stop on that pause.
            let checked = download::with_control(token.control(), download::checkpoint);
            assert_eq!(checked, Err(StepError::Paused));

            worker_records(&lane, db, &job.id, &token, Err(stopped.clone()));
            let parked = db.lock().unwrap().get_job(&job.id).unwrap().unwrap();
            assert_eq!(parked.status, JobStatus::Paused, "{stopped}");
            assert_eq!(parked.error, None, "not a failure: {stopped}");
            assert!(
                lane.take_next(db).is_none(),
                "nothing starts during the move"
            );

            // The move ends: the gate reopens and the job it paused is resumed, first.
            lane.set_hold(LaneHold::Relocate, false);
            resume_in(&lane, db, &job.id).unwrap();
            let (next, _) = lane.take_next(db).unwrap();
            assert_eq!(next.id, ids[0]);
        }
    }

    #[test]
    fn a_pause_after_cancel_stays_a_cancel() {
        let lane = Lane::new();
        let (t, _) = shared_db_with(&[JobKind::Generate]);
        let db = &t.db;
        let (job, token) = lane.take_next(db).unwrap();

        cancel_in(&lane, db, &job.id).unwrap();
        // e.g. Settings Stop or a data-folder move pausing the running job.
        assert!(matches!(
            pause_in(&lane, db, &job.id).unwrap(),
            StopOutcome::Asked(_, JobStopRequest::Cancel)
        ));
        worker_records(&lane, db, &job.id, &token, Err("cancelled".into()));
        assert_eq!(shared_status(db, &job.id), JobStatus::Cancelled);
    }

    #[test]
    fn resume_puts_the_job_first_before_anyone_can_take_the_lane() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        let (job, token) = lane.take_next(db).unwrap();
        pause_in(&lane, db, &job.id).unwrap();
        worker_records(&lane, db, &job.id, &token, Err("cancelled".into()));

        let resumed = resume_in(&lane, db, &job.id).unwrap();
        assert_eq!(resumed.status, JobStatus::Queued);
        // The worker wakes after resume returns: the resumed job is first, and it has a
        // worker to run it (the same single worker; nothing has to be respawned).
        let (next, _) = lane.take_next(db).unwrap();
        assert_eq!(next.id, ids[0]);
        walk(&db.lock().unwrap(), &next.id, &[JobStatus::Completed]);
        lane.finish(&next.id);
        assert_eq!(lane.take_next(db).unwrap().0.id, ids[1]);
    }

    #[test]
    fn clearing_the_queue_asks_the_running_job_and_cancels_the_rest() {
        let lane = Lane::new();
        let (t, ids) =
            shared_db_with(&[JobKind::Generate, JobKind::Generate, JobKind::PromptTools]);
        let db = &t.db;
        let (job, token) = lane.take_next(db).unwrap();

        let (asked, cancelled) = clear_in(&lane, db, false).unwrap();
        assert_eq!(asked.map(|j| j.id), Some(job.id.clone()));
        let cancelled: Vec<String> = cancelled.into_iter().map(|j| j.id).collect();
        assert_eq!(cancelled, ids[1..].to_vec());
        assert!(token.cancel_requested());
        assert_eq!(shared_status(db, &job.id), JobStatus::Running);

        worker_records(&lane, db, &job.id, &token, Err("cancelled".into()));
        assert_eq!(shared_status(db, &job.id), JobStatus::Cancelled);
        assert!(lane.take_next(db).is_none(), "nothing is left to run");
    }

    #[test]
    fn clearing_waiting_only_keeps_the_running_job() {
        let lane = Lane::new();
        let (t, ids) =
            shared_db_with(&[JobKind::Generate, JobKind::Generate, JobKind::PromptTools]);
        let db = &t.db;
        let (job, token) = lane.take_next(db).unwrap();

        let (asked, cancelled) = clear_in(&lane, db, true).unwrap();
        assert!(asked.is_none(), "the running job is not asked to stop");
        assert!(!token.cancel_requested());
        let cancelled: Vec<String> = cancelled.into_iter().map(|j| j.id).collect();
        assert_eq!(cancelled, ids[1..].to_vec());
        assert_eq!(shared_status(db, &job.id), JobStatus::Running);

        worker_records(&lane, db, &job.id, &token, Ok(()));
        assert_eq!(shared_status(db, &job.id), JobStatus::Completed);
        assert!(lane.take_next(db).is_none(), "nothing is left to run");
    }

    #[test]
    fn clearing_waiting_only_keeps_the_paused_job() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        walk(
            &db.lock().unwrap(),
            &ids[0],
            &[JobStatus::Running, JobStatus::Paused],
        );

        let (asked, cancelled) = clear_in(&lane, db, true).unwrap();
        assert!(asked.is_none());
        assert_eq!(
            cancelled.into_iter().map(|j| j.id).collect::<Vec<_>>(),
            vec![ids[1].clone()]
        );
        assert_eq!(shared_status(db, &ids[0]), JobStatus::Paused);
    }

    /// Queue one job first in line, as [`enqueue_next`] does.
    fn queue_next(db: &Db, kind: JobKind, params_json: &str) -> Job {
        db.create_jobs_next(kind, &[params_json])
            .unwrap()
            .pop()
            .unwrap()
    }

    fn shown(db: &Db) -> Vec<String> {
        display_order(db.list_active_jobs().unwrap())
            .into_iter()
            .map(|j| j.id)
            .collect()
    }

    #[test]
    fn a_job_queued_next_lands_ahead_of_waiting_jobs_but_behind_the_running_one() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        let (running, token) = lane.take_next(db).unwrap();
        assert_eq!(running.id, ids[0]);

        let next = queue_next(&db.lock().unwrap(), JobKind::Upscale, "{}");
        assert_eq!(next.status, JobStatus::Queued);
        assert_eq!(
            shown(&db.lock().unwrap()),
            [
                running.id.clone(),
                next.id.clone(),
                ids[1].clone(),
                ids[2].clone()
            ]
        );
        // The running job keeps the lane: nothing else starts until it ends.
        assert!(lane.take_next(db).is_none());
        assert_eq!(shared_status(db, &running.id), JobStatus::Running);

        worker_records(&lane, db, &running.id, &token, Ok(()));
        let (taken, token) = lane.take_next(db).unwrap();
        assert_eq!(taken.id, next.id);
        worker_records(&lane, db, &taken.id, &token, Ok(()));
        // The batch carries on afterwards, in its own order.
        assert_eq!(lane.take_next(db).unwrap().0.id, ids[1]);
    }

    #[test]
    fn a_batch_queued_next_lands_together_in_its_own_order() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        let (running, _token) = lane.take_next(db).unwrap();

        let batch = db
            .lock()
            .unwrap()
            .create_jobs_next(JobKind::Generate, &["{}", "{}", "{}"])
            .unwrap();
        let batch: Vec<String> = batch.into_iter().map(|j| j.id).collect();
        let mut expected = vec![running.id.clone()];
        expected.extend(batch.iter().cloned());
        expected.push(ids[1].clone());
        assert_eq!(shown(&db.lock().unwrap()), expected);
    }

    #[test]
    fn a_paused_job_keeps_its_place_in_the_lane_when_a_job_is_queued_next() {
        let t = temp_db();
        let paused = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let waiting = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        walk(&t.db, &paused, &[JobStatus::Running, JobStatus::Paused]);

        let next = queue_next(&t.db, JobKind::Generate, "{}").id;
        assert_eq!(
            shown(&t.db),
            [paused.clone(), next.clone(), waiting.clone()]
        );
        assert!(
            t.db.start_next_job().unwrap().is_none(),
            "the paused job still holds the lane"
        );
        assert_eq!(status(&t.db, &paused), JobStatus::Paused);

        // Resume takes the paused job first, then the job queued next, then the rest.
        t.db.requeue_at_front(&paused).unwrap();
        for id in [&paused, &next, &waiting] {
            assert_eq!(&t.db.start_next_job().unwrap().unwrap().id, id);
            walk(&t.db, id, &[JobStatus::Completed]);
        }
    }

    #[test]
    fn a_queue_item_carries_the_chat_message_of_a_chat_job_only() {
        let t = temp_db();
        let chat = queue_next(
            &t.db,
            JobKind::RemoveBackground,
            r#"{"sourceId":"g1","sourcePath":"a.png","chat":{"threadId":"t1","messageId":"m1"}}"#,
        );
        let image =
            t.db.create_job(
                JobKind::RemoveBackground,
                r#"{"sourceId":"g1","sourcePath":"a.png"}"#,
            )
            .unwrap();
        let item = queue_item(chat, "Remove background".into(), None);
        assert_eq!(
            item.chat,
            Some(crate::ipc::ChatJobRef {
                thread_id: "t1".into(),
                message_id: "m1".into(),
            })
        );
        assert_eq!(
            serde_json::to_value(&item).unwrap()["chat"]["messageId"],
            "m1"
        );
        let item = queue_item(image, "Remove background".into(), None);
        assert_eq!(item.chat, None);
        assert_eq!(item.label, "Remove background");
    }

    #[test]
    fn a_move_that_races_the_worker_still_lands() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        // The user saw all three waiting and dragged the last one to the front, but the worker
        // started the first job before the move arrived.
        let (job, _token) = lane.take_next(db).unwrap();
        assert_eq!(job.id, ids[0]);
        move_in(&db.lock().unwrap(), &ids[2], 0).unwrap();
        walk(&db.lock().unwrap(), &job.id, &[JobStatus::Completed]);
        lane.finish(&job.id);
        assert_eq!(lane.take_next(db).unwrap().0.id, ids[2]);

        // The job that started can't be moved; the order stays as it was.
        let err = move_in(&db.lock().unwrap(), &ids[2], 1).unwrap_err();
        assert!(err.contains("already started"), "{err}");
    }
}
