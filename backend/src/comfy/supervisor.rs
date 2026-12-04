//! The one way to start, stop and watch our ComfyUI. Start, Generate, Prompt Tools and the
//! Creator all go through [`ensure_running`] (or [`start_in_background`] for the Start button),
//! so the runtime row, its start error and the crash watcher always follow the process.
//!
//! The port always comes from the process state (`comfy::process`), never from the row.

use super::paths::{emit_progress, ProcessState, RuntimeStage, ENGINE};
use super::process::{self, Watch, START_STOPPED};
use crate::commands::AppState;
use crate::db::{Db, RuntimeInstall, RuntimeStatus};
use crate::ipc::RuntimeUpdated;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Health polls (2 s apart) before a start counts as failed.
/// Cold start: CUDA + Manager + custom nodes can exceed 2 minutes on VMs.
const START_HEALTH_ATTEMPTS: u32 = 90;

/// How often the watcher checks that ComfyUI is still running.
const WATCH_INTERVAL: Duration = Duration::from_secs(1);

/// Why a start did not finish.
enum StartError {
    /// A Stop landed before the spawn; nothing failed and nothing is reported.
    Stopped,
    /// A Stop or another start took over while this one waited; that one reports the outcome.
    Superseded(String),
    /// This start failed. The row's `last_start_error` now says why.
    Failed(String),
    /// The GPU job this start ran for was paused or cancelled. Nothing failed: the row is
    /// "stopped" again when nothing was spawned, or a background thread follows ComfyUI's
    /// start to the end when it already was.
    JobStopped(String),
}

impl StartError {
    fn into_message(self) -> String {
        match self {
            Self::Stopped => START_STOPPED.into(),
            Self::Superseded(err) | Self::Failed(err) | Self::JobStopped(err) => err,
        }
    }
}

/// Port of the ComfyUI this app spawned, starting it first when it isn't up. Never a server
/// that merely answers on some port (e.g. the user's own ComfyUI).
///
/// A start marks the row "starting", then "running" on the port it got, or "stopped" with
/// `last_start_error` (the Start-failed banner) when it fails; a running ComfyUI gets a
/// watcher that reports a crash. Blocking and slow on a cold start.
///
/// # Errors
/// ComfyUI isn't installed, failed to start (the error ends with its log tail), or was stopped
/// before it was ready.
pub fn ensure_running(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
) -> Result<u16, String> {
    if let Some(port) = process::healthy_port(processes)? {
        return Ok(port);
    }
    runtime.ensure_installed()?;
    let (_, stops_seen) = mark_starting(app, db, processes, &runtime.id)?;
    finish_start(app, db, processes, runtime, stops_seen).map_err(StartError::into_message)
}

/// Stop ComfyUI and start a fresh one (new port), e.g. so it loads newly installed nodes.
///
/// # Errors
/// Same as [`ensure_running`].
pub fn restart(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
) -> Result<u16, String> {
    process::stop(processes)?;
    ensure_running(app, db, processes, runtime)
}

/// The Start button: marks ComfyUI "starting" and returns at once. The preflight (VC++ check,
/// Manager deps, torch probe), the spawn and the health wait run in a background thread. A
/// failed start sets `last_start_error` (the install stays usable) and is reported by
/// `runtimes://updated` + `runtimes://progress` "error".
///
/// # Errors
/// A data-folder move is running, or ComfyUI isn't installed.
pub fn start_in_background(app: &AppHandle) -> Result<RuntimeInstall, String> {
    // Refuse before the row reads "starting": the launch auto-start must not touch a folder
    // that is being moved. The start checks again under its start lock.
    crate::relocating::ensure_not_relocating()?;
    let state = app.state::<AppState>();
    let runtime = installed_row(&state.db)?;
    runtime.ensure_installed()?;
    if matches!(
        runtime.status,
        RuntimeStatus::Starting | RuntimeStatus::Running
    ) && process::is_process_alive(&state.processes)?
    {
        return Ok(runtime);
    }

    let (starting, stops_seen) = mark_starting(app, &state.db, &state.processes, &runtime.id)?;
    let app_bg = app.clone();
    std::thread::spawn(move || {
        let state = app_bg.state::<AppState>();
        if let Err(StartError::Failed(err)) =
            finish_start(&app_bg, &state.db, &state.processes, &runtime, stops_seen)
        {
            // The toast; the banner comes from the row.
            emit_progress(&app_bg, RuntimeStage::Error, &err);
        }
    });
    Ok(starting)
}

