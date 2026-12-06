use super::state::AppState;
use super::util::run_blocking;
use crate::app_paths::{
    self, DataDirInfo, DataDirProgress, DataDirStage, DriveSpaceInfo, SetDataDirResult,
};
use crate::chat::turn::driver::{with_driver, AppDriverHost, Driver};
use crate::comfy;
use crate::db::DownloadStatus;
use crate::download;
use crate::download_manager;
use crate::gpu_jobs::{self, JobKind};
use crate::relocating::{self, WorkerProbe};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

/// Longest the move waits for jobs, downloads and a ComfyUI start-up to stop. After that it
/// gives up and resumes everything instead of moving files something still has open.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(60);
const DRAIN_POLL: Duration = Duration::from_millis(100);

/// Longest a failed move's resume waits for a worker that was still stopping.
const RESUME_WAIT: Duration = Duration::from_secs(30 * 60);
const RESUME_POLL: Duration = Duration::from_millis(200);

/// What the move paused, so a failed move resumes exactly that and nothing the user paused.
#[derive(Debug, Default, PartialEq, Eq)]
struct Paused {
    /// The studio job that held the GPU slot. Waiting jobs are never paused: the lane is
    /// held, so they stay queued and all come back after the move.
    job: Option<String>,
    /// Downloads that were running. Queued downloads stay queued behind the gate.
    downloads: Vec<String>,
}

/// What moving the library (or removing all app data) needs from the app: its workers, its
/// library and the Storage screen. The app passes [`AppMove`]; tests pass a fake, so the order
/// of pausing, moving and resuming is checked without a Tauri app.
trait MoveHost {
    /// Tell the Storage screen how the move is going.
    fn stage(&self, stage: DataDirStage, message: &str);

    // Stopping work.

    /// Shut the relocating gate ([`relocating::hold`]), pausing the running studio job and
    /// work outside the download manager before anything is refused. Returns the studio job
    /// it paused.
    fn shut_gate(&self) -> Option<String>;
    /// Downloads the worker is running now.
    fn running_downloads(&self) -> Result<Vec<String>, String>;
    /// Ask a running download to pause.
    fn pause_download(&self, id: &str) -> Result<(), String>;
    /// Stop ComfyUI.
    fn stop_runtime(&self) -> Result<(), String>;
    /// True while the download worker is inside a job (and may hold files open).
    fn download_worker_busy(&self) -> bool;
    /// The kind of studio job holding the GPU, if any.
    fn running_job_kind(&self) -> Option<JobKind>;
    /// True while a ComfyUI start runs (its preflight may install into the runtime folder).
    fn comfy_starting(&self) -> bool;
    /// Hold every running chat turn's next step for the move, once no turn is mid-step (a
    /// step may be copying a mask into the library). True once they are held.
    fn hold_chat_turns(&self) -> bool;

    // The library.

    /// Close the library so its files can move.
    fn close_library(&self) -> Result<(), String>;
    /// Move the library to `requested` (`None` is the default folder) and switch to it.
    fn move_library(&self, requested: Option<&Path>) -> Result<SetDataDirResult, String>;
    /// Reopen the library the pointer names.
    fn reopen_library(&self) -> Result<(), String>;
    /// The move is over either way: closing the window is safe again.
    fn move_over(&self);
    /// Start the clean-up that removes all app data once this process exits.
    fn start_wipe(&self) -> Result<(), String>;

    // Resuming work.

    /// Open the relocating gate again and let work outside the download manager run.
    fn open_gate(&self);
    /// Let the chat turns take the steps the move held back. The gate must be open.
    fn carry_on_chat_turns(&self);
    /// Run [`resume_each`] for `paused` in the background.
    fn resume_later(&self, paused: Paused);
    /// True while download `id` still reads running (its old run hasn't stopped yet).
    fn download_running(&self, id: &str) -> bool;
    /// Queue download `id` again.
    fn resume_download(&self, id: &str) -> Result<(), String>;
    /// True while studio job `id` still holds the GPU slot.
    fn job_running(&self, id: &str) -> bool;
    /// Queue studio job `id` again.
    fn resume_job(&self, id: &str) -> Result<(), String>;
}

