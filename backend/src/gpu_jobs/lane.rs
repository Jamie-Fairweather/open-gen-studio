//! The in-memory side of the GPU lane: the job the worker is running (with its stop switch),
//! the holds that keep the lane shut, and the worker's wake-up. Job status itself lives only
//! in the DB.

use crate::db::JobKind;
use crate::db::{Db, Job};
use crate::download::{JobControl, Signal};
use crate::ipc::JobStopRequest;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

/// The running job's Pause / Cancel switch. Pause and Cancel only ask: the job keeps running
/// (and keeps the lane) until its work returns, and the worker then records how it ended.
///
/// It wraps the same [`JobControl`] downloads use, and the runner installs it as the worker
/// thread's control, so node installs (git, pip, transfers) inside the job stop on it too.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(JobControl);

impl CancelToken {
    /// Ask the job to pause. A cancel already asked for still wins.
    pub fn pause(&self) {
        self.0.pause();
    }

    /// Ask the job to stop for good. Overrides a pending pause.
    pub fn cancel(&self) {
        self.0.cancel();
    }

    /// True once Pause or Cancel was asked for: the job should stop its GPU work.
    pub fn stop_requested(&self) -> bool {
        self.0.stop_requested()
    }

    /// True once Cancel was asked for. Pause alone does not stop saving what ComfyUI already
    /// made: a pause that lands after the GPU work is a no-op.
    pub fn cancel_requested(&self) -> bool {
        self.0.signal() == Signal::Cancel
    }

    /// What the user asked for, if anything.
    pub fn request(&self) -> Option<JobStopRequest> {
        match self.0.signal() {
            Signal::Run => None,
            Signal::Pause => Some(JobStopRequest::Pause),
            Signal::Cancel => Some(JobStopRequest::Cancel),
        }
    }

    /// The download-style control behind this token, for [`crate::download::with_control`].
    pub(super) fn control(&self) -> &JobControl {
        &self.0
    }
}

/// Why the GPU lane is held shut even when nothing runs. Waiting jobs stay queued.
#[derive(Clone, Copy, Debug)]
pub enum LaneHold {
    /// The ComfyUI runtime download job runs; it may wipe and re-extract the install.
    Install,
    /// The data folder is moving.
    Relocate,
    /// pip is installing a custom node's Python packages with ComfyUI stopped, so a job must
    /// not start ComfyUI (and lock the files pip replaces) until it is done.
    Packages,
}

/// The job the worker is running.
struct Running {
    job_id: String,
    kind: JobKind,
    cancel: CancelToken,
}

