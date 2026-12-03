use super::state::AppState;
use super::util::run_blocking;
use crate::app_paths::{self, DataDirInfo, DataDirProgress, SetDataDirResult};
use crate::comfy;
use crate::comfy_queue;
use crate::db::RuntimeStatus;
use crate::download_manager;
use crate::generate;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

/// Pause studio + download work and stop Comfy so the data root can move safely.
fn prepare_for_relocate(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let _ = app.emit(
        "data-dir://progress",
        DataDirProgress {
            stage: "preparing".into(),
            message: "Pausing queue and stopping ComfyUI…".into(),
            current: 0,
            total: 1,
        },
    );
    pause_all_studio_jobs(app, state)?;
    pause_all_downloads(app)?;
    stop_runtime(app, state)?;
    wait_workers_idle(state, Duration::from_secs(8))?;
    Ok(())
}

fn pause_all_studio_jobs(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let jobs = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_active_jobs()?
    };
    if jobs.is_empty() {
        comfy_queue::clear_all(app);
        return Ok(());
    }

    {
        let mut paused = state.paused_jobs.lock().map_err(|e| e.to_string())?;
        for job in &jobs {
            paused.insert(job.id.clone());
        }
    }
    {
        let mut cancelled = state.cancelled_jobs.lock().map_err(|e| e.to_string())?;
        for job in &jobs {
            cancelled.insert(job.id.clone());
        }
    }

    let port = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(comfy::ENGINE)?
            .and_then(|r| r.port)
            .unwrap_or(comfy::DEFAULT_PORT as i64) as u16
    };
    let _ = generate::interrupt(port);

    // Drop in-memory queue immediately so nothing promotes while we stop the runtime.
    comfy_queue::clear_all(app);

    for job in &jobs {
        if job.status == "paused" {
            continue;
        }
        if let Ok(db) = state.db.lock() {
            if let Ok(updated) = db.update_job_status(&job.id, "paused", None) {
                let _ = app.emit("jobs://updated", &updated);
            }
        }
        let _ = app.emit(
            "jobs://progress",
            serde_json::json!({
                "jobId": job.id,
                "stage": "paused",
                "message": "Paused — changing data folder",
            }),
        );
    }
    Ok(())
}

fn pause_all_downloads(app: &AppHandle) -> Result<(), String> {
    let snap = download_manager::snapshot(app)?;
    let mut ids: Vec<String> = Vec::new();
    if let Some(active) = snap.active {
        ids.push(active.id);
    }
    for job in snap.queued {
        ids.push(job.id);
    }
    for id in ids {
        let _ = download_manager::pause_job(app, &id);
    }
    Ok(())
}

fn stop_runtime(app: &AppHandle, state: &AppState) -> Result<(), String> {
    comfy::stop(&state.processes)?;
    let runtime = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(comfy::ENGINE)?
    };
    if let Some(rt) = runtime {
        if rt.status != RuntimeStatus::Stopped {
            let updated = {
                let db = state.db.lock().map_err(|e| e.to_string())?;
                db.update_runtime_status(&rt.id, RuntimeStatus::Stopped, rt.port, None)?
            };
            let _ = app.emit("runtimes://updated", &updated);
        }
    }
    Ok(())
}

fn wait_workers_idle(state: &AppState, timeout: Duration) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let active = state
            .active_generate_jobs
            .lock()
            .map_err(|e| e.to_string())?;
        if active.is_empty() {
            return Ok(());
        }
        if started.elapsed() >= timeout {
            drop(active);
            if let Ok(mut jobs) = state.active_generate_jobs.lock() {
                jobs.clear();
            }
            return Ok(());
        }
        drop(active);
        thread::sleep(Duration::from_millis(100));
    }
}

#[tauri::command]
#[specta::specta]
pub async fn get_data_dir_info(app: AppHandle) -> Result<DataDirInfo, String> {
    run_blocking(move || app_paths::data_dir_info(&app)).await
}

#[tauri::command]
#[specta::specta]
pub fn pick_data_dir(app: AppHandle) -> Result<Option<String>, String> {
    app_paths::pick_data_dir(&app)
}

#[tauri::command]
#[specta::specta]
pub fn is_data_dir_moving() -> bool {
    app_paths::is_move_in_progress()
}

#[tauri::command]
#[specta::specta]
pub async fn set_data_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<SetDataDirResult, String> {
    let requested = match path {
        None => None,
        Some(p) => {
            let trimmed = p.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(PathBuf::from(trimmed))
            }
        }
    };

    let locator = app_paths::locator_dir(&app)?;
    let current = app_paths::resolve_data_dir(&locator);
    let target = app_paths::set_data_dir_destination(&locator, requested.as_deref())?;
    // Same predicate `set_data_dir` uses — Default under MSIX is preferred, not locator.
    let moving = !app_paths::paths_equal(&current, &target);

    if !moving {
        return app_paths::set_data_dir(&app, requested.as_deref(), false);
    }

    if app_paths::is_move_in_progress() {
        return Err("A data folder move is already in progress".into());
    }
    app_paths::set_move_in_progress(true);

    let prep_result = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let state = app.state::<AppState>();
            prepare_for_relocate(&app, &state)
        }
    })
    .await
    .map_err(|e| e.to_string());

    if let Err(e) = prep_result {
        app_paths::set_move_in_progress(false);
        return Err(e);
    }
    if let Err(e) = prep_result.unwrap() {
        app_paths::set_move_in_progress(false);
        return Err(e);
    }

    {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        if let Err(e) = db.close_disk() {
            app_paths::set_move_in_progress(false);
            return Err(e);
        }
    }

    let move_app = app.clone();
    let requested_clone = requested.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        app_paths::set_data_dir(&move_app, requested_clone.as_deref(), true)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|inner| inner);

    match &result {
        Ok(r) if r.needs_restart => {
            let _ = app.emit(
                "data-dir://progress",
                DataDirProgress {
                    stage: "done".into(),
                    message: "Move complete — restarting…".into(),
                    current: 1,
                    total: 1,
                },
            );
            // Keep move-in-progress until relaunch exits the process.
        }
        Ok(_) => {
            app_paths::set_move_in_progress(false);
            reopen_live_db(&app, &state);
        }
        Err(err) => {
            app_paths::set_move_in_progress(false);
            reopen_live_db(&app, &state);
            let _ = app.emit(
                "data-dir://progress",
                DataDirProgress {
                    stage: "error".into(),
                    message: err.clone(),
                    current: 0,
                    total: 1,
                },
            );
        }
    }

    result
}

fn reopen_live_db(app: &AppHandle, state: &AppState) {
    let Ok(dir) = app_paths::app_data_dir(app) else {
        return;
    };
    let Ok(mut db) = state.db.lock() else {
        return;
    };
    if let Err(e) = db.reopen(&dir) {
        log::error!("reopen db after set_data_dir: {e}");
    }
}

#[tauri::command]
#[specta::specta]
pub async fn open_data_dir(app: AppHandle) -> Result<String, String> {
    run_blocking(move || app_paths::open_data_dir(&app)).await
}

/// Open the app's log folder in the OS file manager; returns its path.
#[tauri::command]
#[specta::specta]
pub async fn open_logs_dir(app: AppHandle) -> Result<String, String> {
    run_blocking(move || app_paths::open_logs_dir(&app)).await
}

#[tauri::command]
#[specta::specta]
pub fn relaunch_app(app: AppHandle) -> Result<(), String> {
    // Exit first, then start the new copy. The `Exit` event releases the
    // single-instance lock; spawning before that would make the new copy see this
    // one still running, focus it, and quit.
    app.request_restart();
    Ok(())
}
