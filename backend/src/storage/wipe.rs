//! "Remove all app data": every place Open Gen Studio keeps files, not just the folders the
//! installer knows about (GAPCLASS-5).
//!
//! The data lives in:
//! - the library folder (default, or one the user picked, which may hold their own files
//!   too: only the library's own entries go, and the folder only if that empties it);
//! - the locator folder `{Roaming}/Open Gen Studio` (pointer, and old libraries);
//! - old copies a library move couldn't delete;
//! - ComfyUI trees under `%USERPROFILE%\.ogs` (installs too deep for pip);
//! - Tauri's own folders named after the bundle id (logs, WebView data, window state);
//! - the Hugging Face and CivitAI tokens in the OS credential store.
//!
//! The app can't delete most of it while it runs (the database, ComfyUI and the WebView hold
//! files open), so the work is done by a second copy of the executable started with
//! [`REMOVE_APP_DATA_ARG`] ([`run_from_command_line`]): from Settings it waits for the app to
//! quit first; the Windows uninstaller runs it once the app is closed.

use crate::app_paths::{self, APP_DATA_FOLDER, BUNDLE_ID, MIGRATE_NAMES};
use crate::providers::ProviderKind;
use crate::{comfy, secrets};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// Command-line switch that runs the removal instead of the app.
pub const REMOVE_APP_DATA_ARG: &str = "--remove-app-data";
/// Followed by a process id: wait for that process (the app) to exit first.
pub const WAIT_PID_ARG: &str = "--wait-pid";

/// Longest the removal waits for the app to quit before going ahead anyway.
const WAIT_FOR_APP: Duration = Duration::from_secs(60);
/// Longest it keeps retrying a path that is still locked (a process letting go of it).
const RETRY_FOR: Duration = Duration::from_secs(15);
const RETRY_EVERY: Duration = Duration::from_millis(500);

/// The OS folders the app's data hangs off.
#[derive(Debug, Clone)]
pub(crate) struct Bases {
    /// Roaming app data (`%APPDATA%`): the locator and Tauri's roaming folder.
    pub(crate) roaming: PathBuf,
    /// Local app data (`%LOCALAPPDATA%`): Tauri's local folder (logs, WebView data).
    pub(crate) local: PathBuf,
    /// `%USERPROFILE%\.ogs`, where short ComfyUI trees live (`None` off Windows).
    pub(crate) short_home: Option<PathBuf>,
}

/// Every place to delete, worked out before anything is deleted (the pointer and the
/// runtime's links are read from the very folders that go).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    /// The library's own entries in the library folder.
    pub(crate) library_entries: Vec<PathBuf>,
    /// The library folder, deleted only if it is empty afterwards.
    pub(crate) library: PathBuf,
    /// The pointer naming the library (`data-root.json` in the locator). Deleted on its own
    /// once the library entries are gone, so a locator that can't be deleted whole (a file
    /// in it still held open) never keeps pointing at a deleted library: the next launch
    /// would ask for that folder instead of starting fresh.
    pub(crate) pointer: PathBuf,
    /// Old copies a library move left behind (library entries elsewhere).
    pub(crate) leftovers: Vec<PathBuf>,
    /// Folders that belong to the app entirely.
    pub(crate) owned_dirs: Vec<PathBuf>,
    /// `%USERPROFILE%\.ogs`, deleted only if it is empty afterwards.
    pub(crate) short_home: Option<PathBuf>,
}

impl Plan {
    /// Every place the plan deletes from, for showing the user.
    pub(crate) fn locations(&self) -> Vec<PathBuf> {
        let mut out = vec![self.library.clone()];
        for path in self.leftovers.iter().chain(&self.owned_dirs) {
            if !out.contains(path) {
                out.push(path.clone());
            }
        }
        out
    }
}

/// True for a folder the app may delete whole: an absolute path that is not a drive root or
/// a top-level folder, named like one of the app's own folders, or a ComfyUI tree under the
/// short-tree home.
fn owned_dir_is_safe(dir: &Path, short_home: Option<&Path>) -> bool {
    let deep_enough = dir.parent().and_then(Path::parent).is_some();
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let own_name = name == APP_DATA_FOLDER || name == BUNDLE_ID;
    let short_tree = name.starts_with("cui")
        && short_home.is_some_and(|home| {
            dir.parent()
                .is_some_and(|p| app_paths::paths_equal(p, home))
        });
    dir.is_absolute() && deep_enough && (own_name || short_tree)
}

