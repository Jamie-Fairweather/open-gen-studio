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
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// How a runtime download job ended. A paused job has not ended and keeps `installing`.
pub(crate) enum Outcome<'a> {
    Done,
    Failed(&'a str),
    Cancelled,
}

const CANCELLED_MESSAGE: &str = "ComfyUI install was cancelled before it finished";

/// Mark the runtime `installing` and hold the GPU lane. Safe to call again on resume.
pub(crate) fn begin(app: &AppHandle) -> Result<(), String> {
    gpu_jobs::set_hold(LaneHold::Install, true);
    let state = app.state::<AppState>();
    let row = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        // No port: ComfyUI gets a free one each launch.
        db.begin_runtime_install(comfy::ENGINE, comfy::pinned_version(), None)?
    };
    let _ = RuntimeUpdated(row).emit(app);
    Ok(())
}

/// Settle the install state when the job ends and release the GPU lane. A finished install
/// also deletes the portable downloads it no longer needs.
pub(crate) fn finish(app: &AppHandle, outcome: Outcome<'_>) {
    let done = matches!(outcome, Outcome::Done);
    if let Some(row) = settle(app, outcome) {
        let _ = RuntimeUpdated(row).emit(app);
    }
    gpu_jobs::set_hold(LaneHold::Install, false);
    if done {
        comfy::remove_stale_portable_archives(app);
    }
}

fn settle(app: &AppHandle, outcome: Outcome<'_>) -> Option<RuntimeInstall> {
    // Read (and reset) even when the row is missing, so the next job starts clean.
    let replaced = comfy::take_replaced_flag();
    let state = app.state::<AppState>();
    let db = state.db.lock().ok()?;
    let row = db.get_runtime_by_engine(comfy::ENGINE).ok()??;
    let survived = comfy::old_install_survived(&row.install_path, replaced);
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
