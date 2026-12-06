//! The one GPU worker thread. It takes the next queued job by `queue_order`, runs it, and goes
//! back to sleep until a command wakes it.

use super::control::emit_snapshot;
use super::lane;
use super::runner;
use crate::commands::AppState;
use crate::db::{Db, JobKind, JobStatus};
use crate::ipc::JobUpdated;
use crate::notify::{self, GenerationRun};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// How long the idle worker sleeps before looking at the queue again without a wake-up. Every
/// change wakes it; this only covers a wake-up that was somehow missed.
const IDLE_RECHECK: Duration = Duration::from_secs(5);

/// Start the GPU worker. Call once, after [`super::restore_on_startup`].
pub fn start_worker(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("gpu-jobs".into())
        .spawn(move || {
            let lane = lane::global();
            loop {
                let state = app.state::<AppState>();
                // Generations that ended since the queue last emptied: one notification each
                // time it empties, not one per job.
                let mut generations = GenerationRun::default();
                while let Some((job, cancel)) = lane.take_next(&state.db) {
                    let _ = JobUpdated::new(job.clone()).emit(&app);
                    emit_snapshot(&app);
                    // The runner catches the job's own panics; this keeps the worker alive
                    // even if recording the ending panics.
                    if catch_unwind(AssertUnwindSafe(|| runner::run(&app, &job, &cancel))).is_err()
                    {
                        log::error!("GPU worker: finishing job {} panicked", job.id);
                        fail_if_still_running(&state.db, &job.id);
                    }
                    lane.finish(&job.id);
                    emit_snapshot(&app);
                    if job.kind == JobKind::Generate {
                        count_ending(&state.db, &job.id, &mut generations);
                    }
                }
                notify::generations_ended(&app, generations);
                lane.wait_for_wake(IDLE_RECHECK);
            }
        });
    if let Err(e) = spawned {
        log::error!("could not start the GPU worker: {e}");
    }
}

/// Add how `job_id` ended to `run`. Paused and cancelled jobs don't count.
fn count_ending(db: &Mutex<Db>, job_id: &str, run: &mut GenerationRun) {
    let status = db
        .lock()
        .ok()
        .and_then(|db| db.get_job(job_id).ok().flatten())
        .map(|job| job.status);
    match status {
        Some(JobStatus::Completed) => run.completed += 1,
        Some(JobStatus::Failed) => run.failed += 1,
        _ => {}
    }
}

/// Last resort after the finish step itself panicked: a job still marked running is ended as
/// failed, so it never shows as running with nothing behind it. A job whose ending was already
/// recorded is left alone (the transition is refused).
fn fail_if_still_running(db: &Mutex<Db>, job_id: &str) {
    if let Ok(db) = db.lock() {
        let _ = db.transition_job(job_id, JobStatus::Failed, Some("The job crashed"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::{shared_db_with, walk};
    use crate::db::JobKind;

    #[test]
    fn a_crashed_finish_fails_a_running_job_but_not_a_finished_one() {
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate]);
        {
            let db = t.db.lock().unwrap();
            walk(&db, &ids[0], &[JobStatus::Running]);
            walk(&db, &ids[1], &[JobStatus::Running, JobStatus::Completed]);
        }
        fail_if_still_running(&t.db, &ids[0]);
        fail_if_still_running(&t.db, &ids[1]);

        let mut run = GenerationRun::default();
        count_ending(&t.db, &ids[0], &mut run);
        count_ending(&t.db, &ids[1], &mut run);
        assert_eq!(
            run,
            GenerationRun {
                completed: 1,
                failed: 1
            }
        );

        let db = t.db.lock().unwrap();
        let crashed = db.get_job(&ids[0]).unwrap().unwrap();
        assert_eq!(crashed.status, JobStatus::Failed);
        assert_eq!(crashed.error.as_deref(), Some("The job crashed"));
        let done = db.get_job(&ids[1]).unwrap().unwrap();
        assert_eq!(done.status, JobStatus::Completed);
        assert_eq!(done.error, None);
    }
}