/// The real [`MoveHost`]: the app's workers, library and events.
#[derive(Clone)]
struct AppMove {
    app: AppHandle,
}

impl AppMove {
    fn state(&self) -> State<'_, AppState> {
        self.app.state::<AppState>()
    }
}

impl MoveHost for AppMove {
    fn stage(&self, stage: DataDirStage, message: &str) {
        emit_stage(&self.app, stage, message);
    }

    fn shut_gate(&self) -> Option<String> {
        // The running studio job and work outside the download manager are paused before the
        // gate refuses anything: a job whose ComfyUI start then meets the refusal, or whose
        // pip / git run is killed, has already been asked to pause, so it ends paused, not
        // failed.
        relocating::hold(|| {
            // The lane is held by now, so no other job can start meanwhile.
            let job = gpu_jobs::pause_running(&self.app);
            // Transfers, pip and git outside the download manager (e.g. a Settings start
            // bootstrapping pip) stop too. A GPU job's own node installs stop on its token.
            download::pause_unmanaged();
            job
        })
    }

    fn running_downloads(&self) -> Result<Vec<String>, String> {
        let state = self.state();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let running = db.list_download_jobs_by_status(&[DownloadStatus::Running])?;
        Ok(running.into_iter().map(|job| job.id).collect())
    }

    fn pause_download(&self, id: &str) -> Result<(), String> {
        download_manager::pause_job(&self.app, id)
    }

    fn stop_runtime(&self) -> Result<(), String> {
        let state = self.state();
        comfy::supervisor::stop(&self.app, &state.db, &state.processes)?;
        Ok(())
    }

    fn download_worker_busy(&self) -> bool {
        download_manager::worker_busy()
    }

    fn running_job_kind(&self) -> Option<JobKind> {
        gpu_jobs::running_kind()
    }

    fn comfy_starting(&self) -> bool {
        comfy::start_in_progress()
    }

    fn hold_chat_turns(&self) -> bool {
        // Taking the driver's lock waits for a step in progress to finish.
        with_driver(Driver::hold_for_move);
        true
    }

    fn close_library(&self) -> Result<(), String> {
        self.state()
            .db
            .lock()
            .map_err(|e| e.to_string())
            .and_then(|mut db| db.close_disk())
    }

    fn move_library(&self, requested: Option<&Path>) -> Result<SetDataDirResult, String> {
        // A panic mid-move counts as a failed move, as it did when the move ran on a thread of
        // its own: the old library reopens and what was paused resumes.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            app_paths::set_data_dir(&self.app, requested)
        }))
        .unwrap_or_else(|_| Err("The data folder move stopped unexpectedly.".into()))
    }

    fn reopen_library(&self) -> Result<(), String> {
        reopen_live_db(&self.app, &self.state())
    }

    fn move_over(&self) {
        app_paths::set_move_in_progress(false);
    }

    fn start_wipe(&self) -> Result<(), String> {
        crate::storage::wipe::spawn_after_exit()
    }

    fn open_gate(&self) {
        relocating::release();
        download::resume_unmanaged();
    }

    fn carry_on_chat_turns(&self) {
        let host = AppDriverHost::new(&self.app);
        with_driver(|driver| driver.carry_on_after_move(&host));
    }

    fn resume_later(&self, paused: Paused) {
        let host = self.clone();
        thread::spawn(move || resume_each(&host, paused, RESUME_WAIT));
    }

    fn download_running(&self, id: &str) -> bool {
        let status = self
            .state()
            .db
            .lock()
            .ok()
            .and_then(|db| db.get_download_job(id).ok().flatten())
            .map(|job| job.status);
        status == Some(DownloadStatus::Running)
    }

    fn resume_download(&self, id: &str) -> Result<(), String> {
        download_manager::resume_job(&self.app, id)
    }

    fn job_running(&self, id: &str) -> bool {
        gpu_jobs::is_running(id)
    }

    fn resume_job(&self, id: &str) -> Result<(), String> {
        gpu_jobs::resume(&self.app, id).map(|_| ())
    }
}