/// Kill ComfyUI (and a leftover from an earlier session) and record "stopped". Also cancels a
/// start still in its preflight. `None` when ComfyUI was never installed.
///
/// # Errors
/// The process or database lock is poisoned, or the row can't be written.
pub fn stop(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
) -> Result<Option<RuntimeInstall>, String> {
    process::stop(processes)?;
    let db = db.lock().map_err(|e| e.to_string())?;
    let Some(runtime) = db.get_runtime_by_engine(ENGINE)? else {
        return Ok(None);
    };
    if !runtime.install_path.is_empty() {
        process::kill_orphan(processes, Path::new(&runtime.install_path));
    }
    let updated =
        db.update_runtime_status(&runtime.id, RuntimeStatus::Stopped, runtime.port, None)?;
    let _ = RuntimeUpdated(updated.clone()).emit(app);
    Ok(Some(updated))
}

fn installed_row(db: &Mutex<Db>) -> Result<RuntimeInstall, String> {
    let db = db.lock().map_err(|e| e.to_string())?;
    db.get_runtime_by_engine(ENGINE)?
        .ok_or_else(|| "ComfyUI is not installed".to_string())
}

/// Write "starting" and return the row plus the stop count the start must honour.
fn mark_starting(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    runtime_id: &str,
) -> Result<(RuntimeInstall, u64), String> {
    let (starting, stops_seen) = {
        let db = db.lock().map_err(|e| e.to_string())?;
        // Read under the DB lock: Stop bumps the count before it writes "stopped", so a Stop
        // that cancels this start always lands its row after our "starting".
        let stops_seen = process::stop_count(processes)?;
        // The port is picked at spawn; the row gets it once ComfyUI is healthy.
        let starting = db.update_runtime_status(runtime_id, RuntimeStatus::Starting, None, None)?;
        (starting, stops_seen)
    };
    let _ = RuntimeUpdated(starting.clone()).emit(app);
    emit_progress(app, RuntimeStage::Start, "Starting runtime…");
    Ok((starting, stops_seen))
}

/// Preflight + spawn, then wait for health. Retries once with a new port when another program
/// took the free port before ComfyUI bound it.
///
/// Gives up soon after this thread's job control asks (a paused or cancelled GPU job): the
/// preflight and the wait for another start's lock check it, and so does the health wait.
fn finish_start(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
    stops_seen: u64,
) -> Result<u16, StartError> {
    let control = crate::download::current_control();
    let mut retried_port = false;
    loop {
        let token = match process::start_unless_stopped(app, processes, runtime, stops_seen) {
            Ok(token) => token,
            // Stopped meanwhile: Stop already recorded "stopped", and nothing failed.
            Err(_) if process::stopped_since(processes, stops_seen) => {
                return Err(StartError::Stopped)
            }
            // The job gave up before the spawn; that is not a failed start.
            Err(err) if control.stop_requested() => {
                abandon_start(app, db, processes, &runtime.id);
                return Err(StartError::JobStopped(err));
            }
            Err(err) => {
                record_failure(app, db, &runtime.id, &err);
                return Err(StartError::Failed(err));
            }
        };
        emit_progress(app, RuntimeStage::Start, "Waiting for runtime…");

        let err = match process::wait_until_healthy(processes, START_HEALTH_ATTEMPTS, || {
            control.stop_requested()
        }) {
            Ok(port) => return mark_running(app, db, processes, runtime, token, port),
            Err(err) => err,
        };
        if err == process::HEALTH_WAIT_STOPPED {
            // ComfyUI keeps starting for the next job; someone still has to record how it ends.
            follow_in_background(app, runtime.clone(), token);
            return Err(StartError::JobStopped(err));
        }
        // Stopped or restarted while we waited: this start no longer speaks for the process.
        if !process::is_current_start(processes, token) {
            return Err(StartError::Superseded(err));
        }
        if !retried_port
            && process::looks_like_port_taken(&err)
            && !process::is_process_alive(processes).unwrap_or(true)
        {
            log::warn!("ComfyUI's port was taken before it could bind; retrying on a new port");
            retried_port = true;
            continue;
        }
        // Only kill the process this start spawned, never a newer one.
        if !process::stop_if_current(processes, token).unwrap_or(false) {
            return Err(StartError::Superseded(err));
        }
        // The cause may be torch (a driver update, a broken pip step): probe next time.
        process::forget_torch_probe(processes);
        record_failure(app, db, &runtime.id, &err);
        return Err(StartError::Failed(err));
    }
}

