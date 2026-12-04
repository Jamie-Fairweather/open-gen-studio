//! Open Gen Studio Tauri backend: ComfyUI host, jobs, catalog, and IPC.

mod app_paths;
mod archive_zip;
#[cfg(windows)]
mod authenticode;
mod blueprints;
mod comfy;
mod commands;
mod db;
mod diagnostics;
mod download;
mod download_manager;
mod generate;
mod gpu;
mod gpu_jobs;
pub mod ipc;
mod json_any;
mod loras;
mod model_assets;
mod pins;
mod process_cmd;
mod prompt_tools;
mod providers;
mod recipe;
mod relocating;
mod safe_path;
mod secrets;
mod spellcheck;
mod startup;
mod thumbnails;
mod upscale;
mod user_packs;

pub use json_any::{JsonMap, JsonValue};

use comfy::ProcessState;
use commands::AppState;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

/// Log file name inside the OS log dir. Dev builds get their own file, the way
/// they get their own data folder.
pub(crate) const LOG_FILE_NAME: &str = if cfg!(debug_assertions) {
    "open-gen-studio-dev"
} else {
    "open-gen-studio"
};

/// Info-level log written to a rotating file in every build (plus stdout in dev),
/// so field failures can be diagnosed. Five 5 MB files at most.
fn log_plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    use tauri_plugin_log::{Builder, RotationStrategy, Target, TargetKind};
    let mut targets = vec![Target::new(TargetKind::LogDir {
        file_name: Some(LOG_FILE_NAME.into()),
    })];
    if cfg!(debug_assertions) {
        targets.push(Target::new(TargetKind::Stdout));
    }
    Builder::new()
        .targets(targets)
        .level(log::LevelFilter::Info)
        .max_file_size(5 * 1024 * 1024)
        .rotation_strategy(RotationStrategy::KeepSome(5))
        .build()
}

/// Send panics to the log file too; release builds have no console to print them to.
fn log_panics() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        default_hook(info);
    }));
}

fn shutdown_comfy(app: &tauri::AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    // Keep DB in sync so next launch doesn't think Comfy is still running. A crash skips this;
    // the Job Object ends ComfyUI then, and startup resets the row.
    let _ = comfy::supervisor::stop(app, &state.db, &state.processes);
}

/// End a ComfyUI an earlier session left running (one the Job Object couldn't cover), so it
/// stops holding VRAM before anything starts a new one.
fn kill_leftover_comfy(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let install = state.db.lock().ok().and_then(|db| {
        db.get_runtime_by_engine(comfy::ENGINE)
            .ok()
            .flatten()
            .map(|rt| rt.install_path)
            .filter(|p| !p.is_empty())
    });
    if let Some(install) = install {
        comfy::kill_orphan(&state.processes, std::path::Path::new(&install));
    }
}