/// Shut the relocating gate, pause what is running, stop ComfyUI, and wait up to
/// `drain_timeout` until every worker kind confirms it stopped. If anything fails, the move is
/// aborted: the gate reopens and what was paused resumes.
fn prepare_for_relocate(host: &dyn MoveHost, drain_timeout: Duration) -> Result<Paused, String> {
    host.stage(
        DataDirStage::Preparing,
        "Pausing queue and stopping ComfyUI…",
    );
    let mut paused = Paused {
        job: host.shut_gate(),
        ..Paused::default()
    };
    if let Err(e) = pause_and_drain(host, &mut paused, drain_timeout) {
        resume_paused_work(host, paused);
        return Err(e);
    }
    Ok(paused)
}

fn pause_and_drain(
    host: &dyn MoveHost,
    paused: &mut Paused,
    drain_timeout: Duration,
) -> Result<(), String> {
    // Download steps never meet the gate's refusal, so they are paused after it: once it is
    // shut the worker takes no new job.
    pause_running_downloads(host, &mut paused.downloads)?;
    host.stop_runtime()?;

    host.stage(
        DataDirStage::Preparing,
        "Waiting for jobs and downloads to stop…",
    );
    let downloads = RefCell::new(std::mem::take(&mut paused.downloads));
    let mut probes = [
        WorkerProbe::new("a download", || {
            if !host.download_worker_busy() {
                return true;
            }
            // A job the worker took after the first ask has its own control: ask until it stops.
            let _ = pause_running_downloads(host, &mut downloads.borrow_mut());
            false
        }),
        WorkerProbe::new("image generation", || {
            host.running_job_kind() != Some(JobKind::Generate)
        }),
        WorkerProbe::new("Prompt Tools", || {
            host.running_job_kind() != Some(JobKind::PromptTools)
        }),
        WorkerProbe::new("image upscaling", || {
            host.running_job_kind() != Some(JobKind::Upscale)
        }),
        WorkerProbe::new("Select by name", || {
            host.running_job_kind() != Some(JobKind::SelectMask)
        }),
        WorkerProbe::new("background removal", || {
            host.running_job_kind() != Some(JobKind::RemoveBackground)
        }),
        WorkerProbe::new("a chat reply", || {
            host.running_job_kind() != Some(JobKind::Chat)
        }),
        WorkerProbe::new("ComfyUI start-up", || !host.comfy_starting()),
        // A turn starts no new step while the gate is held; this waits for one mid-step.
        WorkerProbe::new("chat turns", || host.hold_chat_turns()),
    ];
    let drained = relocating::drain(&mut probes, drain_timeout, DRAIN_POLL);
    drop(probes);
    paused.downloads = downloads.into_inner();
    drained?;
    // A start that was mid-preflight when the gate shut never spawns, but make sure.
    host.stop_runtime()
}

/// Ask the running download to pause and remember it in `paused`.
fn pause_running_downloads(host: &dyn MoveHost, paused: &mut Vec<String>) -> Result<(), String> {
    for id in host.running_downloads()? {
        if !paused.contains(&id) {
            paused.push(id.clone());
        }
        host.pause_download(&id)?;
    }
    Ok(())
}

/// Reopen the gate and resume what the move paused (the move failed or needed no restart).
/// The library must be open again. Chat turns take their held steps; the paused job resumes
/// in the background ([`resume_each`]).
fn resume_paused_work(host: &dyn MoveHost, paused: Paused) {
    host.open_gate();
    host.carry_on_chat_turns();
    host.resume_later(paused);
}

/// Resume what the move paused. A worker that had not stopped yet is waited for first (up to
/// `wait`), so it never runs the resumed job's old run alongside the new one.
fn resume_each(host: &dyn MoveHost, paused: Paused, wait: Duration) {
    for id in paused.downloads {
        wait_for(|| !host.download_running(&id), wait);
        if let Err(e) = host.resume_download(&id) {
            log::warn!("resume download {id} after data folder move: {e}");
        }
    }
    if let Some(id) = paused.job {
        wait_for(|| !host.job_running(&id), wait);
        // Not paused any more means it finished first; nothing to resume.
        if let Err(e) = host.resume_job(&id) {
            log::info!("resume job {id} after data folder move: {e}");
        }
    }
}

/// Poll `done` until it holds or `wait` passes.
fn wait_for(mut done: impl FnMut() -> bool, wait: Duration) {
    let started = Instant::now();
    while !done() && started.elapsed() < wait {
        thread::sleep(RESUME_POLL);
    }
}

