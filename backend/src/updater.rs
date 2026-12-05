//! In-app updates for the direct-download (NSIS) build.
//!
//! The update feed is `latest.json` on the newest GitHub release (`plugins.updater` in
//! `tauri.conf.json`). `tauri-plugin-updater` reads it, downloads the installer and checks its
//! minisign signature against the public key in the config before anything runs. Only
//! release NSIS installs look: dev builds have nothing to update, release candidates are
//! install-only test builds, and the Microsoft Store updates MSIX installs itself
//! ([`UpdateChannel`]).
//!
//! The screens drive it in three steps (`commands/updater.rs`): check, download (with
//! [`UpdateProgress`] events), then install, which runs the installer and quits. The installer
//! starts the new version when it is done.

use crate::{app_paths, download_manager, gpu_jobs};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};
use tauri_specta::Event;

/// Longest a check or download may wait on the network before it fails.
const NETWORK_TIMEOUT: Duration = Duration::from_secs(60);

/// Shortest gap between two download progress events.
const PROGRESS_EVERY: Duration = Duration::from_millis(150);

/// Where this copy of the app gets its updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UpdateChannel {
    /// A dev build (`tauri dev`, tests): it never looks for updates.
    Dev,
    /// A release candidate (its version has a pre-release part, e.g. `0.3.0-rc.1`): an
    /// install-only test build from a GitHub pre-release. It never looks for updates; the next
    /// one is installed by hand.
    Prerelease,
    /// An MSIX install (Microsoft Store or sideload): Windows updates it, never the app.
    Store,
    /// A release build installed with the NSIS installer: the app checks the update feed.
    Direct,
}

/// Where a build gets its updates: dev builds and release candidates (`prerelease`) never
/// update, and an MSIX package (`msix`) leaves it to the Store.
pub(crate) fn channel_for(debug_build: bool, prerelease: bool, msix: bool) -> UpdateChannel {
    if debug_build {
        UpdateChannel::Dev
    } else if prerelease {
        UpdateChannel::Prerelease
    } else if msix {
        UpdateChannel::Store
    } else {
        UpdateChannel::Direct
    }
}

/// Whether an app version is a pre-release (SemVer with a `-` part, e.g. `0.3.0-rc.1`).
/// Build metadata (`+…`) alone doesn't make one.
pub(crate) fn is_prerelease(version: &str) -> bool {
    version.split('+').next().unwrap_or(version).contains('-')
}

/// This process's [`UpdateChannel`].
pub fn update_channel() -> UpdateChannel {
    channel_for(
        cfg!(debug_assertions),
        is_prerelease(env!("CARGO_PKG_VERSION")),
        app_paths::is_msix_packaged(),
    )
}

/// A newer version the update feed offers.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AvailableUpdate {
    /// The new version, e.g. `0.3.0`.
    pub version: String,
    /// The version running now.
    pub current_version: String,
    /// Release notes (`notes` in `latest.json`, plain text or Markdown); empty when there are none.
    pub notes: String,
}

impl AvailableUpdate {
    fn from_update(update: &Update) -> Self {
        Self {
            version: update.version.clone(),
            current_version: update.current_version.clone(),
            notes: update.body.clone().unwrap_or_default().trim().to_string(),
        }
    }
}

/// `updater://progress` while the update downloads.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "updater://progress")]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    /// Bytes downloaded so far.
    pub downloaded: u64,
    /// The download's size in bytes, when the server said.
    pub total: Option<u64>,
}

/// What would be cut short if the update installed now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UpdateBlocker {
    /// Nothing: it can install.
    None,
    /// A GPU job (an image, an upscale, a prompt tool) is running.
    GpuJob,
    /// A download or install (a model, ComfyUI) is running.
    Download,
}

/// What a running GPU job (`gpu_job`) or download (`download`) means for installing now.
/// A GPU job is named first: it is the one the user is watching.
pub(crate) fn blocker_for(gpu_job: bool, download: bool) -> UpdateBlocker {
    if gpu_job {
        UpdateBlocker::GpuJob
    } else if download {
        UpdateBlocker::Download
    } else {
        UpdateBlocker::None
    }
}

/// What a running job or download means for installing now.
pub fn update_blocker() -> UpdateBlocker {
    blocker_for(gpu_jobs::has_running_job(), download_manager::worker_busy())
}

