//! Open the library at launch. When that fails (drive not attached, folder deleted,
//! interrupted upgrade, DB from a newer app) ask the user what to do in a native
//! dialog instead of crashing with no window and no message.

use crate::app_paths;
use crate::commands::AppState;
use crate::db::Db;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, WebviewWindowBuilder};

const RETRY: &str = "Retry";
const USE_DEFAULT: &str = "Use default folder";
const CHOOSE_FOLDER: &str = "Choose folder…";

/// What the user picked after a startup failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Recovery {
    /// Try the same folder again (e.g. after plugging the drive back in).
    Retry,
    /// Switch to the default library folder.
    UseDefault,
    /// Switch to a folder the user picked.
    UseFolder(PathBuf),
    /// Give up and close the app.
    Quit,
}

/// Resolve the library folder and open (and upgrade) its database. `default_root` is the
/// default library folder ([`app_paths::preferred_default_root`]).
fn open_library(locator: &Path, default_root: &Path) -> Result<(PathBuf, Db), String> {
    let dir = app_paths::startup_data_dir(locator, default_root)?;
    let db = Db::open(&dir).map_err(|e| {
        format!(
            "Open Gen Studio couldn't open the library database in\n{}\n\n{e}",
            dir.display()
        )
    })?;
    Ok((dir, db))
}

/// Open the library, asking `ask` how to recover after each failure until it opens.
/// Returns `None` when the user chooses to quit.
fn open_library_with_recovery(
    locator: &Path,
    default_root: &Path,
    mut ask: impl FnMut(&str) -> Recovery,
) -> Option<(PathBuf, Db)> {
    // An error from applying the last choice (e.g. can't create the default folder)
    // is shown next instead of retrying the open.
    let mut pending: Option<String> = None;
    loop {
        let error = match pending.take() {
            Some(e) => e,
            None => match open_library(locator, default_root) {
                Ok(opened) => return Some(opened),
                Err(e) => e,
            },
        };
        log::error!("startup: {error}");
        let applied = match ask(&error) {
            Recovery::Retry => Ok(()),
            Recovery::UseDefault => app_paths::use_default_data_dir(locator).map(|_| ()),
            Recovery::UseFolder(folder) => {
                app_paths::use_existing_data_dir(locator, &folder).map(|_| ())
            }
            Recovery::Quit => return None,
        };
        if let Err(e) = applied {
            pending = Some(e);
        }
    }
}

/// Native Retry / Use default folder / Choose folder dialog. Closing it quits. Only shown on
/// Windows (other systems stop at [`exit_if_unsupported_platform`] first), where the dialog
/// has a close button; macOS and Linux show three buttons and no way to quit.
fn ask_native(locator: &Path, error: &str) -> Recovery {
    let default = app_paths::preferred_default_root(locator);
    let text = format!(
        "{error}\n\n\
         {RETRY}: try again, for example after reconnecting the drive.\n\
         {USE_DEFAULT}: open or start a library in {}.\n\
         {CHOOSE_FOLDER} pick where your library is now.\n\n\
         Close this window to quit.",
        default.display()
    );
    let choice = MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title("Open Gen Studio can't start")
        .set_description(text)
        .set_buttons(MessageButtons::YesNoCancelCustom(
            RETRY.into(),
            USE_DEFAULT.into(),
            CHOOSE_FOLDER.into(),
        ))
        .show();
    match choice {
        MessageDialogResult::Custom(label) if label == RETRY => Recovery::Retry,
        MessageDialogResult::Custom(label) if label == USE_DEFAULT => Recovery::UseDefault,
        MessageDialogResult::Custom(label) if label == CHOOSE_FOLDER => {
            match rfd::FileDialog::new()
                .set_title("Where is your Open Gen Studio library?")
                .pick_folder()
            {
                Some(folder) => Recovery::UseFolder(folder),
                // Cancelled the picker: show the problem again.
                None => Recovery::Retry,
            }
        }
        _ => Recovery::Quit,
    }
}

/// Show a native error with only an OK button (for failures there is no recovery for).
pub(crate) fn show_fatal(message: &str) {
    log::error!("fatal: {message}");
    MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title("Open Gen Studio can't start")
        .set_description(message)
        .set_buttons(MessageButtons::Ok)
        .show();
}

/// What to tell someone who starts the app on `os` (a [`std::env::consts::OS`] name), or
/// `None` on Windows, the only system it runs on so far.
fn unsupported_platform_message(os: &str) -> Option<String> {
    if os == "windows" {
        return None;
    }
    Some(
        "Open Gen Studio only runs on Windows for now.\n\n\
         It sets up and runs ComfyUI from the official Windows portable build, which has no \
         version for this system yet, so it can't make images here."
            .into(),
    )
}