/// Work out what to delete for the locator under `bases.roaming`.
pub(crate) fn plan(bases: &Bases) -> Plan {
    let locator = bases.roaming.join(APP_DATA_FOLDER);
    let library = app_paths::resolve_data_dir(&locator);
    let library_entries = MIGRATE_NAMES
        .iter()
        // A library picked as the home folder must never lose the user's Downloads.
        .filter_map(|name| app_paths::library_entry(&library, name))
        .filter(|p| p.symlink_metadata().is_ok())
        .collect();
    let short_home = bases.short_home.clone();
    let short_trees = comfy::external_portable_trees(
        &library.join("runtimes").join(comfy::ENGINE),
        short_home.clone(),
    );
    let leftovers = app_paths::move_leftovers(&locator, &library);
    let pointer = app_paths::pointer_path(&locator);
    let mut owned_dirs: Vec<PathBuf> = Vec::new();
    for dir in short_trees
        .into_iter()
        .map(|p| PathBuf::from(app_paths::strip_verbatim_prefix(&p.to_string_lossy())))
        .chain([
            locator,
            bases.roaming.join(BUNDLE_ID),
            bases.local.join(BUNDLE_ID),
        ])
    {
        if owned_dir_is_safe(&dir, short_home.as_deref()) && !owned_dirs.contains(&dir) {
            owned_dirs.push(dir);
        }
    }
    Plan {
        library_entries,
        library,
        pointer,
        leftovers,
        owned_dirs,
        short_home,
    }
}

/// Delete `path` (a file, folder or link), retrying while something still holds it.
fn remove_with_retries(path: &Path) -> Result<(), String> {
    let started = Instant::now();
    loop {
        match app_paths::remove_path(path) {
            Ok(()) => return Ok(()),
            Err(e) if started.elapsed() >= RETRY_FOR => {
                return Err(format!("{}: {e}", path.display()))
            }
            Err(_) => thread::sleep(RETRY_EVERY),
        }
    }
}

/// Carry out `plan` with `remove`; returns the paths that couldn't be deleted.
pub(crate) fn execute(
    plan: &Plan,
    mut remove: impl FnMut(&Path) -> Result<(), String>,
) -> Vec<String> {
    let mut failed = Vec::new();
    let mut remove_present = |path: &Path, failed: &mut Vec<String>| {
        if path.symlink_metadata().is_err() {
            return;
        }
        if let Err(e) = remove(path) {
            failed.push(e);
        }
    };
    for path in &plan.library_entries {
        remove_present(path, &mut failed);
    }
    // The library is gone: its pointer goes too, even if the locator holding it can't.
    if failed.is_empty() {
        remove_present(&plan.pointer, &mut failed);
    }
    for path in plan.leftovers.iter().chain(&plan.owned_dirs) {
        remove_present(path, &mut failed);
    }
    // Only when empty: a folder the user picked may hold their own files too.
    let _ = std::fs::remove_dir(&plan.library);
    if let Some(home) = &plan.short_home {
        let _ = std::fs::remove_dir(home);
    }
    failed
}

/// Forget the saved provider tokens; returns what failed.
fn remove_tokens() -> Vec<String> {
    ProviderKind::ALL
        .into_iter()
        .filter_map(|p| {
            secrets::delete(p)
                .err()
                .map(|e| format!("saved {} token: {e}", p.token_setting()))
        })
        .collect()
}

/// The OS folders for this user, as Tauri resolves them (Tauri uses the same `dirs` calls).
fn os_bases() -> Option<Bases> {
    Some(Bases {
        roaming: dirs::data_dir()?,
        local: dirs::data_local_dir()?,
        short_home: comfy::short_tree_home(),
    })
}

/// Wait until process `pid` has exited (or [`WAIT_FOR_APP`] passed).
fn wait_for_exit(pid: u32) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };
        // SAFETY: plain Win32 calls on a handle this function opens and closes.
        unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let _ = WaitForSingleObject(handle, WAIT_FOR_APP.as_millis() as u32);
                let _ = CloseHandle(handle);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        thread::sleep(Duration::from_secs(3));
    }
}

/// Remove everything; returns the problems (empty when all of it went).
fn remove_everything() -> Vec<String> {
    let Some(bases) = os_bases() else {
        return vec!["couldn't find the app data folders".into()];
    };
    app_paths::init_local_data_dir(bases.local.clone());
    let plan = plan(&bases);
    let mut failed = execute(&plan, remove_with_retries);
    failed.extend(remove_tokens());
    failed
}