/// The update the last check found, and its installer once downloaded and verified.
struct Pending {
    update: Update,
    installer: Option<Vec<u8>>,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn pending() -> std::sync::MutexGuard<'static, Option<Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Why this channel doesn't check, in plain words, or `None` when it does.
pub(crate) fn channel_refusal(channel: UpdateChannel) -> Option<&'static str> {
    match channel {
        UpdateChannel::Direct => None,
        UpdateChannel::Store => Some("The Microsoft Store keeps this copy up to date."),
        UpdateChannel::Dev => Some("Dev builds don't check for updates."),
        UpdateChannel::Prerelease => {
            Some("Test builds (release candidates) don't check for updates.")
        }
    }
}

/// A plain message for an updater error from step `step`, with the details in the log.
fn plain_error(step: UpdateStep, error: &tauri_plugin_updater::Error) -> String {
    use tauri_plugin_updater::Error as E;
    log::warn!("update {step:?} failed: {error}");
    let signature = matches!(
        error,
        E::Minisign(_) | E::Base64(_) | E::SignatureUtf8(_) | E::SignedVersionMismatch { .. }
    );
    message_for(step, signature)
}

/// Which step of an update failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UpdateStep {
    Check,
    Download,
    Install,
}

/// The message for a failed `step`. `bad_signature`: the download didn't match the update
/// key, so nothing was installed.
pub(crate) fn message_for(step: UpdateStep, bad_signature: bool) -> String {
    if bad_signature {
        return "The update didn't pass its signature check, so it wasn't installed. \
                Try again later."
            .into();
    }
    match step {
        UpdateStep::Check => {
            "The update server couldn't be reached. Check your internet connection and try again."
        }
        UpdateStep::Download => {
            "The update didn't finish downloading. Check your internet connection and try again."
        }
        UpdateStep::Install => "The update installer didn't start. Try again later.",
    }
    .into()
}

/// Ask the update feed for a newer version. The answer is kept for [`download`].
///
/// # Errors
/// A plain message when this build doesn't check for updates or the feed can't be read.
pub async fn check(app: &AppHandle) -> Result<Option<AvailableUpdate>, String> {
    if let Some(why) = channel_refusal(update_channel()) {
        return Err(why.into());
    }
    let hook_app = app.clone();
    let updater = app
        .updater_builder()
        .timeout(NETWORK_TIMEOUT)
        .on_before_exit(move || before_installer_exit(&hook_app))
        .build()
        .map_err(|e| plain_error(UpdateStep::Check, &e))?;
    let found = updater
        .check()
        .await
        .map_err(|e| plain_error(UpdateStep::Check, &e))?;
    let mut slot = pending();
    *slot = None;
    let Some(update) = found else {
        log::info!("update check: up to date");
        return Ok(None);
    };
    log::info!("update check: {} is available", update.version);
    let info = AvailableUpdate::from_update(&update);
    *slot = Some(Pending {
        update,
        installer: None,
    });
    Ok(Some(info))
}

/// Download the update the last [`check`] found and verify its signature, sending
/// [`UpdateProgress`] as it goes. The installer is kept for [`install`].
///
/// # Errors
/// A plain message when nothing was found to download, the download fails, or the signature
/// doesn't match the update key.
pub async fn download(app: &AppHandle) -> Result<(), String> {
    let update = pending()
        .as_ref()
        .map(|p| p.update.clone())
        .ok_or_else(|| "Check for updates first.".to_string())?;
    let mut downloaded = 0u64;
    let mut last_sent: Option<Instant> = None;
    let bytes = update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                if last_sent.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY) {
                    last_sent = Some(Instant::now());
                    let _ = UpdateProgress { downloaded, total }.emit(app);
                }
            },
            || {},
        )
        .await
        .map_err(|e| plain_error(UpdateStep::Download, &e))?;
    let size = bytes.len() as u64;
    let _ = UpdateProgress {
        downloaded: size,
        total: Some(size),
    }
    .emit(app);
    match pending().as_mut() {
        Some(p) if p.update.version == update.version => {
            p.installer = Some(bytes);
            Ok(())
        }
        // A newer check replaced it meanwhile.
        _ => Err("The update changed while it downloaded. Check for updates again.".into()),
    }
}

