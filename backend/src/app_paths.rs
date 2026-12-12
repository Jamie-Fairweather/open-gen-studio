//! App data lives under a human-readable folder, not the reverse-DNS identifier.
//! Tauri's `app_data_dir()` resolves to `{dataDir}/{identifier}` (e.g. `com.open-gen-studio`);
//! we use `{dataDir}/Open Gen Studio` instead (or `Open Gen Studio Dev` in debug builds).
//!
//! Users may relocate the heavy data root (models, runtimes, gallery, DB) via a pointer file
//! that always lives under the fixed locator dir:
//! `{locator}/data-root.json` → `{ "path": "D:\\…" }` (custom or MSIX default) or
//! `{ "path": null }` (unpackaged default, where preferred == locator).
//!
//! New installs default the library to the local (non-roaming) app data folder
//! (`%LOCALAPPDATA%\Open Gen Studio`): tens of GB of models must never sync with a roaming
//! profile. Installs whose library already lives under the locator keep it there.

mod leftovers;
mod relocate;

pub(crate) use leftovers::{forget_move_leftovers, move_leftovers};
pub(crate) use relocate::{
    drive_space, is_inside, remove_path, space_shortfall, DriveSpace, SpaceNeed,
};

use crate::official_catalogs;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

static MOVE_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

/// The OS's local (non-roaming) app data folder, recorded once at launch
/// ([`init_local_data_dir`]). Unset (tests, or a platform without one), the default
/// library stays under the locator as before.
static LOCAL_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Record the OS's local app data folder (`%LOCALAPPDATA%` on Windows), where a new
/// install's library goes by default. Call once at launch, before the library is opened.
pub fn init_local_data_dir(dir: PathBuf) {
    if dir.is_absolute() {
        let _ = LOCAL_DATA_DIR.set(dir);
    }
}

pub fn is_move_in_progress() -> bool {
    MOVE_IN_PROGRESS.load(Ordering::SeqCst)
}

pub fn set_move_in_progress(active: bool) {
    MOVE_IN_PROGRESS.store(active, Ordering::SeqCst);
}

/// Folder name under the OS data directory (Windows: `%APPDATA%`).
/// Debug builds use a separate folder so `tauri dev` never touches release data.
pub const APP_DATA_FOLDER: &str = if cfg!(debug_assertions) {
    "Open Gen Studio Dev"
} else {
    "Open Gen Studio"
};

/// Tauri's bundle identifier in `tauri.conf.json`, which release builds run under.
pub const RELEASE_BUNDLE_ID: &str = "studio.opengen";

/// The bundle identifier this build runs under. It names Tauri's own folders (logs, WebView
/// data, window state) and the one-copy lock, so debug builds get their own: a dev build
/// can run beside an installed release and never shares its WebView data.
pub const BUNDLE_ID: &str = if cfg!(debug_assertions) {
    "studio.opengen.dev"
} else {
    RELEASE_BUNDLE_ID
};

const POINTER_FILE: &str = "data-root.json";

