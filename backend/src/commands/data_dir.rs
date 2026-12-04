use super::state::AppState;
use super::util::run_blocking;
use crate::app_paths::{self, DataDirInfo, DataDirProgress, SetDataDirResult};
use crate::comfy;
use crate::comfy_queue;
use crate::db::RuntimeStatus;
use crate::download;
use crate::download_manager;
use crate::generate;
use crate::job_workers::JobWorkerKind;
use crate::relocating::{self, WorkerProbe};
use std::cell::RefCell;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

/// Longest the move waits for jobs, downloads and a ComfyUI start-up to stop. After that it
/// gives up and resumes everything instead of moving files something still has open.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(60);
const DRAIN_POLL: Duration = Duration::from_millis(100);

/// Longest a failed move's resume waits for a worker that was still stopping.
const RESUME_WAIT: Duration = Duration::from_secs(30 * 60);

/// What the move paused, so a failed move resumes exactly that and nothing the user paused.
#[derive(Default)]
struct Paused {
    /// The studio job that held the GPU slot. Waiting jobs are never paused: the lane is
    /// held, so they stay queued and all come back after the move.
    job: Option<String>,
    /// Downloads that were running. Queued downloads stay queued behind the gate.
    downloads: Vec<String>,
}

/// Shut the relocating gate, pause what is running, stop ComfyUI, and wait until every worker
/// kind confirms it stopped. If anything fails, the move is aborted: the gate reopens and
/// what was paused resumes.
fn prepare_for_relocate(app: &AppHandle, state: &AppState) -> Result<Paused, String> {
    emit_stage(app, "preparing", "Pausing queue and stopping ComfyUI…");
    relocating::hold();
    let mut paused = Paused::default();
    if let Err(e) = pause_and_drain(app, state, &mut paused) {
        resume_paused_work(app, paused);
        return Err(e);
    }
    Ok(paused)
}

fn pause_and_drain(app: &AppHandle, state: &AppState, paused: &mut Paused) -> Result<(), String> {
    paused.job = pause_running_job(state)?;
    pause_running_downloads(app, state, &mut paused.downloads)?;
    stop_runtime(app, state)?;

    emit_stage(app, "preparing", "Waiting for jobs and downloads to stop…");
    let downloads = RefCell::new(std::mem::take(&mut paused.downloads));
    let workers = &state.job_workers;
    let mut probes = [
        WorkerProbe::new("a download", || {
            if !download_manager::worker_busy() {
                return true;
            }
            // The worker clears pause requests when it takes a job: ask until it stops.
            let _ = pause_running_downloads(app, state, &mut downloads.borrow_mut());
            false
        }),
        WorkerProbe::new("image generation", || {
            workers.all_idle(JobWorkerKind::Generate, comfy_queue::is_waiting)
        }),
        WorkerProbe::new("Prompt Tools", || {
            let idle = workers.all_idle(JobWorkerKind::PromptTool, comfy_queue::is_waiting);
            if !idle {
                // Image to Prompt fetches its own model weights; stop that transfer too.
                download::request_pause();
            }
            idle
        }),
        WorkerProbe::new("ComfyUI start-up", || !comfy::start_in_progress()),
    ];
    let drained = relocating::drain(&mut probes, DRAIN_TIMEOUT, DRAIN_POLL);
    drop(probes);
    paused.downloads = downloads.into_inner();
    drained?;
    // A start that was mid-preflight when the gate shut never spawns, but make sure.
    stop_runtime(app, state)
}

/// Pause the studio job holding the GPU slot (call with the lane already held, so no other
/// job can take it meanwhile). Its worker returns "paused" and records it.
fn pause_running_job(state: &AppState) -> Result<Option<String>, String> {
    let Some(item) = comfy_queue::running_job() else {
        return Ok(None);
    };
    state
        .paused_jobs
        .lock()
        .map_err(|e| e.to_string())?
        .insert(item.job_id.clone());
    state
        .cancelled_jobs
        .lock()
        .map_err(|e| e.to_string())?
        .insert(item.job_id.clone());
    // Only the ComfyUI we spawned; never interrupt another one.
    if let Ok(Some(port)) = comfy::live_port(&state.processes) {
        let _ = generate::interrupt(port);
    }
    Ok(Some(item.job_id))
}

