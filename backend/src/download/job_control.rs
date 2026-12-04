//! Per-job Run / Pause / Cancel control for downloads and install steps.
//!
//! Each download-manager job gets its own [`JobControl`]. The worker installs it on its thread
//! for the length of a step ([`with_control`]); everything long that runs inside the step
//! (HTTP transfers, unpacking, pip and git) reads it through [`current_control`] and stops at
//! its next check. Pausing or cancelling one job never touches another, and nothing has to be
//! "cleared" when a job ends: its control goes away with it.
//!
//! A GPU job (generate or Prompt Tools) runs with its own Pause / Cancel token installed the
//! same way, so a node it fetches or a ComfyUI start it waits on stops with it. Other work
//! outside the download manager (e.g. the Settings Start button bootstrapping pip) runs under
//! one shared control that only a data-folder move pauses.

use crate::process_cmd;
use std::cell::RefCell;
use std::fmt;
use std::io;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

/// What a job has been asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// Keep going.
    Run,
    /// Stop at the next check and keep what is done, so a resume carries on.
    Pause,
    /// Stop at the next check; the user gave up on the job.
    Cancel,
}

const RUN: u8 = 0;
const PAUSE: u8 = 1;
const CANCEL: u8 = 2;

/// Why a download step ended without finishing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepError {
    /// The job was paused. Partial work (a `.part` file) is kept for the resume.
    Paused,
    /// The job was cancelled.
    Cancelled,
    /// The step failed on its own (network, disk, a failed check, a failed pip / git run).
    Failed(String),
}

