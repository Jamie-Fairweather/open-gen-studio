use super::state::AppState;
use super::util::{now_secs, run_blocking};
use crate::blueprints::open_path_in_os;
use crate::comfy;
use crate::db::{RuntimeInstall, RuntimeInstallState, RuntimeStatus};
use crate::download_manager::{self, DownloadSpec, EnsureOpts};
use crate::prompt_tools;
use crate::relocating;
use crate::upscale;
use std::path::Path;
use tauri::{AppHandle, Emitter, Manager, State};

/// Health polls (2 s apart) before a start counts as failed.
/// Cold start: CUDA + Manager + custom nodes can exceed 2 minutes on VMs.
const START_HEALTH_ATTEMPTS: u32 = 90;

#[tauri::command]
#[specta::specta]
pub fn list_runtimes(state: State<'_, AppState>) -> Result<Vec<RuntimeInstall>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_runtimes()
}

/// Force-reinstall the pinned portable via the Download Manager (Settings → Reinstall).
/// Already-downloaded archives still appear as a completed download step.
#[tauri::command]
#[specta::specta]
pub async fn install_comfyui(app: AppHandle) -> Result<RuntimeInstall, String> {
    run_blocking(move || enqueue_comfy_install(&app, &app.state::<AppState>(), true)).await
}

/// Whether launch should queue a (non-forced) install. Only the install state and the files on
/// disk count: a failed *start* never queues a reinstall.
pub fn comfy_needs_install(app: &AppHandle, state: &AppState) -> Result<bool, String> {
    let kind = match comfy::portable_kind_for_app(app) {
        Ok(k) => k,
        // Mixed vendors unset — wait for first-run picker; do not auto-install.
        Err(_) => return Ok(false),
    };
    let db = state.db.lock().map_err(|e| e.to_string())?;
    match db.get_runtime_by_engine(comfy::ENGINE)? {
        // "installing" after a crash means a stalled job - retry. Pin mismatch → migrate to
        // the version this app release requires.
        Some(r) => Ok(r.install_state != RuntimeInstallState::Installed
            || !comfy::portable_install_usable(&r.install_path, kind)),
        None => Ok(true),
    }
}

/// `force` = re-run Download Manager steps even when pin already matches (user Reinstall).
/// Jobs always appear in Downloads; HTTP steps mark complete when the archive is cached.
pub fn enqueue_comfy_install(
    app: &AppHandle,
    state: &AppState,
    force: bool,
) -> Result<RuntimeInstall, String> {
    let _ = download_manager::ensure(
        app,
        DownloadSpec::Runtime {
            engine: comfy::ENGINE.into(),
        },
        EnsureOpts { force },
    )?;
    let db = state.db.lock().map_err(|e| e.to_string())?;
    if let Some(r) = db.get_runtime_by_engine(comfy::ENGINE)? {
        return Ok(r);
    }
    // The worker writes the row when the job starts; until then return an unsaved placeholder.
    Ok(RuntimeInstall {
        id: uuid::Uuid::new_v4().to_string(),
        engine: comfy::ENGINE.into(),
        version: comfy::pinned_version().into(),
        install_path: String::new(),
        port: None,
        install_state: RuntimeInstallState::Installing,
        status: RuntimeStatus::Stopped,
        error: None,
        last_start_error: None,
        created_at: now_secs(),
        updated_at: now_secs(),
    })
}

/// Marks ComfyUI "starting" and returns at once. The preflight (VC++ check, Manager deps, torch
/// probe), the spawn and the health wait all run in a background thread, after the "already
/// running?" check and under the start lock. A failed start only sets `last_start_error` (the
/// install stays usable) and is reported by `runtimes://updated` + `runtimes://progress` "error".
#[tauri::command]
#[specta::specta]
pub async fn start_comfyui(app: AppHandle) -> Result<RuntimeInstall, String> {
    run_blocking(move || begin_start(&app)).await
}