#[derive(Default)]
struct LaneState {
    running: Option<Running>,
    install_hold: bool,
    relocate_hold: bool,
    packages_hold: bool,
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
            LaneHold::Packages => state.packages_hold = hold,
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
        if state.running.is_some()
            || state.install_hold
            || state.relocate_hold
            || state.packages_hold
        {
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
            kind: job.kind,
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

    /// Run `f` under the lane lock with the running job's id and stop switch (`None` when the
    /// lane is idle). The worker can't take or finish a job meanwhile, so a command can decide
    /// "ask the running job" or "change the waiting row" without the job starting in between.
    ///
    /// Lock order is lane, then DB: `f` may lock the DB.
    pub(super) fn with_running<T>(&self, f: impl FnOnce(Option<(&str, &CancelToken)>) -> T) -> T {
        let state = self.lock();
        f(state
            .running
            .as_ref()
            .map(|r| (r.job_id.as_str(), &r.cancel)))
    }

    /// Ask `job_id` to pause or cancel if it is the running job. Returns whether it was.
    #[cfg(test)]
    pub(super) fn request_stop(&self, job_id: &str, request: JobStopRequest) -> bool {
        self.with_running(|running| match running {
            Some((id, token)) if id == job_id => {
                match request {
                    JobStopRequest::Pause => token.pause(),
                    JobStopRequest::Cancel => token.cancel(),
                }
                true
            }
            _ => false,
        })
    }

    /// What the user asked `job_id` to do, while it is the running job and still stopping.
    pub(super) fn stop_request(&self, job_id: &str) -> Option<JobStopRequest> {
        self.with_running(|running| match running {
            Some((id, token)) if id == job_id => token.request(),
            _ => None,
        })
    }

    pub(super) fn running_id(&self) -> Option<String> {
        self.lock().running.as_ref().map(|r| r.job_id.clone())
    }

    fn running_kind(&self) -> Option<JobKind> {
        self.lock().running.as_ref().map(|r| r.kind)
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
    use std::sync::Arc;
    use std::time::Instant;

    #[test]
    fn holds_keep_queued_jobs_waiting() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate]);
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
        lane.set_hold(LaneHold::Packages, true);
        assert!(
            lane.take_next(db).is_none(),
            "no job starts ComfyUI while pip runs"
        );
        lane.set_hold(LaneHold::Packages, false);
        let (job, _) = lane.take_next(db).unwrap();
        assert_eq!(&job.id, id);
        assert_eq!(job.status, JobStatus::Running);
    }

    #[test]
    fn one_job_runs_at_a_time_in_queue_order() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::PromptTools]);
        let db = &t.db;

        let (first, _) = lane.take_next(db).unwrap();
        assert_eq!(first.id, ids[0]);
        assert_eq!(lane.running_kind(), Some(JobKind::Generate));
        assert!(lane.take_next(db).is_none(), "the lane is busy");

        walk(&db.lock().unwrap(), &first.id, &[JobStatus::Completed]);
        lane.finish(&first.id);
        let (second, _) = lane.take_next(db).unwrap();
        assert_eq!(second.id, ids[1]);
        assert_eq!(lane.running_kind(), Some(JobKind::PromptTools));
    }

    #[test]
    fn stop_requests_reach_only_the_running_job() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        let (_, token) = lane.take_next(db).unwrap();

        assert!(
            !lane.request_stop(&ids[1], JobStopRequest::Cancel),
            "a waiting job has no worker"
        );
        assert!(!token.stop_requested());
        assert_eq!(lane.stop_request(&ids[0]), None);

        assert!(lane.request_stop(&ids[0], JobStopRequest::Pause));
        assert!(token.stop_requested());
        assert!(!token.cancel_requested(), "a pause is not a cancel");
        assert_eq!(lane.stop_request(&ids[0]), Some(JobStopRequest::Pause));

        // Cancel while pausing wins, and a later pause can't take it back.
        assert!(lane.request_stop(&ids[0], JobStopRequest::Cancel));
        assert!(lane.request_stop(&ids[0], JobStopRequest::Pause));
        assert!(token.cancel_requested());
        assert_eq!(lane.stop_request(&ids[0]), Some(JobStopRequest::Cancel));
    }

    #[test]
    fn a_stopping_job_keeps_the_lane_until_its_worker_finishes() {
        let lane = Lane::new();
        let (t, ids) = shared_db_with(&[JobKind::Generate, JobKind::Generate]);
        let db = &t.db;
        let (first, token) = lane.take_next(db).unwrap();
        // Cancel lands while the job is still starting ComfyUI or installing a node.
        assert!(lane.request_stop(&first.id, JobStopRequest::Cancel));
        assert!(token.cancel_requested());
        assert!(
            lane.take_next(db).is_none(),
            "the next job waits until the old run has stopped"
        );
        assert_eq!(lane.running_id().as_deref(), Some(first.id.as_str()));

        // The old run returns; the worker records the ending and frees the lane.
        walk(&db.lock().unwrap(), &first.id, &[JobStatus::Cancelled]);
        lane.finish(&first.id);
        let (second, _) = lane.take_next(db).unwrap();
        assert_eq!(second.id, ids[1]);
    }

    #[test]
    fn waiting_for_the_lane_ends_when_the_job_finishes_or_on_abort() {
        let lane = Arc::new(Lane::new());
        let (t, ids) = shared_db_with(&[JobKind::Generate]);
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
