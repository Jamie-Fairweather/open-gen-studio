//! Open Gen Studio Tauri backend: ComfyUI host, jobs, catalog, and IPC.

mod app_paths;
mod archive_zip;
mod asset_scope;
#[cfg(windows)]
mod authenticode;
mod blueprints;
mod catalog_license;
mod chat;
mod comfy;
mod command_guard;
mod commands;
mod control_models;
mod db;
mod diagnostics;
mod download;
mod download_manager;
mod gallery_export;
mod gallery_record;
mod generate;
mod git;
mod gpu;
mod gpu_jobs;
mod http_client;
mod image_bytes;
pub mod ipc;
mod json_any;
mod loras;
mod media;
mod model_assets;
mod model_uninstall;
mod notify;
mod official_catalogs;
mod pins;
mod process_cmd;
mod prompt_tools;
mod providers;
mod recipe;
mod relocating;
mod safe_path;
mod safety;
mod secrets;
mod snap_layouts;
mod spellcheck;
mod startup;
mod storage;
mod thumbnails;
mod updater;
mod upscale;
mod user_packs;

pub use json_any::{JsonMap, JsonValue};

use comfy::ProcessState;
use commands::AppState;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{Manager, RunEvent, WindowEvent};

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
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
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

/// Run a task the command line asks for instead of the app (`--remove-app-data`, from
/// Settings > Storage and the Windows uninstaller). Returns the exit code, or `None` when
/// the app should start normally.
pub fn run_command_line_task() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    storage::run_from_command_line(&args)
}

/// Start the desktop app: window, DB, ComfyUI worker, and command handlers.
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

    let mut context = tauri::generate_context!();
    // Before any plugin reads it: debug builds run as their own app (`BUNDLE_ID`), with
    // their own one-copy lock, logs, WebView data and window state.
    context.config_mut().identifier = app_paths::BUNDLE_ID.into();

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
    // Posted from Rust only (`notify`), so no JS permission is granted for it.
    tauri_builder = tauri_builder.plugin(tauri_plugin_notification::init());
    // Driven from Rust only (`updater`, `commands/updater.rs`), so the MSIX and dev-build
    // rules can't be skipped from the webview: no JS permission is granted for it.
    tauri_builder = tauri_builder.plugin(tauri_plugin_updater::Builder::new().build());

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
        // A command that panics must not abort the app from inside a WebView2 callback.
        .invoke_handler(command_guard::catch_command_panics(
            builder.invoke_handler(),
        ))
        .setup(move |app| {
            builder.mount_events(app);

            log::info!("Open Gen Studio {} starting", app.package_info().version);
            // Before anything else: off Windows, say so plainly instead of failing later.
            startup::exit_if_unsupported_platform(app.handle());
            // Where a new install's library goes by default; before the library opens.
            if let Ok(local) = app.path().local_data_dir() {
                app_paths::init_local_data_dir(local);
            }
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
            // Chat turns the app closed during are marked interrupted and their leftover
            // jobs cancelled: after the restore, before the sweep frees what only they read.
            if let Err(e) = chat::turn::recover::recover_on_startup(app.handle()) {
                log::warn!("chat turn recovery: {e}");
            }
            // Image-to-Prompt copies from earlier sessions; uploads a restored job reads stay.
            prompt_tools::sweep_uploads(app.handle());

            // Saved remote sizes and gated answers, so the catalog lists without probing.
            blueprints::load_probe_caches(app.handle());
            // Once per library: record models installed before the install ledger existed.
            // Before anything lists the catalog or the download worker starts.
            model_assets::backfill_once(app.handle());
            // SUPIR weights an older version put in `checkpoints/` move to `model_patches/`,
            // where ComfyUI's own SUPIR reads them, with their ledger rows.
            upscale::move_old_supir_weights(app.handle());

            download_manager::start_worker(app.handle().clone());

            // Only the image folders (and Official pack thumbnails), never the DB.
            asset_scope::allow_app_assets(app.handle(), &data_dir);
            // Catalog copies an older version installed where the library keeps its own
            // `blueprints` and `loras`; a few small files, off the startup path.
            let handle = app.handle().clone();
            std::thread::spawn(move || official_catalogs::remove_old_install_copies(&handle));

            // Stale live-preview frames from crashed/interrupted jobs.
            generate::clear_live_previews(app.handle());
            // Chat turns run in the background, driven by job endings: listen before the
            // worker starts any job, so no ending is missed.
            chat::turn::driver::listen(app.handle().clone());
            // After the stale previews are gone: a job it starts writes fresh ones.
            gpu_jobs::start_worker(app.handle().clone());

            // Auto-install ComfyUI portable in the background - most Blueprints need it.
            // Skips when mixed GPU vendors and no gpu_vendor setting yet (user must pick).
            // Also waits until the user has confirmed a data folder (or legacy data exists).
            // A working ComfyUI that this release wants replaced is never swapped here: the
            // screens ask first (`comfyui_update_check`), so jobs restored above keep running
            // on it instead of waiting behind a 2 GB download nobody asked for.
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
                let Some(state) = handle.try_state::<AppState>() else {
                    return;
                };
                match commands::launch_install_action(&handle, &state) {
                    Ok(commands::LaunchInstall::Nothing) => {}
                    Ok(commands::LaunchInstall::Update) => {
                        log::info!("ComfyUI update ready; waiting for the user to start it");
                    }
                    Ok(commands::LaunchInstall::Install) | Err(_) => {
                        if let Err(e) = commands::enqueue_comfy_install(&handle, &state, false) {
                            // E.g. not enough free space: say so instead of failing silently.
                            log::warn!("ComfyUI install not queued: {e}");
                            comfy::emit_runtime_progress(&handle, comfy::RuntimeStage::Error, &e);
                        }
                    }
                }
            });

            // Last: the window (`create: false` in tauri.conf) only exists once the library is
            // open and `AppState` is managed, so no command can run before either.
            startup::open_main_window(app.handle());

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if app_paths::is_move_in_progress() {
                    api.prevent_close();
                    let _ = tauri_specta::Event::emit(
                        &ipc::DataDirCloseBlocked(
                            "Wait for the data folder move to finish before closing.".into(),
                        ),
                        window.app_handle(),
                    );
                }
            }
        })
        .build(context)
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