/// Start the desktop app: window, DB, ComfyUI worker, and command handlers.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Avoid Windows "python313.dll was not found" message boxes hanging install.
    process_cmd::suppress_win32_error_dialogs();
    let builder = commands::specta_builder();

    #[cfg(debug_assertions)]
    {
        // Avoid exporting into a path that Next.js hot-reloads on every keystroke
        // during `tauri dev` - prefer `npm run ipc:types` / the unit test.
        // Uncomment to auto-export on each debug launch:
        // let _ = ipc::export_typescript_bindings();
    }

    #[allow(unused_mut)]
    let mut tauri_builder = tauri::Builder::default();

    // Must be the first plugin: a second launch has to exit before any other plugin
    // or `setup` touches the shared DB, downloads, previews or ComfyUI.
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    {
        tauri_builder =
            tauri_builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
                startup::focus_existing_window(app)
            }));
    }

    // Before `setup`, so startup failures are logged.
    log_panics();
    tauri_builder = tauri_builder.plugin(log_plugin());

    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    {
        // Don't persist visibility — `visible: false` in tauri.conf is for splash
        // handoff; restoring a hidden window makes fresh Store installs look dead.
        use tauri_plugin_window_state::{Builder as WindowStateBuilder, StateFlags};
        tauri_builder = tauri_builder.plugin(
            WindowStateBuilder::default()
                .with_state_flags(StateFlags::all() & !StateFlags::VISIBLE)
                .build(),
        );
    }

    tauri_builder
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);

            log::info!("Open Gen Studio {} starting", app.package_info().version);
            // Never `?` here: an error from `setup` is a crash with no window. Library
            // problems get a Retry / Use default folder / Choose folder dialog instead.
            let (data_dir, db) = startup::open_library_or_exit(app.handle());
            log::info!(
                "app data dir ({}): {}",
                app_paths::APP_DATA_FOLDER,
                data_dir.display()
            );
            // A crash skips `shutdown_comfy`; no ComfyUI process survives a restart anyway.
            if let Err(e) = db.reset_runtime_processes_on_startup() {
                log::warn!("runtime status reset: {e}");
            }
            download::migrate_and_load_provider_tokens(&db);
            app.manage(AppState {
                db: Mutex::new(db),
                processes: Mutex::new(ProcessState::default()),
            });

            // A job a quit or crash interrupted comes back paused, not running again by itself.
            if let Err(e) = gpu_jobs::restore_on_startup(app.handle()) {
                log::warn!("GPU job restore: {e}");
            }

            // Saved remote sizes, so the catalog shows download sizes without probing.
            blueprints::load_remote_size_cache(app.handle());
            // Once per library: record models installed before the install ledger existed.
            // Before anything lists the catalog or the download worker starts.
            model_assets::backfill_once(app.handle());

            download_manager::start_worker(app.handle().clone());

            // Gallery / previews / tmp / user blueprints live under the human-readable data dir.
            let canonical_data = data_dir.canonicalize().unwrap_or(data_dir);
            let _ = app
                .asset_protocol_scope()
                .allow_directory(&canonical_data, true);

            // Stale live-preview frames from crashed/interrupted jobs.
            generate::clear_preview_dir(app.handle());
            // After the stale previews are gone: a job it starts writes fresh ones.
            gpu_jobs::start_worker(app.handle().clone());

            // Blueprint thumbnails (Official + user app-data).
            if let Ok(dir) = blueprints::official_dir(app.handle()) {
                let canonical = dir.canonicalize().unwrap_or(dir);
                let _ = app.asset_protocol_scope().allow_directory(&canonical, true);
            }
            if let Ok(dir) = blueprints::user_dir(app.handle()) {
                let canonical = dir.canonicalize().unwrap_or(dir);
                let _ = app.asset_protocol_scope().allow_directory(&canonical, true);
            }
            if let Ok(dir) = loras::user_dir(app.handle()) {
                let canonical = dir.canonicalize().unwrap_or(dir);
                let _ = app.asset_protocol_scope().allow_directory(&canonical, true);
            }

            // Auto-install ComfyUI portable in the background - most Blueprints need it.
            // Skips when mixed GPU vendors and no gpu_vendor setting yet (user must pick).
            // Also waits until the user has confirmed a data folder (or legacy data exists).
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                kill_leftover_comfy(&handle);
                std::thread::sleep(Duration::from_millis(800));
                let locator = match app_paths::locator_dir(&handle) {
                    Ok(p) => p,
                    Err(_) => return,
                };
                if !app_paths::storage_chosen(&locator) {
                    return;
                }
                let state = handle.state::<AppState>();
                let needs = commands::comfy_needs_install(&handle, &state).unwrap_or(true);
                if needs {
                    let _ = commands::enqueue_comfy_install(&handle, &state, false);
                }
            });

            // Window starts `visible: false` (splash). Fresh installs (Store cert) have no
            // window-state file — without an explicit show the process looks crashed.
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if app_paths::is_move_in_progress() {
                    api.prevent_close();
                    let _ = window.app_handle().emit(
                        "data-dir://close-blocked",
                        "Wait for the data folder move to finish before closing.",
                    );
                }
            }
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| {
            startup::show_fatal(&format!("Open Gen Studio failed to start.\n\n{e}"));
            std::process::exit(1);
        })
        .run(|app, event| {
            if let RunEvent::Exit = event {
                shutdown_comfy(app);
            }
        });
}