/// Run the removal when the command line asks for it ([`REMOVE_APP_DATA_ARG`]); returns
/// the exit code, or `None` to start the app normally.
pub fn run_from_command_line(args: &[String]) -> Option<i32> {
    if !args.iter().any(|a| a == REMOVE_APP_DATA_ARG) {
        return None;
    }
    let wait_pid = args
        .iter()
        .position(|a| a == WAIT_PID_ARG)
        .and_then(|i| args.get(i + 1))
        .and_then(|pid| pid.parse::<u32>().ok());
    if let Some(pid) = wait_pid {
        wait_for_exit(pid);
    }
    let failed = remove_everything();
    // Started from Settings: say how it went (the uninstaller shows its own progress).
    if wait_pid.is_some() {
        let text = if failed.is_empty() {
            "All Open Gen Studio data was removed from this PC.".to_string()
        } else {
            format!(
                "Open Gen Studio removed its data, but these couldn't be deleted. \
                 You can delete them yourself:\n\n{}",
                failed.join("\n")
            )
        };
        rfd::MessageDialog::new()
            .set_level(if failed.is_empty() {
                rfd::MessageLevel::Info
            } else {
                rfd::MessageLevel::Warning
            })
            .set_title("Open Gen Studio")
            .set_description(text)
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }
    Some(i32::from(!failed.is_empty()))
}