/// A paused or cancelled job ended this start before the spawn: put the row back to "stopped"
/// with no error. Left alone when another start is in its preflight or ComfyUI is up, since
/// those record their own outcome.
fn abandon_start(app: &AppHandle, db: &Mutex<Db>, processes: &Mutex<ProcessState>, id: &str) {
    let Ok(db) = db.lock() else {
        return;
    };
    if process::start_in_progress() || process::is_process_alive(processes).unwrap_or(true) {
        return;
    }
    if let Ok(updated) = db.update_runtime_status(id, RuntimeStatus::Stopped, None, None) {
        let _ = RuntimeUpdated(updated.clone()).emit(app);
    }
}

/// The job that waited on start `token` was paused or cancelled; finish the health wait in a
/// background thread so the row still ends "running" (with its crash watcher) or records the
/// failed start.
fn follow_in_background(app: &AppHandle, runtime: RuntimeInstall, token: u64) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let (db, processes) = (&state.db, &state.processes);
        let err = match process::wait_until_healthy(processes, START_HEALTH_ATTEMPTS, || false) {
            Ok(port) => {
                let _ = mark_running(&app, db, processes, &runtime, token, port);
                return;
            }
            Err(err) => err,
        };
        // Only kill the process this start spawned, never a newer one.
        if !process::stop_if_current(processes, token).unwrap_or(false) {
            return;
        }
        process::forget_torch_probe(processes);
        record_failure(&app, db, &runtime.id, &err);
        // The toast; the banner comes from the row.
        emit_progress(&app, RuntimeStage::Error, &err);
    });
}

/// Record "running" on `port`, then watch the process.
fn mark_running(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
    token: u64,
    port: u16,
) -> Result<u16, StartError> {
    {
        let db = db.lock().map_err(|e| StartError::Failed(e.to_string()))?;
        // Checked under the DB lock: Stop writes "stopped" after it bumps the token, so a Stop
        // that landed meanwhile can't be overwritten.
        if !process::is_current_start(processes, token) {
            return Err(StartError::Superseded(
                "ComfyUI was stopped or restarted while it started".into(),
            ));
        }
        if let Ok(updated) =
            db.update_runtime_status(&runtime.id, RuntimeStatus::Running, Some(port as i64), None)
        {
            let _ = RuntimeUpdated(updated.clone()).emit(app);
        }
    }
    emit_progress(app, RuntimeStage::Ready, "Runtime is ready");
    watch(app, processes, token);
    Ok(port)
}

/// Process is down after a failed start; keep the install as-is and remember why.
fn record_failure(app: &AppHandle, db: &Mutex<Db>, runtime_id: &str, err: &str) {
    let Ok(db) = db.lock() else {
        return;
    };
    if let Ok(updated) =
        db.update_runtime_status(runtime_id, RuntimeStatus::Stopped, None, Some(err))
    {
        let _ = RuntimeUpdated(updated.clone()).emit(app);
    }
}

/// Follow start `token` in a background thread until it is stopped, replaced or exits. An
/// exit on its own is reported as a crash.
fn watch(app: &AppHandle, processes: &Mutex<ProcessState>, token: u64) {
    if !process::claim_watch(processes, token) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        loop {
            std::thread::sleep(WATCH_INTERVAL);
            match process::watch(&state.processes, token) {
                Ok(Watch::Running) => {}
                Ok(Watch::Replaced) | Err(_) => return,
                Ok(Watch::Exited) => {
                    report_exit(&app, &state.db, &state.processes, token);
                    return;
                }
            }
        }
    });
}

/// ComfyUI died on its own: "stopped" with the reason and log tail on the row (so the banner
/// shows it and nothing auto-starts it into the same crash), plus a `runtimes://progress`
/// "exited" event for the toast.
fn report_exit(app: &AppHandle, db: &Mutex<Db>, processes: &Mutex<ProcessState>, token: u64) {
    let message = process::exited_message(processes);
    log::error!("{message}");
    if let Ok(db) = db.lock() {
        // A start that already took over (or is in its preflight) owns the row now.
        let row = db.get_runtime_by_engine(ENGINE).ok().flatten();
        if let Some(row) = row.filter(|r| r.status != RuntimeStatus::Starting) {
            if process::is_current_start(processes, token) {
                if let Ok(updated) =
                    db.update_runtime_status(&row.id, RuntimeStatus::Stopped, None, Some(&message))
                {
                    let _ = RuntimeUpdated(updated.clone()).emit(app);
                }
            }
        }
    }
    emit_progress(app, RuntimeStage::Exited, &message);
}
