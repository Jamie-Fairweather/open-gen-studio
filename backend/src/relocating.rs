//! The "relocating" gate, held while the data folder moves.
//!
//! Built like the install gate (`gpu_jobs` lane hold + `RuntimeInstall::ensure_installed`):
//! while it is held the GPU lane stays shut so waiting jobs stay queued, nothing starts
//! ComfyUI, the download worker picks up no job, and new studio jobs are refused with a plain
//! reason. [`drain`] then waits for every worker kind to confirm it has let go of its files.
//!
//! A move that succeeded keeps the gate held until the app restarts: the live session still
//! points at the old folder, which is gone.

use crate::gpu_jobs::{self, LaneHold};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static RELOCATING: AtomicBool = AtomicBool::new(false);

/// Why a job, download or ComfyUI start was refused while the gate is held.
pub const RELOCATING_MESSAGE: &str =
    "The data folder is being moved - wait for it to finish (or restart if it already did)";

/// Shut the gate: hold the GPU lane and refuse new starts, jobs and downloads.
///
/// `pause_running` runs once the lane is held (no waiting job can start any more) but before
/// anything is refused. So the work it pauses (the running studio job, a ComfyUI start outside
/// a job) has its Pause set before it can meet the gate's refusal ([`RELOCATING_MESSAGE`]):
/// however it then stops, it stops paused, never failed. Returns what `pause_running` did.
pub fn hold<T>(pause_running: impl FnOnce() -> T) -> T {
    gpu_jobs::set_hold(LaneHold::Relocate, true);
    let paused = pause_running();
    RELOCATING.store(true, Ordering::SeqCst);
    paused
}

/// Open the gate again (the move failed, or never needed a restart).
pub fn release() {
    RELOCATING.store(false, Ordering::SeqCst);
    gpu_jobs::set_hold(LaneHold::Relocate, false);
}

/// True while a data-folder move holds the gate.
pub fn is_held() -> bool {
    RELOCATING.load(Ordering::SeqCst)
}

/// `Ok` unless a data-folder move holds the gate.
///
/// # Errors
/// [`RELOCATING_MESSAGE`] while the gate is held.
pub fn ensure_not_relocating() -> Result<(), String> {
    if is_held() {
        Err(RELOCATING_MESSAGE.into())
    } else {
        Ok(())
    }
}

/// One kind of worker the move waits for (downloads, image generation, …).
pub struct WorkerProbe<'a> {
    /// What the user calls it, for the "didn't stop" message.
    name: &'static str,
    /// Asks the worker to stop (again, if needed) and says whether it has.
    stopped: Box<dyn FnMut() -> bool + 'a>,
}

impl<'a> WorkerProbe<'a> {
    /// A probe named `name`; `stopped` is polled until it returns true.
    pub fn new(name: &'static str, stopped: impl FnMut() -> bool + 'a) -> Self {
        Self {
            name,
            stopped: Box::new(stopped),
        }
    }
}

/// Poll every probe until all report stopped. A probe that has stopped is not asked again.
///
/// # Errors
/// After `timeout`, names the kinds that are still busy. The caller must abort the move:
/// open files are what make it fail, and a half-written model could be copied across.
pub fn drain(
    probes: &mut [WorkerProbe<'_>],
    timeout: Duration,
    poll: Duration,
) -> Result<(), String> {
    let started = Instant::now();
    let mut done = vec![false; probes.len()];
    loop {
        for (probe, done) in probes.iter_mut().zip(done.iter_mut()) {
            if !*done {
                *done = (probe.stopped)();
            }
        }
        if done.iter().all(|d| *d) {
            return Ok(());
        }
        if started.elapsed() >= timeout {
            let busy: Vec<&str> = probes
                .iter()
                .zip(&done)
                .filter(|(_, done)| !**done)
                .map(|(probe, _)| probe.name)
                .collect();
            return Err(format!(
                "The data folder wasn't moved: {} didn't stop within {} seconds. \
                 Everything was resumed - try again once it finishes.",
                busy.join(", "),
                timeout.as_secs()
            ));
        }
        thread::sleep(poll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    const POLL: Duration = Duration::from_millis(10);

    /// A worker that only lets go of its files `after` it was asked to stop.
    fn slow_worker(after: Duration) -> Arc<AtomicBool> {
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = stopped.clone();
        thread::spawn(move || {
            thread::sleep(after);
            flag.store(true, Ordering::SeqCst);
        });
        stopped
    }

    #[test]
    fn waits_for_a_worker_that_is_slow_to_stop() {
        let worker = slow_worker(Duration::from_millis(200));
        let started = Instant::now();
        let mut asked = 0;
        let mut probes = [WorkerProbe::new("downloads", || {
            asked += 1;
            worker.load(Ordering::SeqCst)
        })];
        drain(&mut probes, Duration::from_secs(5), POLL).unwrap();
        drop(probes);
        assert!(
            started.elapsed() >= Duration::from_millis(200),
            "returned before the worker stopped"
        );
        assert!(asked > 1, "the worker is asked again while it winds down");
    }

    #[test]
    fn aborts_and_names_the_workers_that_never_stop() {
        let quick = slow_worker(Duration::ZERO);
        let mut probes = [
            WorkerProbe::new("downloads", || quick.load(Ordering::SeqCst)),
            WorkerProbe::new("image generation", || false),
            WorkerProbe::new("Prompt Tools", || false),
        ];
        let err = drain(&mut probes, Duration::from_millis(100), POLL).unwrap_err();
        assert!(err.contains("image generation, Prompt Tools"), "{err}");
        assert!(!err.contains("downloads"), "{err}");
        assert!(err.contains("wasn't moved"), "{err}");
    }

    #[test]
    fn a_stopped_worker_is_not_asked_again() {
        let mut asks = 0;
        let late = slow_worker(Duration::from_millis(50));
        let mut probes = [
            WorkerProbe::new("ComfyUI start-up", || {
                asks += 1;
                true
            }),
            WorkerProbe::new("downloads", || late.load(Ordering::SeqCst)),
        ];
        drain(&mut probes, Duration::from_secs(5), POLL).unwrap();
        drop(probes);
        assert_eq!(asks, 1);
    }

    #[test]
    fn idle_workers_return_at_once() {
        let started = Instant::now();
        drain(&mut [], Duration::from_secs(5), POLL).unwrap();
        let mut probes = [WorkerProbe::new("downloads", || true)];
        drain(&mut probes, Duration::from_secs(5), POLL).unwrap();
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