/// Stop at launch with a plain "Windows only" message on any other system (UX-36), before
/// the library opens or ComfyUI is queued. Without it the app opens and then fails deep in
/// the ComfyUI install with a raw error.
pub(crate) fn exit_if_unsupported_platform(app: &AppHandle) {
    let Some(message) = unsupported_platform_message(std::env::consts::OS) else {
        return;
    };
    show_fatal(&message);
    quit(app);
}

/// Open the library for `setup`, showing the recovery dialog on failure.
/// Exits the process when the user quits; never returns an error that would
/// crash `setup` with no message.
pub(crate) fn open_library_or_exit(app: &AppHandle) -> (PathBuf, Db) {
    let opened = match app_paths::locator_dir(app) {
        Ok(locator) => {
            // The recovery choices only rewrite the pointer, so the default stays put.
            let default_root = app_paths::preferred_default_root(&locator);
            open_library_with_recovery(&locator, &default_root, |e| ask_native(&locator, e))
        }
        Err(e) => {
            show_fatal(&format!(
                "Open Gen Studio couldn't find your user data folder.\n\n{e}"
            ));
            None
        }
    };
    match opened {
        Some(opened) => opened,
        None => quit(app),
    }
}

/// Close the app now, with the log written out.
fn quit(app: &AppHandle) -> ! {
    log::logger().flush();
    app.cleanup_before_exit();
    std::process::exit(1);
}

/// Label of the app's one window (`tauri.conf.json`).
pub(crate) const MAIN_WINDOW: &str = "main";

/// Create the main window and show it. `setup` calls this last, once the library is open
/// and [`AppState`] is managed.
///
/// The window is `"create": false` in `tauri.conf.json`, so Tauri doesn't make it before
/// `setup` runs, and until this runs there is no webview: nothing can call a command, so no
/// command can reach for `AppState` before it exists. Before, the webview loaded while the
/// library recovery dialog was up; the dialog let the webview's calls through, and commands
/// asking for the missing state panicked inside a WebView2 callback, which aborted the app.
pub(crate) fn open_main_window(app: &AppHandle) {
    if let Err(e) = build_main_window(app) {
        show_fatal(&format!("Open Gen Studio couldn't open its window.\n\n{e}"));
        quit(app);
    }
}

/// [`open_main_window`] without the error dialog.
fn build_main_window(app: &AppHandle) -> Result<(), String> {
    if app.try_state::<AppState>().is_none() {
        return Err("The window was opened before the library.".into());
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_WINDOW)
        .ok_or("The app's settings have no main window.")?;
    let window = WebviewWindowBuilder::from_config(app, config)
        .and_then(|builder| builder.build())
        .map_err(|e| e.to_string())?;
    // The window starts `visible: false` (splash). Fresh installs (Store cert) have no
    // window-state file: without an explicit show the process looks crashed.
    let _ = window.show();
    Ok(())
}