/// Start the removal in a second copy of this executable that waits for this process to
/// quit. The caller quits the app next.
///
/// # Errors
/// When the executable can't be found or started.
pub(crate) fn spawn_after_exit() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe)
        .arg(REMOVE_APP_DATA_ARG)
        .arg(WAIT_PID_ARG)
        .arg(std::process::id().to_string())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("couldn't start the clean-up: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "oga-wipe-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn put(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    #[test]
    fn bundle_id_matches_tauri_conf() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], app_paths::RELEASE_BUNDLE_ID);
        // Tests are debug builds, which run (and clean up) under their own identifier.
        assert_ne!(BUNDLE_ID, app_paths::RELEASE_BUNDLE_ID);
    }

    #[test]
    fn removes_a_picked_library_folder_but_not_the_users_own_files() {
        let base = tmp("custom");
        let bases = Bases {
            roaming: base.join("Roaming"),
            local: base.join("Local"),
            short_home: Some(base.join("home").join(".ogs")),
        };
        let locator = bases.roaming.join(APP_DATA_FOLDER);
        // The user keeps their library inside a folder of their own.
        let library = base.join("D").join("AI stuff");
        fs::create_dir_all(&locator).unwrap();
        fs::write(
            locator.join("data-root.json"),
            serde_json::json!({ "path": library }).to_string(),
        )
        .unwrap();
        put(&library.join("models").join("unet").join("a.safetensors"));
        put(&library.join("open-gen-studio.db"));
        put(&library.join("gallery").join("img.png"));
        put(&library.join("my-notes.txt"));
        put(&bases.local.join(BUNDLE_ID).join("logs").join("app.log"));
        put(&bases.roaming.join(BUNDLE_ID).join(".window-state.json"));
        // Another app's folder next door.
        put(&bases.local.join("Other App").join("keep.txt"));

        let plan = plan(&bases);
        assert_eq!(plan.library, library);
        assert_eq!(plan.library_entries.len(), 3);
        assert!(plan.locations().contains(&locator));
        let failed = execute(&plan, |p| {
            app_paths::remove_path(p).map_err(|e| e.to_string())
        });
        assert!(failed.is_empty(), "{failed:?}");

        assert!(library.join("my-notes.txt").is_file(), "user's file kept");
        assert!(!library.join("models").exists());
        assert!(!library.join("open-gen-studio.db").exists());
        assert!(!locator.exists());
        assert!(!bases.local.join(BUNDLE_ID).exists());
        assert!(!bases.roaming.join(BUNDLE_ID).exists());
        assert!(bases.local.join("Other App").join("keep.txt").is_file());
        let _ = fs::remove_dir_all(&base);
    }

    /// A library in its own folder on `D`, with the locator pointing at it.
    fn custom_library(name: &str) -> (PathBuf, Bases, PathBuf, PathBuf) {
        let base = tmp(name);
        let bases = Bases {
            roaming: base.join("Roaming"),
            local: base.join("Local"),
            short_home: None,
        };
        let locator = bases.roaming.join(APP_DATA_FOLDER);
        let library = base.join("D").join(APP_DATA_FOLDER);
        fs::create_dir_all(&locator).unwrap();
        fs::write(
            locator.join("data-root.json"),
            serde_json::json!({ "path": library }).to_string(),
        )
        .unwrap();
        put(&library.join("models").join("a.safetensors"));
        put(&library.join("open-gen-studio.db"));
        (base, bases, locator, library)
    }

    #[test]
    fn no_pointer_outlives_the_library_when_the_locator_stays() {
        let (base, bases, locator, library) = custom_library("pointer");
        let plan = plan(&bases);
        assert_eq!(plan.pointer, locator.join("data-root.json"));
        // Something still holds a file in the locator, so it can't go whole.
        let failed = execute(&plan, |p| {
            if p == locator {
                return Err("locator in use".into());
            }
            app_paths::remove_path(p).map_err(|e| e.to_string())
        });
        assert_eq!(failed, vec!["locator in use".to_string()]);
        assert!(!library.exists(), "the library went");
        assert!(locator.exists());
        assert!(
            !plan.pointer.exists(),
            "the next launch starts fresh instead of asking for the deleted library"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn the_pointer_stays_while_part_of_the_library_is_left() {
        let (base, bases, locator, library) = custom_library("pointer-kept");
        let plan = plan(&bases);
        let failed = execute(&plan, |p| {
            if p == library.join("models") || p == locator {
                return Err(format!("{} in use", p.display()));
            }
            app_paths::remove_path(p).map_err(|e| e.to_string())
        });
        assert_eq!(failed.len(), 2, "{failed:?}");
        assert!(library.join("models").exists());
        assert!(plan.pointer.is_file(), "still names what is left");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn removes_the_default_library_folder_when_it_empties() {
        let base = tmp("default");
        let bases = Bases {
            roaming: base.join("Roaming"),
            local: base.join("Local"),
            short_home: Some(base.join("home").join(".ogs")),
        };
        // An older install: the library lives under the locator.
        let locator = bases.roaming.join(APP_DATA_FOLDER);
        put(&locator.join("models").join("x.safetensors"));
        put(&locator.join("open-gen-studio.db"));
        let plan = plan(&bases);
        assert_eq!(plan.library, locator);
        assert!(execute(&plan, |p| app_paths::remove_path(p)
            .map_err(|e| e.to_string()))
        .is_empty());
        assert!(!locator.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn removes_the_comfyui_tree_kept_outside_the_library() {
        let base = tmp("short");
        let home = base.join("home").join(".ogs");
        let bases = Bases {
            roaming: base.join("Roaming"),
            local: base.join("Local"),
            short_home: Some(home.clone()),
        };
        let locator = bases.roaming.join(APP_DATA_FOLDER);
        put(&locator.join("open-gen-studio.db"));
        let tree = home.join("cui-test");
        put(&tree.join("python_embeded").join("python.exe"));
        put(&home.join("cui-other-build").join("keep.txt"));
        let runtimes = locator.join("runtimes").join(comfy::ENGINE);
        fs::create_dir_all(&runtimes).unwrap();
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(runtimes.join("portable"))
            .arg(&tree)
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "mklink /J failed");

        let plan = plan(&bases);
        assert!(
            plan.owned_dirs.iter().any(|d| d.ends_with("cui-test")),
            "{plan:?}"
        );
        assert!(execute(&plan, |p| app_paths::remove_path(p)
            .map_err(|e| e.to_string()))
        .is_empty());
        assert!(!tree.exists());
        // Another build's tree stays, and so does the folder holding it.
        assert!(home.join("cui-other-build").join("keep.txt").is_file());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn only_the_apps_own_folders_are_deleted_whole() {
        let home = PathBuf::from(if cfg!(windows) {
            r"C:\Users\me\.ogs"
        } else {
            "/home/me/.ogs"
        });
        let under = |p: &str| home.parent().unwrap().join(p);
        assert!(owned_dir_is_safe(
            &under("AppData").join(APP_DATA_FOLDER),
            Some(&home)
        ));
        assert!(owned_dir_is_safe(&under("AppData").join(BUNDLE_ID), None));
        assert!(owned_dir_is_safe(&home.join("cui-1a2b3c4d"), Some(&home)));
        // Not ours, too shallow, or relative.
        assert!(!owned_dir_is_safe(&under("Documents"), Some(&home)));
        assert!(!owned_dir_is_safe(&home.join("other"), Some(&home)));
        assert!(!owned_dir_is_safe(&under("cui-elsewhere"), Some(&home)));
        assert!(!owned_dir_is_safe(Path::new(APP_DATA_FOLDER), None));
        let root = std::env::temp_dir()
            .ancestors()
            .last()
            .unwrap()
            .join(APP_DATA_FOLDER);
        assert!(!owned_dir_is_safe(&root, None));
    }

    #[test]
    fn command_line_switch_is_required() {
        assert_eq!(run_from_command_line(&["app".into()]), None);
        assert_eq!(
            run_from_command_line(&["app".into(), "--other".into()]),
            None
        );
    }
}