/// Pause everything, close the library, move it to `requested`, and leave the app as the
/// outcome needs: after a move that needs a restart the gate stays held (this session still
/// points at the old folder); otherwise the library reopens and what was paused resumes.
fn relocate(
    host: &dyn MoveHost,
    requested: Option<&Path>,
    drain_timeout: Duration,
) -> Result<SetDataDirResult, String> {
    let paused = match prepare_for_relocate(host, drain_timeout) {
        Ok(paused) => paused,
        Err(e) => {
            // `prepare_for_relocate` already resumed what it paused.
            host.move_over();
            host.stage(DataDirStage::Error, &e);
            return Err(e);
        }
    };

    // Every worker confirmed it stopped, so nothing writes to the library after this.
    if let Err(e) = host.close_library() {
        host.move_over();
        resume_paused_work(host, paused);
        host.stage(DataDirStage::Error, &e);
        return Err(e);
    }

    let result = host.move_library(requested);

    // The move is over either way: the library is whole in exactly one place and the
    // pointer names it. Closing the window is safe again, so a relaunch that fails
    // can never leave a window that refuses to close.
    host.move_over();
    match result {
        Ok(r) if r.needs_restart => {
            // The gate stays held: this session still points at the old folder, so nothing
            // may start until the restart. What was paused comes back with it.
            host.stage(DataDirStage::Done, "Move complete — restarting…");
            Ok(r)
        }
        Ok(r) => {
            host.reopen_library().map_err(|e| {
                format!("The data folder was set, but the library couldn't reopen: {e}")
            })?;
            resume_paused_work(host, paused);
            Ok(r)
        }
        Err(err) => {
            // The move was undone, so the pointer still names the old library.
            let err = match host.reopen_library() {
                Ok(()) => {
                    resume_paused_work(host, paused);
                    err
                }
                // Keep the gate held: with no library, nothing should start until a restart.
                Err(e) => format!(
                    "{err}\n\nThe library couldn't be reopened ({e}). \
                     Close Open Gen Studio and open it again."
                ),
            };
            host.stage(DataDirStage::Error, &err);
            Err(err)
        }
    }
}