impl StepError {
    /// True for [`StepError::Paused`] and [`StepError::Cancelled`]: the user stopped the job.
    pub fn is_stop(&self) -> bool {
        !matches!(self, Self::Failed(_))
    }
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Paused => f.write_str("paused"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Failed(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for StepError {}

impl From<String> for StepError {
    fn from(msg: String) -> Self {
        Self::Failed(msg)
    }
}

impl From<&str> for StepError {
    fn from(msg: &str) -> Self {
        Self::Failed(msg.to_string())
    }
}

/// Lets `?` carry a step error through code that still returns `Result<_, String>`. The
/// worker turns it back into the right kind with [`JobControl::classify`].
impl From<StepError> for String {
    fn from(err: StepError) -> Self {
        err.to_string()
    }
}

/// The Run / Pause / Cancel switch of one job. Clones share the same switch.
#[derive(Debug, Clone, Default)]
pub struct JobControl(Arc<AtomicU8>);

impl JobControl {
    /// A control that says [`Signal::Run`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the job to pause. A cancel already asked for still wins.
    pub fn pause(&self) {
        let _ = self
            .0
            .compare_exchange(RUN, PAUSE, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// Ask the job to stop for good. Overrides a pending pause.
    pub fn cancel(&self) {
        self.0.store(CANCEL, Ordering::SeqCst);
    }

    /// Take back a pause that has not been acted on (a cancel stays).
    pub fn resume(&self) {
        let _ = self
            .0
            .compare_exchange(PAUSE, RUN, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// What the job has been asked to do.
    pub fn signal(&self) -> Signal {
        match self.0.load(Ordering::SeqCst) {
            RUN => Signal::Run,
            PAUSE => Signal::Pause,
            _ => Signal::Cancel,
        }
    }

    /// True once a pause or cancel has been asked for.
    pub fn stop_requested(&self) -> bool {
        self.signal() != Signal::Run
    }

    /// `Err(Paused)` / `Err(Cancelled)` when the job should stop now.
    ///
    /// # Errors
    /// [`StepError::Paused`] or [`StepError::Cancelled`] once either was asked for.
    pub fn check(&self) -> Result<(), StepError> {
        match self.signal() {
            Signal::Run => Ok(()),
            Signal::Pause => Err(StepError::Paused),
            Signal::Cancel => Err(StepError::Cancelled),
        }
    }

    /// The real reason a step stopped. Code deep inside a step only sees "my download /
    /// pip run / unpack stopped" and reports it as a plain failure; when this job was paused
    /// or cancelled, that is what the failure is.
    pub fn classify(&self, err: StepError) -> StepError {
        match (err, self.signal()) {
            (StepError::Failed(_), Signal::Pause) => StepError::Paused,
            (StepError::Failed(_), Signal::Cancel) => StepError::Cancelled,
            (err, _) => err,
        }
    }
}

/// The control for work that runs outside the download manager.
static UNMANAGED: LazyLock<JobControl> = LazyLock::new(JobControl::new);

thread_local! {
    static CURRENT: RefCell<Option<JobControl>> = const { RefCell::new(None) };
}

/// Puts the previous control back when dropped, also when `f` panics.
struct Restore(Option<JobControl>);

impl Drop for Restore {
    fn drop(&mut self) {
        let previous = self.0.take();
        CURRENT.with(|c| *c.borrow_mut() = previous);
    }
}

/// Run `f` with `control` as this thread's job control.
pub fn with_control<T>(control: &JobControl, f: impl FnOnce() -> T) -> T {
    let previous = CURRENT.with(|c| c.borrow_mut().replace(control.clone()));
    let _restore = Restore(previous);
    f()
}

/// This thread's job control, or the shared one for work outside the download manager.
/// Long-running code takes it once up front and checks it as it goes.
pub fn current_control() -> JobControl {
    CURRENT
        .with(|c| c.borrow().clone())
        .unwrap_or_else(|| UNMANAGED.clone())
}

/// [`JobControl::check`] on [`current_control`].
///
/// # Errors
/// [`StepError::Paused`] or [`StepError::Cancelled`] when the current job should stop.
pub fn checkpoint() -> Result<(), StepError> {
    current_control().check()
}

/// [`JobControl::classify`] on [`current_control`].
pub fn classify(err: StepError) -> StepError {
    current_control().classify(err)
}

/// Run `cmd` like [`Command::output`], killing it (and what it started) when the current
/// job is paused or cancelled. For pip, git and other long install commands.
///
/// # Errors
/// A spawn / wait failure, or [`io::ErrorKind::Interrupted`] carrying the job's
/// [`StepError::Paused`] / [`StepError::Cancelled`] when the job was stopped (see
/// [`stop_reason`]).
pub fn run_output(cmd: &mut Command) -> io::Result<Output> {
    supervised(|stop| process_cmd::output_until(cmd, stop))
}

/// [`run_output`] that also kills `cmd` once `timeout` has passed.
///
/// # Errors
/// A spawn / wait failure, [`io::ErrorKind::TimedOut`] once `timeout` has passed, or
/// [`io::ErrorKind::Interrupted`] carrying the job's stop when the job was stopped.
pub fn run_output_timed(cmd: &mut Command, timeout: Duration) -> io::Result<Output> {
    supervised(|stop| process_cmd::output_until_timed(cmd, timeout, stop))
}

/// Run `run` with a stop check on the current job's control. When that check ended the run,
/// the error carries the stop it saw (paused or cancelled), read at that moment: a resume
/// that lands while the child is being killed can't turn it back into a plain failure.
fn supervised(run: impl FnOnce(&dyn Fn() -> bool) -> io::Result<Output>) -> io::Result<Output> {
    let control = current_control();
    let seen = RefCell::new(None);
    let stop = || match control.check() {
        Ok(()) => false,
        Err(stop) => {
            seen.borrow_mut().get_or_insert(stop);
            true
        }
    };
    run(&stop).map_err(|err| match seen.take() {
        Some(stop) if err.kind() == io::ErrorKind::Interrupted => {
            io::Error::new(io::ErrorKind::Interrupted, stop)
        }
        _ => err,
    })
}

/// Why a [`run_output`] / [`run_output_timed`] run ended early: `Some(Paused)` or
/// `Some(Cancelled)` when the job's Pause or Cancel killed it, `None` for any other error.
/// Callers report the stop as it is (exactly "paused" / "cancelled", like a stopped transfer)
/// instead of wrapping it in "failed to run …".
pub fn stop_reason(err: &io::Error) -> Option<StepError> {
    if err.kind() != io::ErrorKind::Interrupted {
        return None;
    }
    err.get_ref()?
        .downcast_ref::<StepError>()
        .filter(|stop| stop.is_stop())
        .cloned()
}

/// Pause transfers and installs running outside the download manager (data-folder move).
pub fn pause_unmanaged() {
    UNMANAGED.pause();
}

/// Let work outside the download manager run again after [`pause_unmanaged`].
pub fn resume_unmanaged() {
    UNMANAGED.resume();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_wins_over_pause_and_resume_only_undoes_a_pause() {
        let control = JobControl::new();
        assert_eq!(control.check(), Ok(()));

        control.pause();
        assert_eq!(control.check(), Err(StepError::Paused));
        control.resume();
        assert_eq!(control.signal(), Signal::Run);

        control.pause();
        control.cancel();
        assert_eq!(control.check(), Err(StepError::Cancelled));
        control.pause();
        control.resume();
        assert_eq!(control.check(), Err(StepError::Cancelled), "cancel sticks");
    }

    #[test]
    fn jobs_do_not_share_signals() {
        let a = JobControl::new();
        let b = JobControl::new();
        a.pause();
        b.cancel();
        // Resuming B (or anything else) must not clear A's pause.
        b.resume();
        assert_eq!(a.signal(), Signal::Pause);
        a.resume();
        assert_eq!(b.signal(), Signal::Cancel);
        // Clones are the same switch.
        let a2 = a.clone();
        a2.pause();
        assert_eq!(a.signal(), Signal::Pause);
    }

    #[test]
    fn a_failure_while_stopped_is_the_stop() {
        let control = JobControl::new();
        let failed = || StepError::Failed("zip: connection closed".into());
        assert_eq!(control.classify(failed()), failed());
        control.pause();
        assert_eq!(control.classify(failed()), StepError::Paused);
        control.cancel();
        assert_eq!(control.classify(failed()), StepError::Cancelled);
        assert_eq!(control.classify(StepError::Paused), StepError::Paused);
    }

    /// A child that runs for ~30 s unless killed.
    fn slow_child() -> Command {
        #[cfg(windows)]
        {
            let mut cmd = process_cmd::new("ping");
            cmd.args(["-n", "30", "127.0.0.1"]);
            cmd
        }
        #[cfg(not(windows))]
        {
            let mut cmd = process_cmd::new("sleep");
            cmd.arg("30");
            cmd
        }
    }

    #[test]
    fn a_run_killed_by_a_stop_reports_that_stop() {
        // The data-folder move pauses the running job (or the shared control) while pip or
        // git runs: the error says "paused", typed, not "failed to run …".
        for (stop, want) in [
            (JobControl::pause as fn(&JobControl), StepError::Paused),
            (JobControl::cancel, StepError::Cancelled),
        ] {
            let job = JobControl::new();
            let asker = {
                let job = job.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(300));
                    stop(&job);
                })
            };
            let err = with_control(&job, || run_output(&mut slow_child())).unwrap_err();
            asker.join().unwrap();
            assert_eq!(stop_reason(&err), Some(want.clone()));
            assert_eq!(err.to_string(), want.to_string());
        }
    }

    #[test]
    fn a_run_asked_to_stop_before_it_starts_reports_the_stop() {
        let job = JobControl::new();
        job.pause();
        let mut cmd = process_cmd::new("this-program-does-not-exist-ogs");
        let err =
            with_control(&job, || run_output_timed(&mut cmd, Duration::from_secs(30))).unwrap_err();
        assert_eq!(stop_reason(&err), Some(StepError::Paused));
    }

    #[test]
    fn other_run_errors_carry_no_stop() {
        let err = run_output_timed(&mut slow_child(), Duration::from_millis(300)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(stop_reason(&err), None);
        let missing =
            run_output(&mut process_cmd::new("this-program-does-not-exist-ogs")).unwrap_err();
        assert_eq!(stop_reason(&missing), None);
        // A plain interruption that no job asked for is not a stop either.
        let plain = io::Error::new(io::ErrorKind::Interrupted, "stopped before it finished");
        assert_eq!(stop_reason(&plain), None);
    }

    #[test]
    fn with_control_scopes_the_thread_control() {
        let job = JobControl::new();
        job.cancel();
        assert_eq!(checkpoint(), Ok(()), "outside a job: the unmanaged control");
        with_control(&job, || {
            assert_eq!(checkpoint(), Err(StepError::Cancelled));
            let inner = JobControl::new();
            with_control(&inner, || assert_eq!(checkpoint(), Ok(())));
            assert_eq!(checkpoint(), Err(StepError::Cancelled));
        });
        assert_eq!(checkpoint(), Ok(()));

        // A panic inside still restores the outer control.
        let caught = std::panic::catch_unwind(|| with_control(&job, || panic!("boom")));
        assert!(caught.is_err());
        assert_eq!(checkpoint(), Ok(()));

        // Other threads never see this thread's job.
        with_control(&job, || {
            std::thread::spawn(|| assert_eq!(checkpoint(), Ok(())))
                .join()
                .unwrap();
        });
    }
}
