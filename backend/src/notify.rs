//! OS notifications when long work ends while the app is in the background: a run of
//! generations, or a run of installs. One notification per run (when its queue empties), so a
//! batch of eight images or "Install all" doesn't post one each. Nothing is shown while an app
//! window has focus (the screens already say it), or when Settings turned it off
//! (`SettingKey::NotifyWhenDone`). Clicking one brings the app window to the front.

use crate::commands::AppState;
use crate::db::{Db, SettingKey};
#[cfg(windows)]
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
#[cfg(not(windows))]
use tauri_plugin_notification::NotificationExt;

/// How a run of generations ended. Cancelled and paused jobs don't count: the user stopped
/// those themselves.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GenerationRun {
    /// Generate jobs that finished and saved their images.
    pub completed: usize,
    /// Generate jobs that failed.
    pub failed: usize,
}

impl GenerationRun {
    /// The notification's title and body, or `None` when nothing finished or failed.
    pub fn message(&self) -> Option<(String, String)> {
        let (done, failed) = (self.completed, self.failed);
        match (done, failed) {
            (0, 0) => None,
            (1, 0) => Some(("Image ready".into(), "Your generation finished.".into())),
            (n, 0) => Some(("Images ready".into(), format!("{n} generations finished."))),
            (0, 1) => Some((
                "Generation failed".into(),
                "Open the app to see what went wrong.".into(),
            )),
            (0, n) => Some((
                "Generations failed".into(),
                format!("{n} generations failed. Open the app to see what went wrong."),
            )),
            (done, failed) => Some((
                "Generations finished".into(),
                format!("{done} finished, {failed} failed."),
            )),
        }
    }
}

/// How a run of installs ended, by title. Cancelled installs don't count.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct InstallRun {
    /// Titles of the installs that finished.
    pub done: Vec<String>,
    /// Titles of the installs that failed.
    pub failed: Vec<String>,
}

impl InstallRun {
    /// The notification's title and body, or `None` when nothing finished or failed.
    pub fn message(&self) -> Option<(String, String)> {
        const SEE_WHY: &str = "Open Downloads to see why.";
        match (self.done.as_slice(), self.failed.as_slice()) {
            ([], []) => None,
            ([one], []) => Some(("Install finished".into(), format!("{one} is ready."))),
            (done, []) => Some((
                "Installs finished".into(),
                format!("{} installs are ready.", done.len()),
            )),
            ([], [one]) => Some((
                "Install failed".into(),
                format!("{one} didn't install. {SEE_WHY}"),
            )),
            ([], failed) => Some((
                "Installs failed".into(),
                format!("{} installs failed. {SEE_WHY}", failed.len()),
            )),
            (done, failed) => Some((
                "Installs finished".into(),
                format!("{} ready, {} failed. {SEE_WHY}", done.len(), failed.len()),
            )),
        }
    }
}

/// Installs that ended since the download queue last emptied.
static INSTALLS: Mutex<InstallRun> = Mutex::new(InstallRun {
    done: Vec::new(),
    failed: Vec::new(),
});

/// Record how one install job ended: `ended` is its title and whether it finished (`true`) or
/// failed, or `None` for a paused or cancelled one. When the queue has emptied
/// (`queue_empty`), notify about every install since the last notification.
pub fn install_ended(app: &AppHandle, ended: Option<(&str, bool)>, queue_empty: bool) {
    let run = {
        let mut installs = INSTALLS.lock().unwrap_or_else(|e| e.into_inner());
        record_install(&mut installs, ended, queue_empty)
    };
    if let Some((title, body)) = run.and_then(|run| run.message()) {
        show(app, &title, &body);
    }
}

/// Add `ended` to `installs`; once the queue is empty, hand back the whole run and start a
/// new one.
fn record_install(
    installs: &mut InstallRun,
    ended: Option<(&str, bool)>,
    queue_empty: bool,
) -> Option<InstallRun> {
    match ended {
        Some((title, true)) => installs.done.push(title.to_string()),
        Some((title, false)) => installs.failed.push(title.to_string()),
        None => {}
    }
    queue_empty.then(|| std::mem::take(installs))
}

/// Notify about a run of generations that just emptied the GPU queue.
pub fn generations_ended(app: &AppHandle, run: GenerationRun) {
    if let Some((title, body)) = run.message() {
        show(app, &title, &body);
    }
}

/// True unless Settings turned the notification off.
fn enabled(db: &Db) -> bool {
    db.get_setting(SettingKey::NotifyWhenDone.as_str())
        .ok()
        .flatten()
        .is_none_or(|v| v.trim() != "0")
}

/// Whether to post: only when it's on and no app window has focus.
fn should_show(enabled: bool, focused: bool) -> bool {
    enabled && !focused
}

fn any_window_focused(app: &AppHandle) -> bool {
    app.webview_windows()
        .values()
        .any(|w| w.is_focused().unwrap_or(false))
}

fn show(app: &AppHandle, title: &str, body: &str) {
    let enabled = match app.state::<AppState>().db.lock() {
        Ok(db) => enabled(&db),
        Err(_) => return,
    };
    if !should_show(enabled, any_window_focused(app)) {
        return;
    }
    if let Err(e) = post(app, title, body) {
        log::warn!("could not show the \"{title}\" notification: {e}");
    }
}

