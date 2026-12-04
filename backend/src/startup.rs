//! Open the library at launch. When that fails (drive not attached, folder deleted,
//! interrupted upgrade, DB from a newer app) ask the user what to do in a native
//! dialog instead of crashing with no window and no message.

use crate::app_paths;
use crate::db::Db;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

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

/// Resolve the library folder and open (and upgrade) its database.
fn open_library(locator: &Path) -> Result<(PathBuf, Db), String> {
    let dir = app_paths::startup_data_dir(locator)?;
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
    mut ask: impl FnMut(&str) -> Recovery,
) -> Option<(PathBuf, Db)> {
    // An error from applying the last choice (e.g. can't create the default folder)
    // is shown next instead of retrying the open.
    let mut pending: Option<String> = None;
    loop {
        let error = match pending.take() {
            Some(e) => e,
            None => match open_library(locator) {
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
    log::logger().flush();
    app.cleanup_before_exit();
    std::process::exit(1);
}

/// Open the library for `setup`, showing the recovery dialog on failure.
/// Exits the process when the user quits; never returns an error that would
/// crash `setup` with no message.
pub(crate) fn open_library_or_exit(app: &AppHandle) -> (PathBuf, Db) {
    let opened = match app_paths::locator_dir(app) {
        Ok(locator) => open_library_with_recovery(&locator, |e| ask_native(&locator, e)),
        Err(e) => {
            show_fatal(&format!(
                "Open Gen Studio couldn't find your user data folder.\n\n{e}"
            ));
            None
        }
    };
    match opened {
        Some(opened) => opened,
        None => {
            log::logger().flush();
            app.cleanup_before_exit();
            std::process::exit(1);
        }
    }
}

/// Second launch: bring the running window forward. While startup is still
/// running (or its error dialog is up) the window stays hidden; that dialog is
/// what the user needs to see.
pub(crate) fn focus_existing_window(app: &AppHandle) {
    if app.try_state::<crate::commands::AppState>().is_none() {
        return;
    }
    if let Some(win) = app.get_webview_window("main") {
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
        let opened = open_library_with_recovery(&loc, |e| panic!("asked: {e}"));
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
        let opened = open_library_with_recovery(&loc, |e| {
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
        let opened = open_library_with_recovery(&loc, |_| {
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
        let opened = open_library_with_recovery(&loc, |_| Recovery::UseDefault);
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
        let opened = open_library_with_recovery(&loc, |e| {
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
        let opened = open_library_with_recovery(&loc, |e| {
            asked.push(e.to_string());
            Recovery::Quit
        });
        assert!(opened.is_none());
        assert!(asked[0].contains("newer version"), "{}", asked[0]);
        let _ = fs::remove_dir_all(&loc);
    }
}
