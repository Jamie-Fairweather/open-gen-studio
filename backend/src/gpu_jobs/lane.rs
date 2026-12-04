//! The in-memory side of the GPU lane: the job the worker is running (with its cancel token),
//! the holds that keep the lane shut, and the worker's wake-up. Job status itself lives only
//! in the DB.

use super::queue::JobKind;
use crate::db::{Db, Job};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

/// Tells the running job to stop as soon as it can. Pause and Cancel both use it; the DB
/// status (already changed by the command) says which one it was.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// Ask the job to stop.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// True once [`Self::cancel`] was called.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Why the GPU lane is held shut even when nothing runs. Waiting jobs stay queued.
#[derive(Clone, Copy, Debug)]
pub enum LaneHold {
    /// The ComfyUI runtime download job runs; it may wipe and re-extract the install.
    Install,
    /// The data folder is moving.
    Relocate,
}

/// The job the worker is running.
struct Running {
    job_id: String,
    kind: Option<JobKind>,
    cancel: CancelToken,
}

#[derive(Default)]
struct LaneState {
    running: Option<Running>,
    install_hold: bool,
    relocate_hold: bool,
    /// Set by [`Lane::wake`]; the worker clears it when it wakes.
    wake: bool,
}

/// The GPU lane. One per app ([`global`]); tests make their own.
pub(super) struct Lane {
    state: Mutex<LaneState>,
    /// Signalled on every change: wakes the worker and anyone waiting for the lane to idle.
    cv: Condvar,
}

impl Lane {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(LaneState::default()),
            cv: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, LaneState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Hold (or release) the lane for `reason`. Releasing wakes the worker.
    pub(super) fn set_hold(&self, reason: LaneHold, hold: bool) {
        let mut state = self.lock();
        match reason {
            LaneHold::Install => state.install_hold = hold,
            LaneHold::Relocate => state.relocate_hold = hold,
        }
        if !hold {
            state.wake = true;
            self.cv.notify_all();
        }
    }

    /// Wake the worker: the queue in the DB changed.
    pub(super) fn wake(&self) {
        self.lock().wake = true;
        self.cv.notify_all();
    }

    /// Block until [`Self::wake`] is called or `timeout` passes.
    pub(super) fn wait_for_wake(&self, timeout: Duration) {
        let state = self.lock();
        let (mut state, _) = self
            .cv
            .wait_timeout_while(state, timeout, |s| !s.wake)
            .unwrap_or_else(|e| e.into_inner());
        state.wake = false;
    }

    /// Mark the next queued job running and make it the lane's running job, unless the lane
    /// is busy or held. Checked and set under the lane lock, so once a hold is set either the
    /// worker already shows as running or it takes nothing.
    ///
    /// Lock order is lane, then DB: nothing may lock the lane while it holds the DB.
    pub(super) fn take_next(&self, db: &Mutex<Db>) -> Option<(Job, CancelToken)> {
        let mut state = self.lock();
        if state.running.is_some() || state.install_hold || state.relocate_hold {
            return None;
        }
        let job = {
            let db = db.lock().ok()?;
            match db.start_next_job() {
                Ok(job) => job?,
                Err(e) => {
                    log::warn!("GPU queue: could not take the next job: {e}");
                    return None;
                }
            }
        };
        let cancel = CancelToken::default();
        state.running = Some(Running {
            job_id: job.id.clone(),
            kind: JobKind::parse(&job.kind),
            cancel: cancel.clone(),
        });
        Some((job, cancel))
    }

    /// The worker is done with `job_id`; the lane is free again.
    pub(super) fn finish(&self, job_id: &str) {
        let mut state = self.lock();
        if state.running.as_ref().is_some_and(|r| r.job_id == job_id) {
            state.running = None;
        }
        self.cv.notify_all();
    }

    /// Cancel `job_id`'s token if it is the running job. Returns whether it was.
    pub(super) fn cancel_running(&self, job_id: &str) -> bool {
        let state = self.lock();
        match &state.running {
            Some(running) if running.job_id == job_id => {
                running.cancel.cancel();
                true
            }
            _ => false,
        }
    }

    pub(super) fn running_id(&self) -> Option<String> {
        self.lock().running.as_ref().map(|r| r.job_id.clone())
    }

    fn running_kind(&self) -> Option<JobKind> {
        self.lock().running.as_ref().and_then(|r| r.kind)
    }