fn begin_start(app: &AppHandle) -> Result<RuntimeInstall, String> {
    // Refuse before the row reads "starting": the launch auto-start must not touch a folder
    // that is being moved. `comfy::start` checks again under its start lock.
    relocating::ensure_not_relocating()?;
    let state = app.state::<AppState>();
    let runtime = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(comfy::ENGINE)?
            .ok_or_else(|| "ComfyUI is not installed".to_string())?
    };
    runtime.ensure_installed()?;
    if matches!(
        runtime.status,
        RuntimeStatus::Starting | RuntimeStatus::Running
    ) && comfy::is_process_alive(&state.processes)?
    {
        return Ok(runtime);
    }

    let (starting, stops_seen) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        // Read under the DB lock: Stop bumps the count before it writes "stopped", so a Stop
        // that cancels this start always lands its row after our "starting".
        let stops_seen = comfy::stop_count(&state.processes)?;
        // The port is picked at spawn; the row gets it once ComfyUI is healthy.
        let starting =
            db.update_runtime_status(&runtime.id, RuntimeStatus::Starting, None, None)?;
        (starting, stops_seen)
    };
    let _ = app.emit("runtimes://updated", &starting);
    emit_start_progress(app, "start", "Starting runtime…");

    let app_bg = app.clone();
    std::thread::spawn(move || run_start(&app_bg, &runtime, stops_seen));

    Ok(starting)
}

/// Background half of [`start_comfyui`]: preflight + spawn, then wait for health.
fn run_start(app: &AppHandle, runtime: &RuntimeInstall, stops_seen: u64) {
    let state = app.state::<AppState>();
    let token = match comfy::start_unless_stopped(app, &state.processes, runtime, stops_seen) {
        Ok(token) => token,
        Err(err) => {
            // Stopped meanwhile: Stop already recorded "stopped", and nothing failed.
            if !comfy::stopped_since(&state.processes, stops_seen) {
                report_start_failure(app, &state, &runtime.id, err);
            }
            return;
        }
    };
    emit_start_progress(app, "start", "Waiting for runtime…");

    let result = comfy::wait_until_healthy(&state.processes, START_HEALTH_ATTEMPTS);
    // Stopped or restarted while we waited: this thread no longer speaks for the process.
    if !comfy::is_current_start(&state.processes, token) {
        return;
    }
    match result {
        Ok(port) => {
            if let Ok(db) = state.db.lock() {
                // Re-check under the DB lock: Stop writes "stopped" after it bumps the
                // token, so a Stop that landed after the check above can't be overwritten.
                if !comfy::is_current_start(&state.processes, token) {
                    return;
                }
                if let Ok(updated) = db.update_runtime_status(
                    &runtime.id,
                    RuntimeStatus::Running,
                    Some(port as i64),
                    None,
                ) {
                    let _ = app.emit("runtimes://updated", &updated);
                }
            }
            emit_start_progress(app, "ready", "Runtime is ready");
        }
        Err(err) => {
            // Only kill the process this start spawned, never a newer one.
            if !comfy::stop_if_current(&state.processes, token).unwrap_or(false) {
                return;
            }
            report_start_failure(app, &state, &runtime.id, err);
        }
    }
}

fn emit_start_progress(app: &AppHandle, stage: &str, message: &str) {
    let _ = app.emit(
        "runtimes://progress",
        comfy::RuntimeProgress {
            engine: comfy::ENGINE.into(),
            stage: stage.into(),
            message: message.into(),
        },
    );
}

/// Record a failed start and tell the UI (banner via the row, toast via the progress error).
fn report_start_failure(app: &AppHandle, state: &AppState, runtime_id: &str, err: String) {
    record_start_failure(app, state, runtime_id, &err);
    emit_start_progress(app, "error", &err);
}