/// Stop everything, close the library and start the clean-up that removes all app data once
/// the app quits. If the clean-up can't start, the library reopens and everything resumes.
fn prepare_removal(host: &dyn MoveHost, drain_timeout: Duration) -> Result<(), String> {
    let paused = prepare_for_relocate(host, drain_timeout)?;
    let started = host.close_library().and_then(|()| {
        host.start_wipe().inspect_err(|_| {
            if let Err(reopen) = host.reopen_library() {
                log::error!("reopen db after a failed clean-up start: {reopen}");
            }
        })
    });
    if let Err(e) = started {
        resume_paused_work(host, paused);
        return Err(e);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn get_data_dir_info(app: AppHandle) -> Result<DataDirInfo, String> {
    run_blocking(move || app_paths::data_dir_info(&app)).await
}

/// Free and total space on the drive holding `path`, for the Storage step.
#[tauri::command]
#[specta::specta]
pub async fn get_drive_space(path: String) -> Result<DriveSpaceInfo, String> {
    run_blocking(move || app_paths::drive_space_info(std::path::Path::new(&path))).await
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
    emit_stage(&app, DataDirStage::Checking, "Checking the new folder…");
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

    let host = AppMove { app: app.clone() };
    let moved = tauri::async_runtime::spawn_blocking(move || {
        relocate(&host, requested.as_deref(), DRAIN_TIMEOUT)
    })
    .await;
    moved.unwrap_or_else(|e| {
        // The move thread panicked: let the window close again and say so.
        app_paths::set_move_in_progress(false);
        let e = e.to_string();
        emit_stage(&app, DataDirStage::Error, &e);
        Err(e)
    })
}

/// "Remove all app data" (Settings > Storage): stop jobs, downloads and ComfyUI, close the
/// library, start the clean-up in a second copy of the app and quit. The clean-up waits for
/// this process to exit, since the database, ComfyUI and the WebView hold files open until
/// then (see `storage::wipe`). If it can't start, everything resumes.
#[tauri::command]
#[specta::specta]
pub async fn remove_all_app_data(app: AppHandle) -> Result<(), String> {
    if app_paths::is_move_in_progress() {
        return Err("Wait for the data folder move to finish first.".into());
    }
    relocating::ensure_not_relocating()?;
    let host = AppMove { app: app.clone() };
    tauri::async_runtime::spawn_blocking(move || prepare_removal(&host, DRAIN_TIMEOUT))
        .await
        .map_err(|e| e.to_string())
        .and_then(|inner| inner)?;
    log::info!("removing all app data: quitting so the clean-up can run");
    app.exit(0);
    Ok(())
}

/// Progress for a stage with no amount to count (`total: 0`); `done` reports full.
fn emit_stage(app: &AppHandle, stage: DataDirStage, message: &str) {
    let full = u64::from(stage == DataDirStage::Done);
    let _ = DataDirProgress {
        stage,
        message: message.into(),
        current: full,
        total: full,
    }
    .emit(app);
}

/// Reopen the library the pointer names. Never creates a database: if the file is
/// missing, an empty one would look like the whole library was lost.
fn reopen_live_db(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let dir = app_paths::app_data_dir(app)?;
    state
        .db
        .lock()
        .map_err(|e| e.to_string())?
        .reopen(&dir)
        .inspect_err(|e| {
            log::error!("reopen db after set_data_dir: {e}");
        })?;
    // A library last opened by an older version fills its install ledger here, as at launch.
    crate::model_assets::backfill_once(app);
    crate::upscale::move_old_supir_weights(app);
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// How long the tests let workers take to stop.
    const DRAIN: Duration = Duration::from_millis(300);

    /// A move host that records, in order, what the move asked of the app.
    #[derive(Default)]
    struct FakeMove {
        log: RefCell<Vec<String>>,
        /// The studio job shutting the gate pauses.
        job: Option<&'static str>,
        /// Downloads running when the move starts.
        running: Vec<&'static str>,
        /// The download worker never lets go of its files.
        stuck_download: bool,
        close_fails: bool,
        /// What moving the files returns (default: moved, needs a restart).
        move_result: Option<Result<SetDataDirResult, String>>,
        reopen_fails: bool,
        wipe_fails: bool,
        /// What the background resume was handed.
        resumed: RefCell<Option<Paused>>,
        /// `download_running` / `job_running` say "still running" this many more times.
        still_running: Cell<u32>,
    }

    impl FakeMove {
        fn note(&self, what: impl Into<String>) {
            self.log.borrow_mut().push(what.into());
        }

        fn log(&self) -> Vec<String> {
            self.log.borrow().clone()
        }

        fn did(&self, what: &str) -> bool {
            self.log.borrow().iter().any(|l| l == what)
        }

        fn resumed(&self) -> Option<Paused> {
            self.resumed.take()
        }

        fn still_running(&self) -> bool {
            let left = self.still_running.get();
            self.still_running.set(left.saturating_sub(1));
            left > 0
        }
    }

    impl MoveHost for FakeMove {
        fn stage(&self, stage: DataDirStage, _message: &str) {
            self.note(format!("stage {stage:?}"));
        }

        fn shut_gate(&self) -> Option<String> {
            self.note("shut gate");
            self.job.map(String::from)
        }

        fn running_downloads(&self) -> Result<Vec<String>, String> {
            Ok(self.running.iter().map(|id| id.to_string()).collect())
        }

        fn pause_download(&self, id: &str) -> Result<(), String> {
            self.note(format!("pause {id}"));
            Ok(())
        }

        fn stop_runtime(&self) -> Result<(), String> {
            self.note("stop comfyui");
            Ok(())
        }

        fn download_worker_busy(&self) -> bool {
            self.stuck_download
        }

        fn running_job_kind(&self) -> Option<JobKind> {
            None
        }

        fn comfy_starting(&self) -> bool {
            false
        }

        fn hold_chat_turns(&self) -> bool {
            self.note("hold chat turns");
            true
        }

        fn close_library(&self) -> Result<(), String> {
            self.note("close");
            if self.close_fails {
                return Err("database is locked".into());
            }
            Ok(())
        }

        fn move_library(&self, _requested: Option<&Path>) -> Result<SetDataDirResult, String> {
            self.note("move");
            self.move_result.clone().unwrap_or_else(|| Ok(moved(true)))
        }

        fn reopen_library(&self) -> Result<(), String> {
            self.note("reopen");
            if self.reopen_fails {
                return Err("file not found".into());
            }
            Ok(())
        }

        fn move_over(&self) {
            self.note("move over");
        }

        fn start_wipe(&self) -> Result<(), String> {
            self.note("wipe");
            if self.wipe_fails {
                return Err("couldn't start the clean-up".into());
            }
            Ok(())
        }

        fn open_gate(&self) {
            self.note("open gate");
        }

        fn carry_on_chat_turns(&self) {
            self.note("carry on chat turns");
        }

        fn resume_later(&self, paused: Paused) {
            self.note("resume later");
            *self.resumed.borrow_mut() = Some(paused);
        }

        fn download_running(&self, id: &str) -> bool {
            self.note(format!("running? {id}"));
            self.still_running()
        }

        fn resume_download(&self, id: &str) -> Result<(), String> {
            self.note(format!("resume {id}"));
            Ok(())
        }

        fn job_running(&self, id: &str) -> bool {
            self.note(format!("running? {id}"));
            self.still_running()
        }

        fn resume_job(&self, id: &str) -> Result<(), String> {
            self.note(format!("resume {id}"));
            Err("the job already finished".into())
        }
    }

    fn moved(needs_restart: bool) -> SetDataDirResult {
        SetDataDirResult {
            path: "D:\\Library".into(),
            needs_restart,
            migrated: true,
        }
    }

    /// A move with a studio job and a download running.
    fn busy() -> FakeMove {
        FakeMove {
            job: Some("job-1"),
            running: vec!["dl-1"],
            ..FakeMove::default()
        }
    }

    fn paused_work() -> Paused {
        Paused {
            job: Some("job-1".into()),
            downloads: vec!["dl-1".into()],
        }
    }

    const TARGET: Option<&Path> = None;

    #[test]
    fn a_move_stops_everything_first_and_keeps_the_gate_shut_for_the_restart() {
        let host = busy();
        let result = relocate(&host, TARGET, DRAIN).unwrap();
        assert!(result.needs_restart);
        assert_eq!(
            host.log(),
            [
                "stage Preparing",
                "shut gate",
                "pause dl-1",
                "stop comfyui",
                "stage Preparing",
                // No chat turn is mid-step, and none starts one until the move ends.
                "hold chat turns",
                // Again, in case a start was mid-preflight when the gate shut.
                "stop comfyui",
                "close",
                "move",
                "move over",
                "stage Done",
            ]
        );
        assert_eq!(
            host.resumed(),
            None,
            "what was paused comes back after the restart"
        );
        // Held chat turns are marked interrupted by startup recovery after the restart.
        assert!(!host.did("carry on chat turns"));
    }

    #[test]
    fn a_move_that_needs_no_restart_reopens_the_library_and_resumes() {
        let host = FakeMove {
            move_result: Some(Ok(moved(false))),
            ..busy()
        };
        relocate(&host, TARGET, DRAIN).unwrap();
        assert!(host.log().ends_with(&[
            "move".to_string(),
            "move over".into(),
            "reopen".into(),
            "open gate".into(),
            "carry on chat turns".into(),
            "resume later".into(),
        ]));
        assert_eq!(host.resumed(), Some(paused_work()));
    }

    #[test]
    fn a_failed_move_reopens_the_old_library_and_resumes() {
        let host = FakeMove {
            move_result: Some(Err("Couldn't copy models".into())),
            ..busy()
        };
        assert_eq!(
            relocate(&host, TARGET, DRAIN).unwrap_err(),
            "Couldn't copy models"
        );
        assert!(host.log().ends_with(&[
            "move".to_string(),
            "move over".into(),
            "reopen".into(),
            "open gate".into(),
            "carry on chat turns".into(),
            "resume later".into(),
            "stage Error".into(),
        ]));
        assert_eq!(host.resumed(), Some(paused_work()));
    }

    #[test]
    fn a_failed_move_whose_library_wont_reopen_keeps_everything_stopped() {
        let host = FakeMove {
            move_result: Some(Err("Couldn't copy models".into())),
            reopen_fails: true,
            ..busy()
        };
        let err = relocate(&host, TARGET, DRAIN).unwrap_err();
        assert!(err.starts_with("Couldn't copy models"), "{err}");
        assert!(
            err.contains("couldn't be reopened (file not found)"),
            "{err}"
        );
        assert!(
            !host.did("open gate"),
            "nothing may start without a library"
        );
        assert_eq!(host.resumed(), None);
    }

    #[test]
    fn a_download_that_wont_stop_aborts_the_move_before_any_file_moves() {
        let host = FakeMove {
            stuck_download: true,
            ..busy()
        };
        let err = relocate(&host, TARGET, DRAIN).unwrap_err();
        assert!(err.contains("a download didn't stop"), "{err}");
        assert!(!host.did("close") && !host.did("move"));
        let asks = host.log().iter().filter(|l| *l == "pause dl-1").count();
        assert!(asks > 1, "the download is asked again while it winds down");
        assert!(host.log().ends_with(&[
            "open gate".to_string(),
            "carry on chat turns".into(),
            "resume later".into(),
            "move over".into(),
            "stage Error".into(),
        ]));
        assert_eq!(host.resumed(), Some(paused_work()));
    }

    #[test]
    fn a_library_that_wont_close_resumes_everything() {
        let host = FakeMove {
            close_fails: true,
            ..busy()
        };
        assert_eq!(
            relocate(&host, TARGET, DRAIN).unwrap_err(),
            "database is locked"
        );
        assert!(!host.did("move"));
        assert!(host.log().ends_with(&[
            "close".to_string(),
            "move over".into(),
            "open gate".into(),
            "carry on chat turns".into(),
            "resume later".into(),
            "stage Error".into(),
        ]));
        assert_eq!(host.resumed(), Some(paused_work()));
    }

    #[test]
    fn resuming_waits_for_each_worker_to_stop_first() {
        let host = FakeMove {
            still_running: Cell::new(1),
            ..FakeMove::default()
        };
        let paused = Paused {
            job: Some("job-1".into()),
            downloads: vec!["dl-1".into(), "dl-2".into()],
        };
        resume_each(&host, paused, Duration::from_secs(5));
        assert_eq!(
            host.log(),
            [
                // dl-1's old run was still stopping: it is asked about again.
                "running? dl-1",
                "running? dl-1",
                "resume dl-1",
                "running? dl-2",
                "resume dl-2",
                "running? job-1",
                // The job finished first; refusing the resume is fine.
                "resume job-1",
            ]
        );
    }

    #[test]
    fn resuming_gives_up_waiting_but_still_resumes() {
        let host = FakeMove {
            still_running: Cell::new(u32::MAX),
            ..FakeMove::default()
        };
        let paused = Paused {
            job: None,
            downloads: vec!["dl-1".into()],
        };
        resume_each(&host, paused, Duration::ZERO);
        assert_eq!(host.log(), ["running? dl-1", "resume dl-1"]);
    }

    #[test]
    fn removing_all_data_closes_the_library_and_starts_the_clean_up() {
        let host = busy();
        prepare_removal(&host, DRAIN).unwrap();
        assert!(host.log().ends_with(&["close".to_string(), "wipe".into()]));
        assert!(
            !host.did("open gate"),
            "the app quits next; nothing resumes"
        );
        assert_eq!(host.resumed(), None);
    }

    #[test]
    fn a_clean_up_that_cant_start_reopens_the_library_and_resumes() {
        let host = FakeMove {
            wipe_fails: true,
            ..busy()
        };
        assert_eq!(
            prepare_removal(&host, DRAIN),
            Err("couldn't start the clean-up".into())
        );
        assert!(host.log().ends_with(&[
            "close".to_string(),
            "wipe".into(),
            "reopen".into(),
            "open gate".into(),
            "carry on chat turns".into(),
            "resume later".into(),
        ]));
        assert_eq!(host.resumed(), Some(paused_work()));

        // A library that wouldn't close is still open: no reopen, just resume.
        let host = FakeMove {
            close_fails: true,
            ..busy()
        };
        assert!(prepare_removal(&host, DRAIN).is_err());
        assert!(!host.did("wipe") && !host.did("reopen"));
        assert_eq!(host.resumed(), Some(paused_work()));
    }
}