/// Post a Windows toast that brings the app window to the front when clicked.
///
/// `tauri-plugin-notification` can't do that on desktop: it drops the toast's click. So the
/// toast is posted here the way the plugin posts it (same app id, silent), with a click
/// handler added. Windows calls the handler while the app runs, from the popup or from the
/// notification centre.
#[cfg(windows)]
fn post(app: &AppHandle, title: &str, body: &str) -> Result<(), String> {
    use tauri_winrt_notification::Toast;
    let exe = tauri::utils::platform::current_exe().map_err(|e| e.to_string())?;
    let app_id = toast_app_id(&app.config().identifier, exe.parent());
    let app = app.clone();
    Toast::new(app_id)
        .title(title)
        .text1(body)
        .sound(None)
        .on_activated(move |_action| {
            crate::startup::focus_existing_window(&app);
            Ok(())
        })
        .show()
        .map_err(|e| e.to_string())
}

/// Post the notification through the plugin (no click handling off Windows).
#[cfg(not(windows))]
fn post(app: &AppHandle, title: &str, body: &str) -> Result<(), String> {
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| e.to_string())
}

/// The AppUserModelID a toast goes out under, by `tauri-plugin-notification`'s rule: the
/// app's `identifier` for an installed app (its Start menu shortcut registers that id, so
/// the toast shows the app's name and icon), else PowerShell's for a build run from Cargo's
/// `target/debug` or `target/release`, where no shortcut registers the id and Windows would
/// drop the toast.
#[cfg(windows)]
fn toast_app_id<'a>(identifier: &'a str, exe_dir: Option<&Path>) -> &'a str {
    let from_cargo = exe_dir.is_some_and(|dir| {
        let mut parts = dir.components().rev().map(|c| c.as_os_str());
        let profile = parts.next();
        let target = parts.next();
        target.is_some_and(|t| t == "target")
            && profile.is_some_and(|p| p == "debug" || p == "release")
    });
    if from_cargo {
        tauri_winrt_notification::Toast::POWERSHELL_APP_ID
    } else {
        identifier
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generations(completed: usize, failed: usize) -> Option<(String, String)> {
        GenerationRun { completed, failed }.message()
    }

    #[test]
    fn a_generation_run_says_how_it_ended() {
        assert_eq!(generations(0, 0), None);
        assert_eq!(
            generations(1, 0),
            Some(("Image ready".into(), "Your generation finished.".into()))
        );
        assert_eq!(
            generations(4, 0),
            Some(("Images ready".into(), "4 generations finished.".into()))
        );
        assert_eq!(generations(0, 1).unwrap().0, "Generation failed");
        assert!(generations(0, 3)
            .unwrap()
            .1
            .starts_with("3 generations failed."));
        assert_eq!(
            generations(2, 1),
            Some((
                "Generations finished".into(),
                "2 finished, 1 failed.".into()
            ))
        );
    }

    fn installs(done: &[&str], failed: &[&str]) -> Option<(String, String)> {
        InstallRun {
            done: done.iter().map(|s| s.to_string()).collect(),
            failed: failed.iter().map(|s| s.to_string()).collect(),
        }
        .message()
    }

    #[test]
    fn an_install_run_names_a_lone_install_and_counts_the_rest() {
        assert_eq!(installs(&[], &[]), None);
        assert_eq!(
            installs(&["ComfyUI"], &[]),
            Some(("Install finished".into(), "ComfyUI is ready.".into()))
        );
        assert_eq!(
            installs(&["Flux", "SDXL"], &[]),
            Some(("Installs finished".into(), "2 installs are ready.".into()))
        );
        assert_eq!(
            installs(&[], &["Flux"]),
            Some((
                "Install failed".into(),
                "Flux didn't install. Open Downloads to see why.".into()
            ))
        );
        assert_eq!(installs(&[], &["a", "b"]).unwrap().0, "Installs failed");
        assert_eq!(
            installs(&["a"], &["b"]).unwrap().1,
            "1 ready, 1 failed. Open Downloads to see why."
        );
    }

    #[test]
    fn installs_are_reported_once_the_queue_empties() {
        let mut installs = InstallRun::default();
        assert_eq!(
            record_install(&mut installs, Some(("Flux", true)), false),
            None
        );
        // The last job of the run was cancelled: the run still ends here.
        let run = record_install(&mut installs, None, true).unwrap();
        assert_eq!(run.done, vec!["Flux".to_string()]);
        assert!(run.failed.is_empty());
        assert_eq!(installs, InstallRun::default(), "a new run starts empty");

        let run = record_install(&mut installs, Some(("SDXL", false)), true).unwrap();
        assert_eq!(run.failed, vec!["SDXL".to_string()]);
        assert!(run.done.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn an_installed_app_posts_under_its_own_id_and_a_cargo_build_under_powershells() {
        use tauri_winrt_notification::Toast;
        let id = "com.example.app";
        let installed = Path::new(r"C:\Program Files\Example");
        assert_eq!(toast_app_id(id, Some(installed)), id);
        for dev in [r"C:\src\app\target\debug", r"C:\src\app\target\release"] {
            assert_eq!(
                toast_app_id(id, Some(Path::new(dev))),
                Toast::POWERSHELL_APP_ID,
                "{dev}"
            );
        }
        // Only Cargo's own folder layout counts, not a folder that happens to be named so.
        let lookalike = Path::new(r"C:\Apps\debug");
        assert_eq!(toast_app_id(id, Some(lookalike)), id);
        assert_eq!(toast_app_id(id, None), id);
    }

    #[test]
    fn it_shows_only_when_on_and_in_the_background() {
        assert!(should_show(true, false));
        assert!(!should_show(true, true));
        assert!(!should_show(false, false));
    }

    #[test]
    fn it_is_on_until_settings_turns_it_off() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ogs-notify-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir).unwrap();
        assert!(enabled(&db));
        db.set_setting(SettingKey::NotifyWhenDone.as_str(), "0")
            .unwrap();
        assert!(!enabled(&db));
        db.set_setting(SettingKey::NotifyWhenDone.as_str(), "1")
            .unwrap();
        assert!(enabled(&db));
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