/// Run the downloaded installer and quit; the installer starts the new version when it is
/// done. Refused while a GPU job, a download or a data folder move is running.
///
/// # Errors
/// A plain message when it's refused, nothing was downloaded, or the installer can't start.
/// On success the app has quit, so nothing returns.
pub fn install(app: &AppHandle) -> Result<(), String> {
    match update_blocker() {
        UpdateBlocker::None => {}
        UpdateBlocker::GpuJob => {
            return Err("Wait for the current job to finish before updating.".into())
        }
        UpdateBlocker::Download => {
            return Err("Wait for the current download to finish before updating.".into())
        }
    }
    if app_paths::is_move_in_progress() {
        return Err("Wait for the data folder move to finish before updating.".into());
    }
    let Some((update, bytes)) = take_downloaded() else {
        return Err("Download the update first.".into());
    };
    log::info!("installing update {}", update.version);
    // On Windows a successful install quits inside this call (after `before_installer_exit`).
    let result = update.install(&bytes);
    // Still here: the installer didn't start. The hook may have hidden the window already.
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
    }
    // Keep it for Try again, unless a newer check replaced it meanwhile.
    pending().get_or_insert(Pending {
        update,
        installer: Some(bytes),
    });
    result.map_err(|e| plain_error(UpdateStep::Install, &e))
}

/// The found update and its verified installer, taken out for installing; `None` (and the
/// found update left in place) while it isn't downloaded yet.
fn take_downloaded() -> Option<(Update, Vec<u8>)> {
    let mut slot = pending();
    if slot.as_ref().is_some_and(|p| p.installer.is_some()) {
        let Pending { update, installer } = slot.take()?;
        return Some((update, installer?));
    }
    None
}

/// Just before the installer runs and the app quits (`std::process::exit`, which skips the
/// normal exit path): save the window's place, stop ComfyUI so it frees the GPU and its files,
/// and let Tauri tidy up.
fn before_installer_exit(app: &AppHandle) {
    use tauri_plugin_window_state::{AppHandleExt, StateFlags};
    let _ = app.save_window_state(StateFlags::all() & !StateFlags::VISIBLE);
    crate::shutdown_comfy(app);
    app.cleanup_before_exit();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_release_nsis_builds_check() {
        assert_eq!(channel_for(true, false, false), UpdateChannel::Dev);
        assert_eq!(channel_for(true, true, true), UpdateChannel::Dev);
        assert_eq!(channel_for(false, false, true), UpdateChannel::Store);
        assert_eq!(channel_for(false, false, false), UpdateChannel::Direct);
        assert!(channel_refusal(UpdateChannel::Direct).is_none());
        assert!(channel_refusal(UpdateChannel::Store).is_some());
        assert!(channel_refusal(UpdateChannel::Dev).is_some());
        assert!(channel_refusal(UpdateChannel::Prerelease).is_some());
    }

    #[test]
    fn release_candidates_never_check() {
        assert_eq!(channel_for(false, true, false), UpdateChannel::Prerelease);
        // A sideloaded MSIX of a release candidate is still a test build.
        assert_eq!(channel_for(false, true, true), UpdateChannel::Prerelease);
        assert!(is_prerelease("0.3.0-rc.1"));
        assert!(is_prerelease("1.0.0-beta.2+build.5"));
        assert!(!is_prerelease("0.3.0"));
        assert!(!is_prerelease("0.3.0+build-5"));
    }

    #[test]
    fn this_test_build_never_checks() {
        // Tests are debug builds; `check` refuses before touching the network.
        assert_eq!(update_channel(), UpdateChannel::Dev);
    }

    #[test]
    fn a_running_job_or_download_blocks_install() {
        assert_eq!(blocker_for(false, false), UpdateBlocker::None);
        assert_eq!(blocker_for(true, false), UpdateBlocker::GpuJob);
        assert_eq!(blocker_for(false, true), UpdateBlocker::Download);
        assert_eq!(blocker_for(true, true), UpdateBlocker::GpuJob);
    }

    #[test]
    fn failures_read_plainly() {
        assert!(message_for(UpdateStep::Check, false).contains("internet connection"));
        assert!(message_for(UpdateStep::Download, false).contains("download"));
        assert!(message_for(UpdateStep::Install, false).contains("installer"));
        // A bad signature says so, whichever step found it.
        let bad = message_for(UpdateStep::Download, true);
        assert!(bad.contains("signature") && bad.contains("wasn't installed"));
    }

    #[test]
    fn the_config_points_at_the_signed_github_feed() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        let updater = &conf["plugins"]["updater"];
        assert_eq!(
            updater["endpoints"],
            serde_json::json!([
                "https://github.com/Jamie-Fairweather/open-gen-studio/releases/latest/download/latest.json"
            ])
        );
        // Base64 of "untrusted comment: minisign public key: 9A5153E862F44CC…".
        let pubkey = updater["pubkey"].as_str().expect("pubkey");
        assert!(pubkey.starts_with(
            "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDlBNTE1M0U4NjJGNDRDQw"
        ));
        assert_eq!(conf["bundle"]["createUpdaterArtifacts"], true);
    }
}