/// Second launch: bring the running window forward. While startup is still
/// running (or its error dialog is up) there is no window yet; that dialog is
/// what the user needs to see.
pub(crate) fn focus_existing_window(app: &AppHandle) {
    if app.try_state::<AppState>().is_none() {
        return;
    }
    if let Some(win) = app.get_webview_window(MAIN_WINDOW) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "ogs-startup-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    /// Point the locator at `folder` the way a confirmed custom location does.
    fn choose(loc: &Path, folder: &Path) {
        app_paths::use_existing_data_dir(loc, folder).unwrap();
    }

    #[test]
    fn tauri_creates_no_window_before_setup() {
        // Tauri builds every window with `create: true` (the default) before `setup` runs,
        // so its webview could call commands while the library recovery dialog is up, before
        // `AppState` exists. `open_main_window` builds the window once the library is open.
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let windows = conf["app"]["windows"].as_array().expect("windows");
        for window in windows {
            assert_eq!(window["create"], false, "{window}");
        }
        assert!(
            windows.iter().any(|w| w["label"] == MAIN_WINDOW),
            "open_main_window looks the window up by its label"
        );
    }

    #[test]
    fn missing_default_library_starts_fresh_without_asking() {
        // The library was the default (`%LOCALAPPDATA%\Open Gen Studio`) and was deleted
        // to start over, while `data-root.json` still names it.
        let base = tmp("fresh");
        let loc = base.join("Roaming").join(app_paths::APP_DATA_FOLDER);
        let default_root = base.join("Local").join(app_paths::APP_DATA_FOLDER);
        fs::create_dir_all(&loc).unwrap();
        fs::create_dir_all(&default_root).unwrap();
        choose(&loc, &default_root);
        fs::remove_dir_all(&default_root).unwrap();

        let opened = open_library_with_recovery(&loc, &default_root, |e| panic!("asked: {e}"));
        let (dir, db) = opened.expect("opens a new library");
        drop(db);
        assert_eq!(dir, default_root);
        assert!(default_root.join("open-gen-studio.db").is_file());
        assert!(
            !app_paths::storage_chosen(&loc),
            "first run asks where to keep the library again"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn only_windows_runs_and_others_get_a_plain_message() {
        assert_eq!(unsupported_platform_message("windows"), None);
        for os in ["macos", "linux"] {
            let message = unsupported_platform_message(os).expect("stops");
            assert!(message.contains("only runs on Windows"), "{message}");
        }
    }

    #[test]
    fn opens_without_asking_when_healthy() {
        let loc = tmp("healthy");
        let opened = open_library_with_recovery(&loc, &loc, |e| panic!("asked: {e}"));
        let (dir, db) = opened.expect("opens");
        drop(db);
        assert_eq!(dir, loc);
        let _ = fs::remove_dir_all(&loc);
    }

    #[test]
    fn missing_folder_asks_and_quit_creates_nothing() {
        let loc = tmp("quit");
        let gone = tmp("quit-gone");
        choose(&loc, &gone);
        fs::remove_dir_all(&gone).unwrap();
        let mut asked = Vec::new();
        let opened = open_library_with_recovery(&loc, &loc, |e| {
            asked.push(e.to_string());
            Recovery::Quit
        });
        assert!(opened.is_none());
        assert_eq!(asked.len(), 1);
        assert!(
            asked[0].contains("can't find your library folder"),
            "{}",
            asked[0]
        );
        assert!(!gone.exists(), "no empty library behind the user's back");
        let _ = fs::remove_dir_all(&loc);
    }

    #[test]
    fn retry_succeeds_once_the_folder_is_back() {
        let loc = tmp("retry");
        let drive = tmp("retry-drive");
        choose(&loc, &drive);
        fs::remove_dir_all(&drive).unwrap();
        let opened = open_library_with_recovery(&loc, &loc, |_| {
            // "Plug the drive back in", then Retry.
            fs::create_dir_all(&drive).unwrap();
            Recovery::Retry
        });
        let (dir, db) = opened.expect("opens after retry");
        drop(db);
        assert_eq!(dir, drive);
        let _ = fs::remove_dir_all(&loc);
        let _ = fs::remove_dir_all(&drive);
    }

    #[test]
    fn use_default_opens_default_folder() {
        let loc = tmp("default");
        let gone = tmp("default-gone");
        choose(&loc, &gone);
        fs::remove_dir_all(&gone).unwrap();
        let opened = open_library_with_recovery(&loc, &loc, |_| Recovery::UseDefault);
        let (dir, db) = opened.expect("opens default");
        drop(db);
        assert_eq!(dir, app_paths::preferred_default_root(&loc));
        let _ = fs::remove_dir_all(&loc);
    }

    #[test]
    fn bad_pick_is_shown_then_choose_folder_opens_it() {
        let loc = tmp("pick");
        let gone = tmp("pick-gone");
        let moved = tmp("pick-moved");
        choose(&loc, &gone);
        fs::remove_dir_all(&gone).unwrap();
        let mut answers = vec![
            Recovery::UseFolder(moved.clone()),
            Recovery::UseFolder(gone.clone()),
        ];
        let mut asked = Vec::new();
        let opened = open_library_with_recovery(&loc, &loc, |e| {
            asked.push(e.to_string());
            answers.pop().unwrap()
        });
        let (dir, db) = opened.expect("opens picked folder");
        drop(db);
        assert_eq!(dir, moved);
        assert!(asked[1].contains("Folder not found"), "{}", asked[1]);
        let _ = fs::remove_dir_all(&loc);
        let _ = fs::remove_dir_all(&moved);
    }

    #[test]
    fn newer_db_asks_instead_of_crashing() {
        let loc = tmp("newer");
        {
            let conn = rusqlite::Connection::open(loc.join("open-gen-studio.db")).unwrap();
            conn.pragma_update(None, "user_version", 999).unwrap();
        }
        let mut asked = Vec::new();
        let opened = open_library_with_recovery(&loc, &loc, |e| {
            asked.push(e.to_string());
            Recovery::Quit
        });
        assert!(opened.is_none());
        assert!(asked[0].contains("newer version"), "{}", asked[0]);
        let _ = fs::remove_dir_all(&loc);
    }
}
