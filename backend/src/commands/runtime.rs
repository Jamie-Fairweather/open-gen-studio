use super::state::AppState;
use super::util::now_secs;
use crate::blueprints::open_path_in_os;
use crate::comfy;
use crate::db::{RuntimeInstall, RuntimeInstallState, RuntimeStatus};
use crate::download_manager::{self, DownloadSpec, EnsureOpts};
use crate::prompt_tools;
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
pub fn install_comfyui(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RuntimeInstall, String> {
    enqueue_comfy_install(&app, &state, true)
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
        EnsureOpts { wait: false, force },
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
        port: Some(comfy::DEFAULT_PORT as i64),
        install_state: RuntimeInstallState::Installing,
        status: RuntimeStatus::Stopped,
        error: None,
        last_start_error: None,
        created_at: now_secs(),
        updated_at: now_secs(),
    })
}

/// Spawns ComfyUI and returns immediately; health wait runs in a background thread.
/// A failed start only sets `last_start_error`; the install stays usable.
#[tauri::command]
#[specta::specta]
pub fn start_comfyui(app: AppHandle, state: State<'_, AppState>) -> Result<RuntimeInstall, String> {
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

    let port = runtime.port.unwrap_or(comfy::DEFAULT_PORT as i64) as u16;
    let token = match comfy::start(&app, &state.processes, &runtime, port) {
        Ok(token) => token,
        Err(err) => {
            record_start_failure(&app, &state, &runtime.id, port, &err);
            return Err(err);
        }
    };

    let starting = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.update_runtime_status(
            &runtime.id,
            RuntimeStatus::Starting,
            Some(port as i64),
            None,
        )?
    };
    let _ = app.emit("runtimes://updated", &starting);
    let _ = app.emit(
        "runtimes://progress",
        comfy::RuntimeProgress {
            engine: comfy::ENGINE.into(),
            stage: "start".into(),
            message: "Waiting for runtime…".into(),
        },
    );

    let app_bg = app.clone();
    let runtime_id = runtime.id.clone();
    std::thread::spawn(move || {
        let state = app_bg.state::<AppState>();
        let result = comfy::wait_until_healthy(&state.processes, port, START_HEALTH_ATTEMPTS);
        // Stopped or restarted while we waited: this thread no longer speaks for the process.
        if !comfy::is_current_start(&state.processes, token) {
            return;
        }
        match result {
            Ok(()) => {
                if let Ok(db) = state.db.lock() {
                    // Re-check under the DB lock: Stop writes "stopped" after it bumps the
                    // token, so a Stop that landed after the check above can't be overwritten.
                    if !comfy::is_current_start(&state.processes, token) {
                        return;
                    }
                    if let Ok(updated) = db.update_runtime_status(
                        &runtime_id,
                        RuntimeStatus::Running,
                        Some(port as i64),
                        None,
                    ) {
                        let _ = app_bg.emit("runtimes://updated", &updated);
                    }
                }
                let _ = app_bg.emit(
                    "runtimes://progress",
                    comfy::RuntimeProgress {
                        engine: comfy::ENGINE.into(),
                        stage: "ready".into(),
                        message: "Runtime is ready".into(),
                    },
                );
            }
            Err(err) => {
                // Only kill the process this start spawned, never a newer one.
                if !comfy::stop_if_current(&state.processes, token).unwrap_or(false) {
                    return;
                }
                record_start_failure(&app_bg, &state, &runtime_id, port, &err);
                let _ = app_bg.emit(
                    "runtimes://progress",
                    comfy::RuntimeProgress {
                        engine: comfy::ENGINE.into(),
                        stage: "error".into(),
                        message: err,
                    },
                );
            }
        }
    });

    Ok(starting)
}

/// Process is down after a failed start; keep the install as-is and remember why.
fn record_start_failure(app: &AppHandle, state: &AppState, runtime_id: &str, port: u16, err: &str) {
    let Ok(db) = state.db.lock() else {
        return;
    };
    if let Ok(updated) = db.update_runtime_status(
        runtime_id,
        RuntimeStatus::Stopped,
        Some(port as i64),
        Some(err),
    ) {
        let _ = app.emit("runtimes://updated", &updated);
    }
}

#[tauri::command]
#[specta::specta]
pub fn stop_comfyui(app: AppHandle, state: State<'_, AppState>) -> Result<RuntimeInstall, String> {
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
pub fn reveal_comfyui_log(state: State<'_, AppState>) -> Result<String, String> {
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

#[tauri::command]
#[specta::specta]
pub fn comfyui_status(state: State<'_, AppState>) -> Result<crate::ipc::ComfyStatus, String> {
    let runtime = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(comfy::ENGINE)?
    };
    let process_alive = comfy::is_process_alive(&state.processes)?;
    let port = runtime
        .as_ref()
        .and_then(|r| r.port)
        .unwrap_or(comfy::DEFAULT_PORT as i64) as u16;
    let healthy = if process_alive {
        comfy::health(port)?
    } else {
        false
    };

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
pub fn runtime_pins_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::pins::RuntimePinsStatus, String> {
    let runtime = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(comfy::ENGINE)?
    };
    Ok(crate::pins::RuntimePinsStatus {
        comfy: comfy::comfy_pin_status(&app, runtime.as_ref()),
        nodes: upscale::managed_nodes_pin_status(&app),
    })
}

#[tauri::command]
#[specta::specta]
pub fn free_comfy_vram(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    prompt_tools::free_comfy_vram(&app, &state.db, &state.processes)
}
