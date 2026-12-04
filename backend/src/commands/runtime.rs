use super::state::AppState;
use super::util::{now_secs, run_blocking};
use crate::blueprints::open_path_in_os;
use crate::comfy;
use crate::db::{RuntimeInstall, RuntimeInstallState, RuntimeStatus};
use crate::download_manager::{self, DownloadSpec, EnsureOpts};
use crate::gpu_jobs;
use crate::ipc::ComfyUpdateCheck;
use crate::upscale;
use std::path::Path;
use tauri::{AppHandle, Manager, State};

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

/// What launch should do about the ComfyUI install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchInstall {
    /// Installed and current, or the GPU isn't chosen yet: nothing to do.
    Nothing,
    /// Nothing that runs to protect (first install, a failed or interrupted one, files gone):
    /// install now, in the background.
    Install,
    /// A working ComfyUI this release wants replaced (a new pin, another GPU build, CPU-only
    /// torch). That is a 2 GB download and a swap, so the user is asked first; the old one
    /// keeps working, and jobs restored at startup run on it, until they say yes.
    Update,
}

/// What launch should do about the ComfyUI install. Only the install state and the files on
/// disk count: a failed *start* never queues a reinstall.
pub fn launch_install_action(app: &AppHandle, state: &AppState) -> Result<LaunchInstall, String> {
    let kind = match comfy::portable_kind_for_app(app) {
        Ok(k) => k,
        // Mixed vendors unset — wait for first-run picker; do not auto-install.
        Err(_) => return Ok(LaunchInstall::Nothing),
    };
    let row = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(comfy::ENGINE)?
    };
    Ok(launch_install_for(
        row.as_ref(),
        comfy::portable_runs,
        |path| comfy::portable_install_usable(path, kind),
    ))
}

/// [`launch_install_action`] for a runtime `row`, given whether its files start at all
/// (`runs`) and whether they are the build this release pins (`usable`).
fn launch_install_for(
    row: Option<&RuntimeInstall>,
    runs: impl Fn(&str) -> bool,
    usable: impl Fn(&str) -> bool,
) -> LaunchInstall {
    match row {
        None => LaunchInstall::Install,
        // "installing" after a crash means a stalled job - retry.
        Some(r) if r.install_state != RuntimeInstallState::Installed => LaunchInstall::Install,
        Some(r) if usable(&r.install_path) => LaunchInstall::Nothing,
        Some(r) if runs(&r.install_path) => LaunchInstall::Update,
        Some(_) => LaunchInstall::Install,
    }
}

/// Whether a ComfyUI update is waiting for the user, and whether the drives can take it.
/// The screens ask with this at launch instead of the app downloading 2 GB by itself.
#[tauri::command]
#[specta::specta]
pub async fn comfyui_update_check(app: AppHandle) -> Result<ComfyUpdateCheck, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let update_ready = launch_install_action(&app, &state)? == LaunchInstall::Update;
        let runtime = {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            db.get_runtime_by_engine(comfy::ENGINE)?
        };
        let pins = comfy::comfy_pin_status(&app, runtime.as_ref());
        Ok(ComfyUpdateCheck {
            update_ready,
            installed: pins.installed,
            expected: pins.expected,
            space_problem: update_ready
                .then(|| comfy::install_space_problem(&app))
                .flatten(),
        })
    })
    .await
}

/// `force` = re-run Download Manager steps even when pin already matches (user Reinstall).
/// Jobs always appear in Downloads; HTTP steps mark complete when the archive is cached.
///
/// Refuses up front when the drives can't hold the download and the fresh tree, unless a
/// runtime job is already under way (this call then only joins it).
pub fn enqueue_comfy_install(
    app: &AppHandle,
    state: &AppState,
    force: bool,
) -> Result<RuntimeInstall, String> {
    let spec = DownloadSpec::Runtime {
        engine: comfy::ENGINE.into(),
    };
    if !download_manager::job_unfinished(app, &spec)? {
        if let Some(problem) = comfy::install_space_problem(app) {
            return Err(problem);
        }
    }
    let _ = download_manager::ensure(app, spec, EnsureOpts { force })?;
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
    run_blocking(move || comfy::supervisor::start_in_background(&app)).await
}

/// Kill ComfyUI (the whole process tree) and record "stopped". Also cancels a start still in
/// its preflight, and pauses the running GPU job so the jobs waiting behind it don't start
/// ComfyUI again; resuming or cancelling that job lets the queue go on.
#[tauri::command]
#[specta::specta]
pub async fn stop_comfyui(app: AppHandle) -> Result<RuntimeInstall, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        // Ask first, so the job sees the kill as its pause rather than a failure.
        gpu_jobs::pause_running(&app);
        comfy::supervisor::stop(&app, &state.db, &state.processes)?
            .ok_or_else(|| "ComfyUI is not installed".to_string())
    })
    .await
}

/// The ComfyUI launch options saved in Settings, and the ones the running ComfyUI started
/// with.
#[tauri::command]
#[specta::specta]
pub async fn comfy_launch_options(app: AppHandle) -> Result<comfy::ComfyLaunchState, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        comfy::supervisor::launch_state(&state.db, &state.processes)
    })
    .await
}

/// Save the ComfyUI launch options. They apply on the next start: a running ComfyUI restarts
/// with them before the next GPU job (the returned state says whether it still has to).
#[tauri::command]
#[specta::specta]
pub async fn set_comfy_launch_options(
    app: AppHandle,
    options: comfy::LaunchOptions,
) -> Result<comfy::ComfyLaunchState, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        options.save(&*state.db.lock().map_err(|e| e.to_string())?)?;
        comfy::supervisor::launch_state(&state.db, &state.processes)
    })
    .await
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

#[cfg(test)]
mod tests {
    use super::*;

    fn row(state: RuntimeInstallState) -> RuntimeInstall {
        RuntimeInstall {
            id: comfy::ENGINE.into(),
            engine: comfy::ENGINE.into(),
            version: "v0.27.0".into(),
            install_path: "C:/ogs/portable/ComfyUI_windows_portable".into(),
            port: None,
            install_state: state,
            status: RuntimeStatus::Stopped,
            error: None,
            last_start_error: None,
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn launch_asks_before_replacing_a_working_comfyui() {
        let installed = row(RuntimeInstallState::Installed);
        let yes = |_: &str| true;
        let no = |_: &str| false;

        // Runs, but this release pins another build: ask, don't download by itself.
        assert_eq!(
            launch_install_for(Some(&installed), yes, no),
            LaunchInstall::Update
        );
        assert_eq!(
            launch_install_for(Some(&installed), yes, yes),
            LaunchInstall::Nothing
        );
        // Nothing that runs to protect: install in the background as before.
        assert_eq!(
            launch_install_for(Some(&installed), no, no),
            LaunchInstall::Install
        );
        assert_eq!(launch_install_for(None, no, no), LaunchInstall::Install);
        for state in [RuntimeInstallState::Installing, RuntimeInstallState::Failed] {
            assert_eq!(
                launch_install_for(Some(&row(state)), yes, no),
                LaunchInstall::Install
            );
        }
    }
}
