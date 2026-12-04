//! The one GPU worker thread. It takes the next queued job by `queue_order`, runs it, and goes
//! back to sleep until a command wakes it.

use super::control::emit_snapshot;
use super::lane;
use super::runner;
use crate::commands::AppState;
use crate::ipc::JobUpdated;
use std::panic::{catch_unwind, AssertUnwindSafe};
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
                while let Some((job, cancel)) = lane.take_next(&state.db) {
                    let _ = JobUpdated(job.clone()).emit(&app);
                    emit_snapshot(&app);
                    // The runner catches the job's own panics; this keeps the worker alive
                    // even if recording the ending panics.
                    if catch_unwind(AssertUnwindSafe(|| runner::run(&app, &job, &cancel))).is_err()
                    {
                        log::error!("GPU worker: finishing job {} panicked", job.id);
                    }
                    lane.finish(&job.id);
                    emit_snapshot(&app);
                }
                lane.wait_for_wake(IDLE_RECHECK);
            }
        });
    if let Err(e) = spawned {
        log::error!("could not start the GPU worker: {e}");
    }
}
