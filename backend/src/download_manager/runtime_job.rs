//! Install-state bookkeeping for the ComfyUI runtime download job.
//!
//! The runtime row reads `installing` from the moment the job starts until it ends, and the
//! GPU lane is held for the same span, so no generate / Prompt Tools job starts ComfyUI
//! against a folder that is being swapped for a fresh extract.

use crate::comfy;
use crate::commands::AppState;
use crate::db::{RuntimeInstall, RuntimeInstallState};
use crate::gpu_jobs::{self, LaneHold};
use crate::ipc::RuntimeUpdated;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// How a runtime download job ended. A paused job has not ended and keeps `installing`.
pub(crate) enum Outcome<'a> {
    Done,
    Failed(&'a str),
    Cancelled,
}

const CANCELLED_MESSAGE: &str = "ComfyUI install was cancelled before it finished";

/// Set when the runtime did not read `installed` (or `installing`) as the current job began:
/// a retry of an install that never finished. Such a job can't leave the runtime installed by
/// failing, even when the files it left start. Unknown after an app restart mid-job (the row
/// then reads `installing`), when it stays clear and the files decide.
static NOT_INSTALLED_BEFORE_JOB: AtomicBool = AtomicBool::new(false);

/// Mark the runtime `installing` and hold the GPU lane. Safe to call again on resume.
pub(crate) fn begin(app: &AppHandle) -> Result<(), String> {
    gpu_jobs::set_hold(LaneHold::Install, true);
    let state = app.state::<AppState>();
    let row = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let before = db
            .get_runtime_by_engine(comfy::ENGINE)?
            .map(|r| r.install_state);
        if let Some(not_installed) = not_installed_at_begin(before) {
            NOT_INSTALLED_BEFORE_JOB.store(not_installed, Ordering::SeqCst);
        }
        // No port: ComfyUI gets a free one each launch.
        db.begin_runtime_install(comfy::ENGINE, comfy::pinned_version(), None)?
    };
    let _ = RuntimeUpdated(row).emit(app);
    Ok(())
}

/// What [`begin`] records in [`NOT_INSTALLED_BEFORE_JOB`] for the row's state `before` it,
/// or `None` to keep what the job's first begin saw (a resume finds the row `installing`).
fn not_installed_at_begin(before: Option<RuntimeInstallState>) -> Option<bool> {
    match before {
        Some(RuntimeInstallState::Installing) => None,
        Some(RuntimeInstallState::Installed) => Some(false),
        _ => Some(true),
    }
}

/// Settle the install state when the job ends and release the GPU lane. A finished install
/// also deletes the portable downloads it no longer needs.
pub(crate) fn finish(app: &AppHandle, outcome: Outcome<'_>) {
    let done = matches!(outcome, Outcome::Done);
    // Released even if settling the row panics (the worker catches it): a hold left behind
    // would keep every studio job waiting until the app restarts.
    let hold = ReleaseInstallHold;
    if let Some(row) = settle(app, outcome) {
        let _ = RuntimeUpdated(row).emit(app);
    }
    drop(hold);
    if done {
        comfy::remove_stale_portable_archives(app);
    }
}

/// Releases the GPU lane's [`LaneHold::Install`] when dropped, also during a panic.
struct ReleaseInstallHold;

impl Drop for ReleaseInstallHold {
    fn drop(&mut self) {
        gpu_jobs::set_hold(LaneHold::Install, false);
    }
}

fn settle(app: &AppHandle, outcome: Outcome<'_>) -> Option<RuntimeInstall> {
    // Read (and reset) even when the row is missing, so the next job starts clean.
    let replaced = comfy::take_replaced_flag();
    let not_installed_before = NOT_INSTALLED_BEFORE_JOB.swap(false, Ordering::SeqCst);
    let state = app.state::<AppState>();
    let db = state.db.lock().ok()?;
    let row = db.get_runtime_by_engine(comfy::ENGINE).ok()??;
    let survived =
        !not_installed_before && comfy::old_install_survived(&row.install_path, replaced);
    let (install_state, error) = settled_state(&outcome, survived);
    db.set_runtime_install_state(&row.id, install_state, error)
        .ok()
}

/// The install state a runtime job leaves. A failed or cancelled job that never replaced the
/// old ComfyUI (`old_survived`) leaves it installed: the new tree is only swapped in once it
/// has been checked, so the old one still runs. The failure itself is still reported as the
/// download job's error.
fn settled_state<'a>(
    outcome: &Outcome<'a>,
    old_survived: bool,
) -> (RuntimeInstallState, Option<&'a str>) {
    match outcome {
        Outcome::Done => (RuntimeInstallState::Installed, None),
        _ if old_survived => (RuntimeInstallState::Installed, None),
        Outcome::Failed(err) => (RuntimeInstallState::Failed, Some(*err)),
        Outcome::Cancelled => (RuntimeInstallState::Failed, Some(CANCELLED_MESSAGE)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_job_that_began_on_an_installed_runtime_can_leave_it_installed() {
        assert_eq!(
            not_installed_at_begin(Some(RuntimeInstallState::Installed)),
            Some(false)
        );
        // A retry of an install that never finished: failing again must read failed.
        assert_eq!(
            not_installed_at_begin(Some(RuntimeInstallState::Failed)),
            Some(true)
        );
        assert_eq!(not_installed_at_begin(None), Some(true));
        // Resume: keep what the first begin saw.
        assert_eq!(
            not_installed_at_begin(Some(RuntimeInstallState::Installing)),
            None
        );
    }

    #[test]
    fn a_failed_update_that_never_swapped_keeps_the_old_install() {
        assert_eq!(
            settled_state(&Outcome::Failed("disk full"), true),
            (RuntimeInstallState::Installed, None)
        );
        assert_eq!(
            settled_state(&Outcome::Cancelled, true),
            (RuntimeInstallState::Installed, None)
        );
        assert_eq!(
            settled_state(&Outcome::Failed("disk full"), false),
            (RuntimeInstallState::Failed, Some("disk full"))
        );
        assert_eq!(
            settled_state(&Outcome::Cancelled, false),
            (RuntimeInstallState::Failed, Some(CANCELLED_MESSAGE))
        );
        assert_eq!(
            settled_state(&Outcome::Done, false),
            (RuntimeInstallState::Installed, None)
        );
    }
}