    /// Block until no job runs. `abort` is polled; `Some(err)` stops the wait.
    fn wait_idle(&self, abort: impl Fn() -> Option<String>) -> Result<(), String> {
        let mut state = self.lock();
        loop {
            if state.running.is_none() {
                return Ok(());
            }
            drop(state);
            if let Some(err) = abort() {
                return Err(err);
            }
            state = self.lock();
            if state.running.is_none() {
                return Ok(());
            }
            state = self
                .cv
                .wait_timeout(state, Duration::from_millis(250))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

/// The app's GPU lane.
pub(super) fn global() -> &'static Lane {
    static LANE: OnceLock<Lane> = OnceLock::new();
    LANE.get_or_init(Lane::new)
}

/// Hold (or release) the GPU lane for `reason`. Waiting jobs stay queued instead of starting
/// ComfyUI against a folder that is being replaced or moved.
pub fn set_hold(reason: LaneHold, hold: bool) {
    global().set_hold(reason, hold);
}

/// Block until no job runs. `abort` is polled; `Some(err)` stops the wait.
///
/// # Errors
/// The error `abort` returned.
pub fn wait_for_running_job(abort: impl Fn() -> Option<String>) -> Result<(), String> {
    global().wait_idle(abort)
}

/// A job is running right now.
pub fn has_running_job() -> bool {
    global().running_id().is_some()
}

/// True while the worker is running `job_id`.
pub fn is_running(job_id: &str) -> bool {
    global().running_id().as_deref() == Some(job_id)
}

/// What kind of job is running right now, if any.
pub fn running_kind() -> Option<JobKind> {
    global().running_kind()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::{shared_db_with, walk};
    use crate::db::JobStatus;
    use std::time::Instant;

    #[test]
    fn holds_keep_queued_jobs_waiting() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&["generate"]);
        let db = &t.db;
        let id = &ids[0];

        lane.set_hold(LaneHold::Install, true);
        assert!(lane.take_next(db).is_none());
        lane.set_hold(LaneHold::Install, false);
        lane.set_hold(LaneHold::Relocate, true);
        assert!(
            lane.take_next(db).is_none(),
            "no job starts while the folder moves"
        );
        lane.set_hold(LaneHold::Relocate, false);
        let (job, _) = lane.take_next(db).unwrap();
        assert_eq!(&job.id, id);
        assert_eq!(job.status, JobStatus::Running);
    }

    #[test]
    fn one_job_runs_at_a_time_in_queue_order() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&["generate", "prompt-tool"]);
        let db = &t.db;

        let (first, _) = lane.take_next(db).unwrap();
        assert_eq!(first.id, ids[0]);
        assert_eq!(lane.running_kind(), Some(JobKind::Generate));
        assert!(lane.take_next(db).is_none(), "the lane is busy");

        walk(&db.lock().unwrap(), &first.id, &[JobStatus::Completed]);
        lane.finish(&first.id);
        let (second, _) = lane.take_next(db).unwrap();
        assert_eq!(second.id, ids[1]);
        assert_eq!(lane.running_kind(), Some(JobKind::PromptTool));
    }

    #[test]
    fn cancel_reaches_only_the_running_job() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&["generate", "generate"]);
        let db = &t.db;
        let (_, token) = lane.take_next(db).unwrap();

        assert!(!lane.cancel_running(&ids[1]), "a waiting job has no worker");
        assert!(!token.is_cancelled());
        assert!(lane.cancel_running(&ids[0]));
        assert!(token.is_cancelled());
    }

    #[test]
    fn waiting_for_the_lane_ends_when_the_job_finishes_or_on_abort() {
        let lane = Arc::new(Lane::new());
        let (t, ids) = shared_db_with(&["generate"]);
        let db = &t.db;
        lane.take_next(db).unwrap();

        let err = lane.wait_idle(|| Some("cancelled".into())).unwrap_err();
        assert_eq!(err, "cancelled");

        let finisher = {
            let lane = lane.clone();
            let id = ids[0].clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                lane.finish(&id);
            })
        };
        let started = Instant::now();
        lane.wait_idle(|| None).unwrap();
        assert!(started.elapsed() >= Duration::from_millis(100));
        finisher.join().unwrap();
    }

    #[test]
    fn a_wake_ends_the_worker_wait_early() {
        let lane = Arc::new(Lane::new());
        let waker = {
            let lane = lane.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                lane.wake();
            })
        };
        let started = Instant::now();
        lane.wait_for_wake(Duration::from_secs(10));
        assert!(started.elapsed() < Duration::from_secs(5));
        waker.join().unwrap();
    }
}
