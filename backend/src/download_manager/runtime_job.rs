//! Install-state bookkeeping for the ComfyUI runtime download job.
//!
//! The runtime row reads `installing` from the moment the job starts until it ends, and the
//! GPU lane is held for the same span, so no generate / Prompt Tools job starts ComfyUI
//! against a folder that is being wiped and re-extracted.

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

/// Settle the install state when the job ends and release the GPU lane.
pub(crate) fn finish(app: &AppHandle, outcome: Outcome<'_>) {
    if let Some(row) = settle(app, outcome) {
        let _ = RuntimeUpdated(row).emit(app);
    }
    gpu_jobs::set_hold(LaneHold::Install, false);
}

fn settle(app: &AppHandle, outcome: Outcome<'_>) -> Option<RuntimeInstall> {
    let state = app.state::<AppState>();
    let db = state.db.lock().ok()?;
    let row = db.get_runtime_by_engine(comfy::ENGINE).ok()??;
    let (install_state, error) = match outcome {
        Outcome::Done => (RuntimeInstallState::Installed, None),
        Outcome::Failed(err) => (RuntimeInstallState::Failed, Some(err)),
        // Cancelled before the wipe leaves the old install intact; after it, it's gone.
        Outcome::Cancelled => {
            let usable = comfy::portable_kind_for_app(app)
                .map(|kind| comfy::portable_install_usable(&row.install_path, kind))
                .unwrap_or(false);
            if usable {
                (RuntimeInstallState::Installed, None)
            } else {
                (RuntimeInstallState::Failed, Some(CANCELLED_MESSAGE))
            }
        }
    };
    db.set_runtime_install_state(&row.id, install_state, error)
        .ok()
}