/// Process is down after a failed start; keep the install as-is and remember why.
fn record_start_failure(app: &AppHandle, state: &AppState, runtime_id: &str, err: &str) {
    let Ok(db) = state.db.lock() else {
        return;
    };
    if let Ok(updated) =
        db.update_runtime_status(runtime_id, RuntimeStatus::Stopped, None, Some(err))
    {
        let _ = app.emit("runtimes://updated", &updated);
    }
}

/// Kill ComfyUI (taskkill on Windows) and record "stopped". Also cancels a start still in its
/// preflight.
#[tauri::command]
#[specta::specta]
pub async fn stop_comfyui(app: AppHandle) -> Result<RuntimeInstall, String> {
    run_blocking(move || stop_runtime(&app)).await
}

fn stop_runtime(app: &AppHandle) -> Result<RuntimeInstall, String> {
    let state = app.state::<AppState>();
    comfy::stop(&state.processes)?;
    let runtime = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(comfy::ENGINE)?
            .ok_or_else(|| "ComfyUI is not installed".to_string())?
    };
    let updated = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.update_runtime_status(&runtime.id, RuntimeStatus::Stopped, runtime.port, None)?
    };
    let _ = app.emit("runtimes://updated", &updated);
    Ok(updated)
}

/// Reveal ComfyUI's stdout/stderr log in the OS file manager (Start-failed banner → View log).
#[tauri::command]
#[specta::specta]
pub async fn reveal_comfyui_log(app: AppHandle) -> Result<String, String> {
    run_blocking(move || reveal_log(&app)).await
}

fn reveal_log(app: &AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    let fallback = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(comfy::ENGINE)?
            .filter(|r| !r.install_path.is_empty())
            .map(|r| Path::new(&r.install_path).join(comfy::LOG_FILE_NAME))
    };
    let path = comfy::last_log_path(&state.processes)
        .filter(|p| p.is_file())
        .or(fallback.filter(|p| p.is_file()))
        .ok_or_else(|| "No ComfyUI log yet - start ComfyUI first".to_string())?;
    open_path_in_os(&path)?;
    Ok(path.display().to_string())
}

/// Process + `/system_stats` health of the ComfyUI this app spawned (an HTTP probe of up to 3 s).
#[tauri::command]
#[specta::specta]
pub async fn comfyui_status(app: AppHandle) -> Result<crate::ipc::ComfyStatus, String> {
    run_blocking(move || comfy_status(&app)).await
}

fn comfy_status(app: &AppHandle) -> Result<crate::ipc::ComfyStatus, String> {
    let state = app.state::<AppState>();
    let runtime = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(comfy::ENGINE)?
    };
    // Alive is checked first; a server on the port only counts when it identifies as ours.
    let port = comfy::live_port(&state.processes)?;
    let process_alive = port.is_some();
    let healthy = comfy::healthy_port(&state.processes)?.is_some();

    Ok(crate::ipc::ComfyStatus {
        process_alive,
        healthy,
        port,
        runtime,
    })
}

/// Expected vs installed pins for ComfyUI + managed custom nodes (Settings).
#[tauri::command]
#[specta::specta]
pub async fn runtime_pins_status(app: AppHandle) -> Result<crate::pins::RuntimePinsStatus, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let runtime = {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            db.get_runtime_by_engine(comfy::ENGINE)?
        };
        let comfy_build_installed = runtime
            .as_ref()
            .filter(|r| !r.install_path.is_empty())
            .and_then(|r| comfy::installed_portable_kind(Path::new(&r.install_path)));
        Ok(crate::pins::RuntimePinsStatus {
            comfy: comfy::comfy_pin_status(&app, runtime.as_ref()),
            nodes: upscale::managed_nodes_pin_status(&app),
            comfy_build_expected: comfy::portable_kind_for_app(&app).ok(),
            comfy_build_installed,
        })
    })
    .await
}

/// `POST /free` to ComfyUI (up to 60 s).
#[tauri::command]
#[specta::specta]
pub async fn free_comfy_vram(app: AppHandle) -> Result<(), String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        prompt_tools::free_comfy_vram(&app, &state.db, &state.processes)
    })
    .await
}