/// Ask the running download to pause and remember it in `paused`.
fn pause_running_downloads(
    app: &AppHandle,
    state: &AppState,
    paused: &mut Vec<String>,
) -> Result<(), String> {
    let running = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_download_jobs_by_status(&["running"])?
    };
    for job in running {
        if !paused.contains(&job.id) {
            paused.push(job.id.clone());
        }
        download_manager::pause_job(app, &job.id)?;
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

/// Reopen the gate and resume what the move paused (the move failed or needed no restart).
/// The library must be open again. Runs in the background: a worker that had not stopped yet
/// is waited for first, so its own late "paused" can't land after the resume.
fn resume_paused_work(app: &AppHandle, paused: Paused) {
    relocating::release();
    // Also lets a download that never saw the pause request just carry on.
    download::clear_pause();
    let app = app.clone();
    thread::spawn(move || {
        let state = app.state::<AppState>();
        for id in paused.downloads {
            wait_for(|| {
                let status = state
                    .db
                    .lock()
                    .ok()
                    .and_then(|db| db.get_download_job(&id).ok().flatten())
                    .map(|job| job.status);
                status.as_deref() != Some("running")
            });
            if let Err(e) = download_manager::resume_job(&app, &id) {
                log::warn!("resume download {id} after data folder move: {e}");
            }
        }
        if let Some(id) = paused.job {
            wait_for(|| !state.job_workers.is_live(&id));
            // Not paused any more means it finished first; nothing to resume.
            if let Err(e) = super::jobs::resume_paused_job(&app, &state, id.clone()) {
                log::info!("resume job {id} after data folder move: {e}");
            }
        }
    });
}

/// Poll `done` until it holds or [`RESUME_WAIT`] passes.
fn wait_for(mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() && started.elapsed() < RESUME_WAIT {
        thread::sleep(Duration::from_millis(200));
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
        return app_paths::set_data_dir(&app, requested.as_deref());
    }

    if app_paths::is_move_in_progress() {
        return Err("A data folder move is already in progress".into());
    }
    // A finished move keeps the gate held until the restart; the library is closed.
    relocating::ensure_not_relocating()?;
    app_paths::set_move_in_progress(true);

    // Refuse a bad destination before pausing anything.
    emit_stage(&app, "checking", "Checking the new folder…");
    let check = tauri::async_runtime::spawn_blocking(move || {
        app_paths::check_move_destination(&current, &target)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|inner| inner);
    if let Err(e) = check {
        app_paths::set_move_in_progress(false);
        return Err(e);
    }

    let prep_result = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let state = app.state::<AppState>();
            prepare_for_relocate(&app, &state)
        }
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|inner| inner);
    let paused = match prep_result {
        Ok(paused) => paused,
        Err(e) => {
            // `prepare_for_relocate` already resumed what it paused.
            app_paths::set_move_in_progress(false);
            emit_stage(&app, "error", &e);
            return Err(e);
        }
    };

    // Every worker confirmed it stopped, so nothing writes to the library after this.
    let closed = state
        .db
        .lock()
        .map_err(|e| e.to_string())
        .and_then(|mut db| db.close_disk());
    if let Err(e) = closed {
        app_paths::set_move_in_progress(false);
        resume_paused_work(&app, paused);
        emit_stage(&app, "error", &e);
        return Err(e);
    }

    let move_app = app.clone();
    let requested_clone = requested.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        app_paths::set_data_dir(&move_app, requested_clone.as_deref())
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|inner| inner);

    // The move is over either way: the library is whole in exactly one place and the
    // pointer names it. Closing the window is safe again, so a relaunch that fails
    // can never leave a window that refuses to close.
    app_paths::set_move_in_progress(false);
    match result {
        Ok(r) if r.needs_restart => {
            // The gate stays held: this session still points at the old folder, so nothing
            // may start until the restart. What was paused comes back with it.
            emit_stage(&app, "done", "Move complete — restarting…");
            Ok(r)
        }
        Ok(r) => {
            reopen_live_db(&app, &state).map_err(|e| {
                format!("The data folder was set, but the library couldn't reopen: {e}")
            })?;
            resume_paused_work(&app, paused);
            Ok(r)
        }
        Err(err) => {
            // The move was undone, so the pointer still names the old library.
            let err = match reopen_live_db(&app, &state) {
                Ok(()) => {
                    resume_paused_work(&app, paused);
                    err
                }
                // Keep the gate held: with no library, nothing should start until a restart.
                Err(e) => format!(
                    "{err}\n\nThe library couldn't be reopened ({e}). \
                     Close Open Gen Studio and open it again."
                ),
            };
            emit_stage(&app, "error", &err);
            Err(err)
        }
    }
}

/// Progress for a stage with no amount to count (`total: 0`); `done` reports full.
fn emit_stage(app: &AppHandle, stage: &str, message: &str) {
    let full = u64::from(stage == "done");
    let _ = app.emit(
        "data-dir://progress",
        DataDirProgress {
            stage: stage.into(),
            message: message.into(),
            current: full,
            total: full,
        },
    );
}

/// Reopen the library the pointer names. Never creates a database: if the file is
/// missing, an empty one would look like the whole library was lost.
fn reopen_live_db(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let dir = app_paths::app_data_dir(app)?;
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.reopen(&dir).inspect_err(|e| {
        log::error!("reopen db after set_data_dir: {e}");
    })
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

/// Plain-text report for "Copy diagnostics": app build, OS, GPU, ComfyUI state, and the end
/// of the app and ComfyUI logs (where the full error text is kept).
#[tauri::command]
#[specta::specta]
pub async fn collect_diagnostics(app: AppHandle) -> Result<String, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        Ok(crate::diagnostics::report(
            &app,
            &state.db,
            &state.processes,
        ))
    })
    .await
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