/// Top-level names moved when relocating the data root. Everything the app writes into a
/// library folder is one of these, so they are also exactly what "Remove all app data"
/// deletes from a folder the user picked.
pub(crate) const MIGRATE_NAMES: &[&str] = &[
    "open-gen-studio.db",
    "open-gen-studio.db-wal",
    "open-gen-studio.db-shm",
    "models",
    "runtimes",
    "gallery",
    "previews",
    "blueprints",
    "loras",
    "prompt-tools",
    "chat",
    "downloads",
    "tmp",
    "remote-size-cache.json",
    "hf-gated-cache.json",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DataRootPointer {
    /// Absolute library root. `null` only when default == locator (unpackaged).
    /// MSIX default is an explicit `%USERPROFILE%\Open Gen Studio` path, not null.
    path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DataDirInfo {
    pub path: String,
    pub is_custom: bool,
    /// Where `data-root.json` lives (may be a long MSIX AppData path).
    pub locator_path: String,
    /// Recommended default library root (short profile path under MSIX).
    pub default_path: String,
    pub storage_chosen: bool,
}

/// Free and total size of the drive a folder is on (`get_drive_space`). Each is `None` when
/// the OS can't say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DriveSpaceInfo {
    /// Bytes this user may still write there.
    pub free_bytes: Option<u64>,
    /// Size of the whole drive.
    pub total_bytes: Option<u64>,
}

/// [`DriveSpaceInfo`] for the drive holding `path` (or its nearest folder that exists, so a
/// folder about to be made works too).
///
/// # Errors
/// When `path` is not absolute: a relative path would measure wherever the app happens to run.
pub fn drive_space_info(path: &Path) -> Result<DriveSpaceInfo, String> {
    if !path.is_absolute() {
        return Err(format!("not a full folder path: {}", path.display()));
    }
    let space = drive_space(path);
    Ok(DriveSpaceInfo {
        free_bytes: space.free,
        total_bytes: space.total,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetDataDirResult {
    pub path: String,
    pub needs_restart: bool,
    pub migrated: bool,
}

/// Where a library move is (`data-dir://progress`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DataDirStage {
    /// Pausing the queue, stopping ComfyUI and waiting for jobs and downloads to stop.
    Preparing,
    /// Checking the new folder.
    Checking,
    /// Moving or copying the library; `current` / `total` are bytes.
    Copying,
    /// Checking the copied files.
    Verifying,
    /// Pointing the app at the new folder.
    Switching,
    /// Removing the old copy.
    Cleaning,
    /// The move finished; the app restarts.
    Done,
    /// The move failed and was rolled back; `message` says why.
    Error,
}

/// `data-dir://progress` payload while relocating the library.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "data-dir://progress")]
#[serde(rename_all = "camelCase")]
pub struct DataDirProgress {
    /// Where the move is.
    pub stage: DataDirStage,
    /// Status line for the move overlay.
    pub message: String,
    /// Bytes done while `stage` is `copying`; otherwise 0, or 1 when `done`.
    pub current: u64,
    /// Bytes to move while `stage` is `copying`; otherwise 0, or 1 when `done`.
    pub total: u64,
}

/// Shortest gap between two byte-progress events, so a big copy doesn't flood the UI.
const PROGRESS_EVERY: Duration = Duration::from_millis(150);

/// Fixed AppData locator — pointer file always lives here.
pub fn locator_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .data_dir()
        .map_err(|e| e.to_string())?
        .join(APP_DATA_FOLDER))
}

fn path_looks_msix_virtualized(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains(r"\packages\") && lower.contains(r"\localcache\")
}

/// True when this process has MSIX/AppX package identity (Store / sideload).
pub fn is_msix_packaged() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
        let mut len = 0u32;
        let err = unsafe { GetCurrentPackageFullName(&mut len, None) };
        // 15700 = APPMODEL_ERROR_NO_PACKAGE. Anything else (incl. buffer-too-small) is packaged.
        err.0 != 15700
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// MSIX virtualizes `%APPDATA%` under `Packages\…\LocalCache\Roaming\…`.
/// Tauri often returns the friendly `AppData\Roaming\…` view — canonicalize to see the real path.
pub fn is_msix_virtualized_path(path: &Path) -> bool {
    if path_looks_msix_virtualized(&path.to_string_lossy()) {
        return true;
    }
    fs::canonicalize(path)
        .map(|c| path_looks_msix_virtualized(&c.to_string_lossy()))
        .unwrap_or(false)
}

/// Recommended default library root. Under MSIX, prefer `%USERPROFILE%\Open Gen Studio`
/// so Comfy/pip paths stay under MAX_PATH without requiring admin long-path policy.
/// Otherwise the local app data folder (see [`default_root_for`]).
pub fn preferred_default_root(locator: &Path) -> PathBuf {
    if !is_msix_packaged() && !is_msix_virtualized_path(locator) {
        return default_root_for(locator, LOCAL_DATA_DIR.get().map(PathBuf::as_path));
    }
    match std::env::var_os("USERPROFILE") {
        Some(home) => PathBuf::from(home).join(APP_DATA_FOLDER),
        None => locator.to_path_buf(),
    }
}

/// Default library root outside MSIX: `{local}/Open Gen Studio`, so a new install never puts
/// models, runtimes and the gallery in the roaming profile. An install whose library already
/// lives under the locator (the old default) keeps the locator, so existing users see no
/// change. With no local folder known, the locator.
fn default_root_for(locator: &Path, local: Option<&Path>) -> PathBuf {
    match local {
        Some(local) if !dir_has_migrate_payload(locator) => local.join(APP_DATA_FOLDER),
        _ => locator.to_path_buf(),
    }
}

/// Path unpackaged processes (portable Python / Comfy) can open.
/// Strips `\\?\` and expands MSIX AppData redirection.
pub fn path_visible_outside_msix(path: &Path) -> PathBuf {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    PathBuf::from(strip_verbatim_prefix(&canon.to_string_lossy()))
}

/// `\\?\C:\x` → `C:\x`, `\\?\UNC\srv\share` → `\\srv\share`; anything else unchanged.
pub(crate) fn strip_verbatim_prefix(path: &str) -> String {
    path.strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| path.strip_prefix(r"\\?\").map(str::to_string))
        .unwrap_or_else(|| path.to_string())
}

/// True for a whole drive or network share (`C:\`, `\\?\D:\`, `\\nas\share`, `/`):
/// a path with no parent, as written or once resolved.
fn is_drive_root(path: &Path) -> bool {
    path.parent().is_none()
        || fs::canonicalize(path).is_ok_and(|resolved| resolved.parent().is_none())
}

/// Names besides the library's own entries ([`MIGRATE_NAMES`]) that may sit in a library
/// folder: the pointer and the list of old copies (the locator is the library on older
/// installs), the database's rollback journal (left behind when the app or the drive went
/// away mid-write, which is when startup recovery asks for the folder), and the files
/// Windows and macOS add to folders they show.
const OTHER_LIBRARY_NAMES: &[&str] = &[
    POINTER_FILE,
    leftovers::LEFTOVERS_FILE,
    "open-gen-studio.db-journal",
    "desktop.ini",
    "Thumbs.db",
    ".DS_Store",
];

/// True when a file or folder called `name` belongs in a library folder: one of the names
/// the app keeps there, or the temp file of an atomic write of one.
fn is_library_name(name: &str) -> bool {
    let name = name.strip_suffix(".tmp").unwrap_or(name);
    MIGRATE_NAMES
        .iter()
        .chain(OTHER_LIBRARY_NAMES)
        .any(|own| own.eq_ignore_ascii_case(name))
}

/// Names in `folder` that don't belong in a library folder, sorted (none when the folder is
/// missing or can't be listed).
fn other_entries(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !is_library_name(name))
        .collect();
    names.sort();
    names
}

/// Why `folder` can't be the library folder, given the user's own `user_folders`; `None`
/// when it can. The app finds, moves, counts and deletes its files in the library by name,
/// so the folder must hold nothing else: not a whole drive, not one of the user's own
/// folders or one holding them (a home-folder library's `downloads` is the user's
/// Downloads), and no other files. An empty folder, a missing one and an existing library
/// are fine.
fn library_folder_problem(folder: &Path, user_folders: &[PathBuf]) -> Option<String> {
    let suggestion = folder.join(APP_DATA_FOLDER);
    if is_drive_root(folder) {
        return Some(format!(
            "{} is a whole drive. Pick a folder on it instead, for example {}.",
            folder.display(),
            suggestion.display()
        ));
    }
    if holds_any(folder, user_folders) {
        return Some(format!(
            "{} holds your own files, like Documents or Downloads. Pick a folder just for \
             the library, for example {}.",
            folder.display(),
            suggestion.display()
        ));
    }
    let others = other_entries(folder);
    if others.is_empty() {
        return None;
    }
    const SHOWN: usize = 3;
    let mut listed = others[..others.len().min(SHOWN)].join(", ");
    if others.len() > SHOWN {
        listed.push_str(", …");
    }
    Some(format!(
        "{} already has other files in it ({listed}). Pick an empty folder, for example {}.",
        folder.display(),
        suggestion.display()
    ))
}

/// Refuse `folder` as the library folder unless it is a folder of its own (see
/// [`library_folder_problem`]): the message says why and suggests a subfolder.
fn ensure_library_folder(folder: &Path) -> Result<(), String> {
    match library_folder_problem(folder, &user_folders()) {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

/// The pointer file (`data-root.json`) in `locator`, naming the library folder.
pub(crate) fn pointer_path(locator: &Path) -> PathBuf {
    locator.join(POINTER_FILE)
}

fn read_pointer(locator: &Path) -> Option<DataRootPointer> {
    read_json(&pointer_path(locator))
}

/// `path` parsed as JSON, or `None` when it is missing or unreadable.
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Write the pointer atomically ([`write_file_atomic`]), so a crash mid-write leaves the
/// old pointer (never an empty or half-written one).
fn write_pointer(locator: &Path, path: Option<&Path>) -> Result<(), String> {
    let pointer = DataRootPointer {
        path: path.map(|p| p.to_string_lossy().into_owned()),
    };
    let json = serde_json::to_string_pretty(&pointer).map_err(|e| e.to_string())?;
    write_file_atomic(locator, POINTER_FILE, json.as_bytes())
}

/// Write `bytes` to `dir/name` through a flushed temp file renamed over the old one.
fn write_file_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let dest = dir.join(name);
    let tmp = dir.join(format!("{name}.tmp"));
    let written = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &dest)
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Couldn't save {}: {e}", dest.display()));
    }
    Ok(())
}

/// True when the user confirmed a storage location, or legacy library data exists.
///
/// Do **not** treat `open-gen-studio.db` alone as chosen — `Db::open` creates it on
/// every cold start before first-run can ask, which would skip the storage step.
pub fn storage_chosen(locator: &Path) -> bool {
    if pointer_path(locator).is_file() {
        return true;
    }
    // Pre-pointer installs already had weights / Comfy under the locator.
    locator.join("models").is_dir() || locator.join("runtimes").is_dir()
}

/// The user's own folders: home, Desktop, Documents, Downloads, Pictures, Videos, Music.
fn user_folders() -> Vec<PathBuf> {
    [
        dirs::home_dir(),
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::download_dir(),
        dirs::picture_dir(),
        dirs::video_dir(),
        dirs::audio_dir(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The app's own folders: the running executable's folder and the catalogs shipped in it
/// ([`official_catalogs`]). On Windows, the only platform the app runs on, Tauri's resource
/// folder is the executable's folder, so this needs no `AppHandle`: "Remove all app data"
/// runs in a process of its own, before Tauri starts.
pub(crate) fn app_folders() -> Vec<PathBuf> {
    let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = official_catalogs::Catalog::ALL
        .iter()
        .map(|catalog| catalog.bundled_dir(&exe_dir))
        .collect();
    folders.push(exe_dir);
    folders
}

/// Folders that library work (a move, "Remove all app data", the Storage count and
/// clean-ups) never deletes or moves, nor any folder holding one: the user's own folders
/// and the app's own ([`app_folders`]). The default library is the install folder, so its
/// entries sit right beside the app and the catalogs it ships.
pub(crate) fn kept_folders() -> Vec<PathBuf> {
    user_folders().into_iter().chain(app_folders()).collect()
}

/// True when deleting `path` would delete one of `folders` (it is one, or holds one).
pub(crate) fn holds_any(path: &Path, folders: &[PathBuf]) -> bool {
    folders.iter().any(|folder| is_inside(folder, path))
}

/// True when deleting `path` would take one of the [`kept_folders`] with it. A library
/// entry is never deleted then: a library picked as, say, the home folder has a
/// `downloads` entry that is the user's Downloads folder.
pub(crate) fn holds_kept_folder(path: &Path) -> bool {
    holds_any(path, &kept_folders())
}

/// `root/name` for one of the library's own entries ([`MIGRATE_NAMES`]), or `None` when
/// that path is (or holds) one of the [`kept_folders`]. A library folder is refused when
/// it holds the user's folders ([`library_folder_problem`]), but an older version let the
/// library be the home folder, whose `downloads` entry is the user's Downloads: a move, the
/// Storage count and clean-ups must never touch that. Nor the app's own folders, which an
/// install-folder library would hold if the shipped catalogs ever took a library name.
pub(crate) fn library_entry(root: &Path, name: &str) -> Option<PathBuf> {
    library_entry_keeping(root, name, &kept_folders())
}

/// [`library_entry`] with the folders to keep given.
pub(crate) fn library_entry_keeping(root: &Path, name: &str, kept: &[PathBuf]) -> Option<PathBuf> {
    let path = root.join(name);
    (!holds_any(&path, kept)).then_some(path)
}

pub(crate) fn paths_equal(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

/// Resolve the active data root from a locator + optional pointer.
pub fn resolve_data_dir(locator: &Path) -> PathBuf {
    resolve_with(locator, &preferred_default_root(locator))
}

/// [`resolve_data_dir`] with the default root given.
fn resolve_with(locator: &Path, preferred: &Path) -> PathBuf {
    let preferred = preferred.to_path_buf();
    match read_pointer(locator) {
        Some(DataRootPointer { path: Some(custom) }) => {
            let custom = PathBuf::from(custom.trim());
            if custom.is_absolute() {
                custom
            } else {
                preferred
            }
        }
        // Explicit default (`path: null`): keep locator if library data already
        // lives there (pre-MSIX-short-path installs); otherwise use preferred.
        Some(DataRootPointer { path: None }) => {
            if dir_has_migrate_payload(locator) {
                locator.to_path_buf()
            } else {
                preferred
            }
        }
        // No pointer yet: prefer short root under MSIX; preserve locator when
        // legacy models/runtimes already exist there.
        None => {
            if dir_has_migrate_payload(locator) {
                locator.to_path_buf()
            } else {
                preferred
            }
        }
    }
}

/// Data root to open at startup, given the default library root `preferred` (what
/// [`preferred_default_root`] returns for `locator`).
///
/// Unlike [`resolve_data_dir`], this refuses a library folder the user picked (the
/// pointer names a path) when that folder is gone: a detached USB / network drive or a
/// deleted folder must never be silently replaced by a new, empty library.
///
/// The one exception is the default library folder: when the pointer names it and it is gone (deleted to start
/// over), the app starts fresh there like a new install instead of asking
/// ([`start_fresh_at_default`]). Nothing in it was on a drive that might come back.
pub fn startup_data_dir(locator: &Path, preferred: &Path) -> Result<PathBuf, String> {
    let dir = resolve_with(locator, preferred);
    let points_at_folder = matches!(
        read_pointer(locator),
        Some(DataRootPointer { path: Some(_) })
    );
    if !points_at_folder || dir.is_dir() {
        return Ok(dir);
    }
    if same_folder(&dir, preferred) {
        start_fresh_at_default(locator, &dir)?;
        return Ok(dir);
    }
    Err(format!(
        "Open Gen Studio can't find your library folder:\n{}\n\n\
         If it's on a USB stick or network drive, connect it and choose Retry.",
        dir.display()
    ))
}

/// The pointer names the default library folder `dir`, which is gone: start over as a new
/// install. The folder is created again and the pointer removed, so the first-run screens
/// ask where to keep the library, as they do on a new install. Without a pointer the
/// library still resolves to `dir`: it was the default.
fn start_fresh_at_default(locator: &Path, dir: &Path) -> Result<(), String> {
    log::info!(
        "startup: the default library folder {} is gone; starting a new library there",
        dir.display()
    );
    fs::create_dir_all(dir).map_err(|e| {
        format!(
            "Open Gen Studio couldn't create a new library folder in\n{}\n\n{e}",
            dir.display()
        )
    })?;
    // A pointer left behind only skips the first-run question; the library still opens.
    if let Err(e) = fs::remove_file(pointer_path(locator)) {
        log::warn!("startup: couldn't remove the old library pointer: {e}");
    }
    Ok(())
}

/// True when `a` and `b` name the same folder, whether or not it exists: the same folder
/// once resolved, or the same path written differently (a `\\?\` prefix, `/` or `\`, a
/// trailing separator, or, on Windows, letter case).
fn same_folder(a: &Path, b: &Path) -> bool {
    fn key(path: &Path) -> String {
        let text = strip_verbatim_prefix(&path.to_string_lossy());
        let parts: Vec<String> = Path::new(&text)
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let joined = parts.join("/");
        if cfg!(windows) {
            joined.to_lowercase()
        } else {
            joined
        }
    }
    paths_equal(a, b) || key(a) == key(b)
}

/// Point `data-root.json` at `target` without moving anything.
fn point_data_root(locator: &Path, target: &Path) -> Result<(), String> {
    point_with(locator, target, &preferred_default_root(locator))
}

/// [`point_data_root`] with the default root given.
fn point_with(locator: &Path, target: &Path, preferred: &Path) -> Result<(), String> {
    if paths_equal(target, preferred) && paths_equal(preferred, locator) {
        // Classic non-MSIX default: pointer null means locator.
        write_pointer(locator, None)
    } else {
        // Custom folder, or MSIX short default outside the Packages path.
        write_pointer(locator, Some(target))
    }
}

/// Startup recovery: switch to the default library folder (creating it when missing).
/// Nothing is moved; whatever library already lives there is opened.
pub fn use_default_data_dir(locator: &Path) -> Result<PathBuf, String> {
    let target = preferred_default_root(locator);
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    point_data_root(locator, &target)?;
    Ok(target)
}

/// Startup recovery: open the library in `folder` (e.g. the drive came back under a
/// new letter). Nothing is moved; an empty folder starts a new library there. A folder
/// that isn't one of its own ([`library_folder_problem`]) is refused.
pub fn use_existing_data_dir(locator: &Path, folder: &Path) -> Result<PathBuf, String> {
    if !folder.is_absolute() {
        return Err("Data directory must be an absolute path".into());
    }
    ensure_library_folder(folder)?;
    if !folder.is_dir() {
        return Err(format!("Folder not found: {}", folder.display()));
    }
    point_data_root(locator, folder)?;
    Ok(folder.to_path_buf())
}

/// Folder holding the app's rotating log files (`{localData}/{identifier}/logs`).
pub fn logs_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_log_dir().map_err(|e| e.to_string())
}

/// Open the logs folder in the OS file manager; returns its path.
pub fn open_logs_dir(app: &AppHandle) -> Result<String, String> {
    let dir = logs_dir(app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Under MSIX, Explorer only finds the real (redirected) LocalCache path.
    let visible = path_visible_outside_msix(&dir);
    crate::blueprints::open_dir_in_os(&visible)?;
    Ok(visible.to_string_lossy().into_owned())
}

pub fn app_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let locator = locator_dir(app)?;
    Ok(resolve_data_dir(&locator))
}

pub fn data_dir_info(app: &AppHandle) -> Result<DataDirInfo, String> {
    let locator = locator_dir(app)?;
    let path = resolve_data_dir(&locator);
    let default_path = preferred_default_root(&locator);
    let is_custom = !paths_equal(&path, &default_path);
    Ok(DataDirInfo {
        path: path.to_string_lossy().into_owned(),
        is_custom,
        locator_path: locator.to_string_lossy().into_owned(),
        default_path: default_path.to_string_lossy().into_owned(),
        storage_chosen: storage_chosen(&locator),
    })
}

fn dir_has_migrate_payload(root: &Path) -> bool {
    MIGRATE_NAMES.iter().any(|name| root.join(name).exists())
}

/// Where a Default (`None`) or custom confirm will actually write.
/// The Tauri command's "are we moving?" check must use this — not `locator_dir`.
/// Under MSIX, Default is `%USERPROFILE%\Open Gen Studio`, not the Packages path.
/// A custom folder that isn't one of its own ([`library_folder_problem`]) is refused.
pub fn set_data_dir_destination(
    locator: &Path,
    requested: Option<&Path>,
) -> Result<PathBuf, String> {
    match requested {
        None => Ok(preferred_default_root(locator)),
        Some(p) => {
            if !p.is_absolute() {
                return Err("Data directory must be an absolute path".into());
            }
            ensure_library_folder(p)?;
            Ok(p.to_path_buf())
        }
    }
}

/// Check, before anything is paused or moved, that the library in `from` can move to
/// `to`. Errors are plain messages for the user (folder inside the library, already
/// a library, OneDrive, FAT32, not enough space).
pub fn check_move_destination(from: &Path, to: &Path) -> Result<(), String> {
    relocate::plan_move(from, to).map(|_| ())
}

/// Confirm default or custom data root. Returns whether the app should relaunch.
///
/// When the folder changes, the library is copied (or renamed on the same drive),
/// verified, and only then is the pointer switched and the old copy deleted. Saved paths
/// are stored relative to the library folder, so nothing in the DB is rewritten. Any
/// failure before the switch puts everything back.
/// Caller must pause/stop runtimes and close the live DB before calling when moving.
pub fn set_data_dir(app: &AppHandle, requested: Option<&Path>) -> Result<SetDataDirResult, String> {
    let locator = locator_dir(app)?;
    let current = resolve_data_dir(&locator);
    let target = set_data_dir_destination(&locator, requested)?;

    if paths_equal(&current, &target) {
        fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        point_data_root(&locator, &target)?;
        return Ok(SetDataDirResult {
            path: target.to_string_lossy().into_owned(),
            needs_restart: false,
            migrated: false,
        });
    }

    let plan = relocate::plan_move(&current, &target)?;
    let mut last_emit: Option<Instant> = None;
    let mut progress = |p: DataDirProgress| {
        // Byte ticks are throttled; stage changes and the final byte always go out.
        let byte_tick = p.stage == DataDirStage::Copying && p.current < p.total;
        if byte_tick && last_emit.is_some_and(|t| t.elapsed() < PROGRESS_EVERY) {
            return;
        }
        last_emit = Some(Instant::now());
        let _ = p.emit(app);
    };
    // The library stores its paths relative to its folder, so the moved DB needs no edit:
    // it resolves them under the new folder once the app reopens it there.
    let mut commit = |to: &Path| point_data_root(&locator, to);
    let report = relocate::run_move(&plan, &relocate::RealFs, &mut progress, &mut commit)?;
    if !report.leftovers.is_empty() {
        log::warn!(
            "data move: old copies left in {}: {}",
            current.display(),
            report.leftovers.join(", ")
        );
        // Settings > Storage lists them with a Delete action.
        if let Err(e) = leftovers::record_move_leftovers(&locator, &report.leftovers) {
            log::warn!("data move: couldn't record the old copies: {e}");
        }
    }

    Ok(SetDataDirResult {
        path: target.to_string_lossy().into_owned(),
        // The live session opened the old root (DB / downloads).
        needs_restart: true,
        migrated: report.migrated,
    })
}

/// Ask the user for a library folder. A whole drive, one of the user's own folders or a
/// folder with other files in it is refused with a message ([`library_folder_problem`]).
pub fn pick_data_dir(app: &AppHandle) -> Result<Option<String>, String> {
    let start = app_data_dir(app).or_else(|_| locator_dir(app))?;
    let picked = rfd::FileDialog::new()
        .set_title("Choose Open Gen Studio data folder")
        .set_directory(&start)
        .pick_folder();
    let Some(picked) = picked else {
        return Ok(None);
    };
    ensure_library_folder(&picked)?;
    Ok(Some(picked.to_string_lossy().into_owned()))
}

pub fn open_data_dir(app: &AppHandle) -> Result<String, String> {
    let dir = app_data_dir(app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    crate::blueprints::open_dir_in_os(&dir)?;
    Ok(dir.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "oga-data-{}-{}-{}",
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

    fn touch_file(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut f = fs::File::create(path).unwrap();
        f.write_all(b"x").unwrap();
    }

    #[test]
    fn resolve_defaults_to_locator_without_pointer() {
        let loc = tmp("loc-default");
        assert_eq!(resolve_data_dir(&loc), loc);
        assert!(!storage_chosen(&loc));
        let _ = fs::remove_dir_all(&loc);
    }

    #[test]
    fn msix_virtualized_path_detection() {
        let msix = PathBuf::from(
            r"C:\Users\user\AppData\Local\Packages\JamieFairweather.OpenGenStudio_wcqg2dr9399ny\LocalCache\Roaming\Open Gen Studio",
        );
        assert!(is_msix_virtualized_path(&msix));
        // Friendly Roaming string is not enough — only canonicalize (when the
        // folder exists under Packages) or an explicit Packages path counts.
        let normal = PathBuf::from(r"C:\Users\user\AppData\Roaming\Open Gen Studio");
        assert!(!is_msix_virtualized_path(&normal));
    }

    #[test]
    fn path_visible_strips_verbatim_prefix() {
        let dir = tmp("visible");
        let visible = path_visible_outside_msix(&dir);
        let s = visible.to_string_lossy();
        assert!(!s.starts_with(r"\\?\"), "{s}");
        assert!(visible.is_absolute());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_destination_none_is_preferred_not_locator() {
        let msix = PathBuf::from(
            r"C:\Users\user\AppData\Local\Packages\App_pubid\LocalCache\Roaming\Open Gen Studio",
        );
        let dest = set_data_dir_destination(&msix, None).unwrap();
        assert_eq!(dest, preferred_default_root(&msix));
        if std::env::var_os("USERPROFILE").is_some() {
            assert_ne!(dest, msix);
        }
        let custom = PathBuf::from(r"D:\Open Gen Studio");
        assert_eq!(
            set_data_dir_destination(&msix, Some(&custom)).unwrap(),
            custom
        );
        let rel = PathBuf::from("relative");
        assert!(set_data_dir_destination(&msix, Some(&rel)).is_err());
    }

    #[test]
    fn preferred_default_uses_profile_under_msix() {
        let msix = PathBuf::from(
            r"C:\Users\user\AppData\Local\Packages\App_pubid\LocalCache\Roaming\Open Gen Studio",
        );
        let preferred = preferred_default_root(&msix);
        if let Some(home) = std::env::var_os("USERPROFILE") {
            assert_eq!(preferred, PathBuf::from(home).join(APP_DATA_FOLDER));
        }
        let normal = tmp("not-msix");
        assert_eq!(preferred_default_root(&normal), normal);
        let _ = fs::remove_dir_all(&normal);
    }

    #[test]
    fn storage_not_chosen_for_db_only_locator() {
        let loc = tmp("db-only");
        touch_file(&loc.join("open-gen-studio.db"));
        assert!(!storage_chosen(&loc));
        let _ = fs::remove_dir_all(&loc);
    }

    #[test]
    fn storage_chosen_when_legacy_models_present() {
        let loc = tmp("legacy-models");
        fs::create_dir_all(loc.join("models")).unwrap();
        assert!(storage_chosen(&loc));
        let _ = fs::remove_dir_all(&loc);
    }

    #[test]
    fn resolve_reads_custom_pointer() {
        let loc = tmp("loc-custom");
        let custom = tmp("custom-root");
        write_pointer(&loc, Some(&custom)).unwrap();
        assert!(storage_chosen(&loc));
        assert_eq!(resolve_data_dir(&loc), custom);
        write_pointer(&loc, None).unwrap();
        assert_eq!(resolve_data_dir(&loc), loc);
        let _ = fs::remove_dir_all(&loc);
        let _ = fs::remove_dir_all(&custom);
    }

    fn msix_looking_locator(name: &str) -> (PathBuf, PathBuf) {
        let root = tmp(name);
        let loc = root
            .join("Packages")
            .join("App_pubid")
            .join("LocalCache")
            .join("Roaming")
            .join(APP_DATA_FOLDER);
        fs::create_dir_all(&loc).unwrap();
        (root, loc)
    }

    #[test]
    fn resolve_msix_empty_uses_preferred() {
        let (root, loc) = msix_looking_locator("msix-empty");
        let preferred = preferred_default_root(&loc);
        assert_ne!(preferred, loc);
        assert_eq!(resolve_data_dir(&loc), preferred);
        write_pointer(&loc, None).unwrap();
        assert_eq!(resolve_data_dir(&loc), preferred);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_msix_legacy_models_stay_on_locator() {
        let (root, loc) = msix_looking_locator("msix-legacy");
        fs::create_dir_all(loc.join("models")).unwrap();
        assert_eq!(resolve_data_dir(&loc), loc);
        write_pointer(&loc, None).unwrap();
        assert_eq!(resolve_data_dir(&loc), loc);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_msix_db_only_stays_on_locator_until_confirm() {
        let (root, loc) = msix_looking_locator("msix-db");
        touch_file(&loc.join("open-gen-studio.db"));
        assert!(!storage_chosen(&loc));
        assert_eq!(resolve_data_dir(&loc), loc);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn startup_refuses_missing_chosen_folder_without_creating_it() {
        let loc = tmp("startup-missing");
        let gone = tmp("startup-gone");
        write_pointer(&loc, Some(&gone)).unwrap();
        fs::remove_dir_all(&gone).unwrap();
        let err = startup_data_dir(&loc, &preferred_default_root(&loc)).unwrap_err();
        assert!(err.contains("can't find your library folder"), "{err}");
        assert!(err.contains(&gone.display().to_string()), "{err}");
        assert!(!gone.exists(), "must not create an empty library");
        let _ = fs::remove_dir_all(&loc);
    }

    #[test]
    fn startup_opens_present_or_unchosen_folder() {
        let loc = tmp("startup-ok");
        // First run (no pointer): the default is created later by `Db::open`.
        assert_eq!(
            startup_data_dir(&loc, &preferred_default_root(&loc)).unwrap(),
            loc
        );
        let custom = tmp("startup-custom");
        write_pointer(&loc, Some(&custom)).unwrap();
        assert_eq!(
            startup_data_dir(&loc, &preferred_default_root(&loc)).unwrap(),
            custom
        );
        write_pointer(&loc, None).unwrap();
        assert_eq!(
            startup_data_dir(&loc, &preferred_default_root(&loc)).unwrap(),
            loc
        );
        let _ = fs::remove_dir_all(&loc);
        let _ = fs::remove_dir_all(&custom);
    }

    #[test]
    fn startup_starts_fresh_when_the_default_library_was_deleted() {
        // Someone deleted `%LOCALAPPDATA%\Open Gen Studio` to start over; the pointer
        // still names it.
        let (base, loc, local) = roaming_and_local("startup-default-gone");
        let preferred = default_root_for(&loc, Some(&local));
        write_pointer(&loc, Some(&preferred)).unwrap();
        assert!(!preferred.exists());

        assert_eq!(startup_data_dir(&loc, &preferred).unwrap(), preferred);
        assert!(preferred.is_dir(), "the default library is created again");
        assert!(read_pointer(&loc).is_none(), "the stale pointer is gone");
        // So the first-run screens ask where to keep the library, as on a new install,
        // and the library still resolves to the default.
        assert!(!storage_chosen(&loc));
        assert_eq!(resolve_with(&loc, &preferred), preferred);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn startup_starts_fresh_when_the_pointer_writes_the_default_differently() {
        let (base, loc, local) = roaming_and_local("startup-default-spelling");
        let preferred = default_root_for(&loc, Some(&local));
        // A trailing separator (and, on Windows, other letter case) is the same folder.
        let mut written = preferred.to_string_lossy().into_owned();
        if cfg!(windows) {
            written = written.to_uppercase();
        }
        written.push(std::path::MAIN_SEPARATOR);
        write_pointer(&loc, Some(Path::new(&written))).unwrap();

        assert!(startup_data_dir(&loc, &preferred).is_ok());
        assert!(preferred.is_dir());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn startup_still_refuses_a_missing_chosen_folder_when_local_app_data_is_known() {
        // The USB-stick case: a folder the user picked is never recreated, even though
        // a default library folder exists elsewhere.
        let (base, loc, local) = roaming_and_local("startup-chosen-gone");
        let preferred = default_root_for(&loc, Some(&local));
        let stick = base.join("E").join("library");
        write_pointer(&loc, Some(&stick)).unwrap();

        let err = startup_data_dir(&loc, &preferred).unwrap_err();
        assert!(err.contains("can't find your library folder"), "{err}");
        assert!(!stick.exists(), "must not create an empty library");
        assert!(!preferred.exists());
        assert!(
            read_pointer(&loc).is_some(),
            "the pointer is kept for Retry"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn same_folder_ignores_spelling_but_not_location() {
        let a = std::env::temp_dir().join("ogs-same").join("Library");
        let mut trailing = a.to_string_lossy().into_owned();
        trailing.push(std::path::MAIN_SEPARATOR);
        assert!(same_folder(&a, Path::new(&trailing)));
        assert!(!same_folder(&a, &a.with_file_name("Other")));
        assert!(!same_folder(&a, a.parent().unwrap()));
        #[cfg(windows)]
        {
            assert!(same_folder(
                Path::new(r"C:\Users\x\AppData\Local\Open Gen Studio"),
                Path::new(r"\\?\c:\users\X\AppData\Local\open gen studio\"),
            ));
            assert!(same_folder(
                Path::new(r"C:\Users\x\AppData\Local\Open Gen Studio"),
                Path::new("C:/Users/x/AppData/Local/Open Gen Studio"),
            ));
        }
    }

    #[test]
    fn use_default_recovers_from_missing_folder() {
        let loc = tmp("recover-default");
        let gone = tmp("recover-gone");
        write_pointer(&loc, Some(&gone)).unwrap();
        fs::remove_dir_all(&gone).unwrap();
        assert!(startup_data_dir(&loc, &preferred_default_root(&loc)).is_err());
        let dir = use_default_data_dir(&loc).unwrap();
        assert_eq!(dir, preferred_default_root(&loc));
        assert_eq!(
            startup_data_dir(&loc, &preferred_default_root(&loc)).unwrap(),
            dir
        );
        assert!(storage_chosen(&loc));
        assert!(!gone.exists());
        let _ = fs::remove_dir_all(&loc);
    }

    #[test]
    fn use_existing_points_at_picked_folder() {
        let loc = tmp("recover-pick");
        let gone = tmp("recover-pick-gone");
        let moved = tmp("recover-pick-new");
        write_pointer(&loc, Some(&gone)).unwrap();
        fs::remove_dir_all(&gone).unwrap();
        assert_eq!(use_existing_data_dir(&loc, &moved).unwrap(), moved);
        assert_eq!(
            startup_data_dir(&loc, &preferred_default_root(&loc)).unwrap(),
            moved
        );
        assert!(use_existing_data_dir(&loc, &gone).is_err());
        assert!(use_existing_data_dir(&loc, Path::new("relative")).is_err());
        let _ = fs::remove_dir_all(&loc);
        let _ = fs::remove_dir_all(&moved);
    }

    /// The drive (or `/`) the temp folder lives on.
    fn temp_drive_root() -> PathBuf {
        std::env::temp_dir()
            .ancestors()
            .last()
            .expect("temp dir has a root")
            .to_path_buf()
    }

    #[test]
    fn drive_roots_are_refused_as_the_library_folder() {
        let loc = tmp("drive-root");
        let root = temp_drive_root();
        let err = set_data_dir_destination(&loc, Some(&root)).unwrap_err();
        assert!(err.contains("whole drive"), "{err}");
        assert!(use_existing_data_dir(&loc, &root)
            .unwrap_err()
            .contains("whole drive"));
        // Nothing was pointed at the drive.
        assert!(read_pointer(&loc).is_none());

        // A folder on the drive is fine.
        let folder = root.join(APP_DATA_FOLDER);
        assert_eq!(
            set_data_dir_destination(&loc, Some(&folder)).unwrap(),
            folder
        );
        let _ = fs::remove_dir_all(&loc);
    }

    #[test]
    fn drive_root_detection() {
        let root = temp_drive_root();
        assert!(is_drive_root(&root));
        // `C:\.` / `/.` (and a `..` that climbs back to the root, once resolved).
        assert!(is_drive_root(&root.join(".")));
        let temp = std::env::temp_dir();
        let ancestors: Vec<&Path> = temp.ancestors().collect();
        let first = ancestors[ancestors.len() - 2].to_path_buf();
        assert!(is_drive_root(&first.join("..")));
        assert!(!is_drive_root(&first));
        assert!(!is_drive_root(&std::env::temp_dir()));
        #[cfg(windows)]
        {
            assert!(is_drive_root(Path::new(r"\\?\C:\")));
            assert!(is_drive_root(Path::new(r"Z:\")));
            assert!(is_drive_root(Path::new(r"\\nas\share\")));
            assert!(!is_drive_root(Path::new(r"Z:\Open Gen Studio")));
            assert!(!is_drive_root(Path::new(r"\\nas\share\library")));
        }
    }

    /// A `{base}/Roaming/Open Gen Studio` locator and a `{base}/Local` folder.
    fn roaming_and_local(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let base = tmp(name);
        let loc = base.join("Roaming").join(APP_DATA_FOLDER);
        let local = base.join("Local");
        fs::create_dir_all(&loc).unwrap();
        fs::create_dir_all(&local).unwrap();
        (base, loc, local)
    }

    #[test]
    fn new_installs_default_the_library_to_local_app_data() {
        // GAPCLASS-6: models and runtimes must not live in the roaming profile.
        let (base, loc, local) = roaming_and_local("local-default");
        let preferred = default_root_for(&loc, Some(&local));
        assert_eq!(preferred, local.join(APP_DATA_FOLDER));
        assert_eq!(resolve_with(&loc, &preferred), preferred);
        assert!(!storage_chosen(&loc));

        // Confirming the default names it in the pointer: `null` means the locator.
        point_with(&loc, &preferred, &preferred).unwrap();
        let saved = read_pointer(&loc).unwrap().path.unwrap();
        assert_eq!(PathBuf::from(saved), preferred);
        assert!(storage_chosen(&loc));
        // The pointer stays in Roaming; nothing else is written there.
        assert!(!dir_has_migrate_payload(&loc));
        assert_eq!(
            resolve_with(&loc, &default_root_for(&loc, Some(&local))),
            preferred
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn existing_roaming_libraries_keep_their_folder() {
        let (base, loc, local) = roaming_and_local("roaming-kept");
        fs::create_dir_all(loc.join("models")).unwrap();
        touch_file(&loc.join("open-gen-studio.db"));
        // Their default is still the old folder, so it is not "custom" and nothing moves.
        let preferred = default_root_for(&loc, Some(&local));
        assert_eq!(preferred, loc);
        assert_eq!(resolve_with(&loc, &preferred), loc);
        write_pointer(&loc, None).unwrap();
        assert_eq!(resolve_with(&loc, &preferred), loc);
        point_with(&loc, &loc, &preferred).unwrap();
        assert_eq!(read_pointer(&loc).unwrap().path, None);
        assert!(!local.join(APP_DATA_FOLDER).exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_users_own_folders_are_never_library_entries_to_delete() {
        let base = tmp("user-folders");
        let home = base.join("me");
        let downloads = home.join("Downloads");
        fs::create_dir_all(&downloads).unwrap();
        let folders = vec![home.clone(), downloads.clone()];
        // A library picked as the home folder: its `downloads` entry is the user's.
        assert!(holds_any(&home.join("downloads"), &folders));
        assert!(holds_any(&home, &folders));
        assert!(holds_any(&base, &folders));
        assert!(!holds_any(&home.join("models"), &folders));
        assert!(!holds_any(
            &home.join("AppData").join(APP_DATA_FOLDER),
            &folders
        ));
        // The temp folder (inside the real home) holds none of the user's folders.
        assert!(!holds_kept_folder(&base.join("models")));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn only_a_folder_of_its_own_can_be_the_library() {
        let base = tmp("library-folder");
        let home = base.join("me");
        let downloads = home.join("Downloads");
        fs::create_dir_all(&downloads).unwrap();
        touch_file(&home.join("notes.txt"));
        let folders = vec![home.clone(), downloads.clone()];

        // Missing, empty, or holding nothing but a library (and what the app and the OS
        // keep beside it): fine.
        assert_eq!(library_folder_problem(&base.join("new"), &folders), None);
        let empty = base.join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert_eq!(library_folder_problem(&empty, &folders), None);
        let library = base.join("library");
        fs::create_dir_all(library.join("models")).unwrap();
        for name in [
            "open-gen-studio.db",
            "open-gen-studio.db-journal",
            "remote-size-cache.json.tmp",
            POINTER_FILE,
            leftovers::LEFTOVERS_FILE,
            "desktop.ini",
        ] {
            touch_file(&library.join(name));
        }
        assert_eq!(library_folder_problem(&library, &folders), None);

        // The home folder, a folder holding it, and one of the user's own folders.
        for folder in [&home, &base, &downloads] {
            let err = library_folder_problem(folder, &folders).unwrap();
            assert!(err.contains("holds your own files"), "{err}");
            let suggestion = folder.join(APP_DATA_FOLDER).display().to_string();
            assert!(err.contains(&suggestion), "{err}");
        }

        // Any other folder with unrelated files: refused, naming a few of them.
        let stuff = base.join("stuff");
        for name in ["a.jpg", "b.txt", "c", "d.png"] {
            touch_file(&stuff.join(name));
        }
        fs::create_dir_all(stuff.join("models")).unwrap();
        let err = library_folder_problem(&stuff, &folders).unwrap();
        assert!(
            err.contains("already has other files in it (a.jpg, b.txt, c, …)"),
            "{err}"
        );
        assert!(
            err.contains(&stuff.join(APP_DATA_FOLDER).display().to_string()),
            "{err}"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn folders_with_other_files_are_never_pointed_at() {
        let loc = tmp("other-files-loc");
        let stuff = tmp("other-files");
        touch_file(&stuff.join("holiday.jpg"));
        let err = set_data_dir_destination(&loc, Some(&stuff)).unwrap_err();
        assert!(err.contains("holiday.jpg"), "{err}");
        let err = use_existing_data_dir(&loc, &stuff).unwrap_err();
        assert!(err.contains("Pick an empty folder"), "{err}");
        assert!(read_pointer(&loc).is_none());

        // Its suggested subfolder is fine.
        let sub = stuff.join(APP_DATA_FOLDER);
        assert_eq!(set_data_dir_destination(&loc, Some(&sub)).unwrap(), sub);
        let _ = fs::remove_dir_all(&loc);
        let _ = fs::remove_dir_all(&stuff);
    }

    #[test]
    fn the_shipped_catalogs_never_share_a_library_name() {
        // The default library is the install folder: a bundled folder named like a library
        // entry would be deleted by "Remove all app data" and moved by a data-folder move.
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let resources = conf["bundle"]["resources"].as_object().unwrap();
        assert!(!resources.is_empty());
        for target in resources.values() {
            let target = Path::new(target.as_str().unwrap());
            let top = target.components().next().unwrap().as_os_str();
            let top = top.to_str().unwrap();
            assert!(
                !is_library_name(top),
                "{} is a library name",
                target.display()
            );
        }
        assert!(!is_library_name(official_catalogs::RESOURCE_FOLDER));
    }

    #[test]
    fn the_apps_own_folders_are_kept() {
        let exe_dir = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        let app = app_folders();
        assert!(app.contains(&exe_dir));
        for catalog in official_catalogs::Catalog::ALL {
            assert!(app.contains(&catalog.bundled_dir(&exe_dir)), "{catalog:?}");
        }
        // A library entry holding the app's folder is never one of its entries.
        let parent = exe_dir.parent().unwrap();
        let name = exe_dir.file_name().unwrap().to_str().unwrap();
        assert_eq!(library_entry(parent, name), None);
        assert!(holds_kept_folder(&exe_dir));
    }

    #[test]
    fn library_entries_are_never_the_users_own_folders() {
        let lib = tmp("entries");
        assert_eq!(library_entry(&lib, "models"), Some(lib.join("models")));
        assert_eq!(
            library_entry(&lib, "downloads"),
            Some(lib.join("downloads"))
        );
        // A library an older version left in the home folder: its `downloads` entry is the
        // user's Downloads, which a move, the Storage count and clean-ups must skip. Only
        // paths are compared; nothing in the home folder is read.
        if let Some(home) = dirs::home_dir() {
            assert_eq!(library_entry(&home, "models"), Some(home.join("models")));
            if dirs::download_dir().is_some_and(|d| d == home.join("Downloads")) {
                assert_eq!(library_entry(&home, "Downloads"), None);
                // Windows names ignore case: the library's `downloads` is that folder.
                #[cfg(windows)]
                assert_eq!(library_entry(&home, "downloads"), None);
            }
        }
        let _ = fs::remove_dir_all(&lib);
    }

    #[test]
    fn default_root_is_the_locator_without_a_local_folder() {
        let (base, loc, _) = roaming_and_local("no-local");
        assert_eq!(default_root_for(&loc, None), loc);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn pointer_write_replaces_atomically() {
        let loc = tmp("pointer-atomic");
        let first = tmp("pointer-first");
        let second = tmp("pointer-second");
        write_pointer(&loc, Some(&first)).unwrap();
        write_pointer(&loc, Some(&second)).unwrap();
        assert_eq!(resolve_data_dir(&loc), second);
        assert!(
            !loc.join(format!("{POINTER_FILE}.tmp")).exists(),
            "temp file must not linger"
        );
        // A stale temp file from a crash is simply overwritten.
        fs::write(loc.join(format!("{POINTER_FILE}.tmp")), b"{").unwrap();
        write_pointer(&loc, Some(&first)).unwrap();
        assert_eq!(resolve_data_dir(&loc), first);
        let _ = fs::remove_dir_all(&loc);
        let _ = fs::remove_dir_all(&first);
        let _ = fs::remove_dir_all(&second);
    }
}
