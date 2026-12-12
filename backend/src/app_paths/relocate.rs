//! Move the library (data root) to another folder without ever leaving it split.
//!
//! Order: check the destination, move every entry into it (a rename on the same
//! drive, a copy when the rename says "different drive"), verify the copies, let the
//! caller switch the pointer, and only then delete the old copies. Any failure before
//! the switch puts everything back: renamed folders are renamed back, copies (even
//! half-written ones) and the new folder are removed, and the old library is left as
//! it was.

use super::{
    kept_folders, library_entry_keeping, paths_equal, DataDirProgress, DataDirStage, MIGRATE_NAMES,
};
use crate::blueprints::format_bytes;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Files at least this big are flushed to disk before the old copy can be deleted.
/// Flushing every small file (a ComfyUI runtime has tens of thousands) would make
/// the move take many times longer.
const SYNC_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Copy buffer size; also how often byte progress ticks.
const COPY_CHUNK: usize = 4 * 1024 * 1024;

/// Filesystem calls a move makes, swappable so tests can make them fail.
pub(super) trait MoveFs {
    /// Rename `from` to `to` (same drive only).
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    /// Copy one file, calling `on_bytes` as bytes land.
    fn copy_file(&self, from: &Path, to: &Path, on_bytes: &mut dyn FnMut(u64)) -> io::Result<()> {
        copy_file_with_progress(from, to, on_bytes)
    }
}

/// The real filesystem.
pub(super) struct RealFs;

impl MoveFs for RealFs {}

/// One top-level library entry (`models`, the DB file, …) to move.
#[derive(Debug)]
struct Entry {
    name: &'static str,
    is_dir: bool,
    bytes: u64,
}

/// A checked move: the destination passed every check and these entries go.
#[derive(Debug)]
pub(super) struct MovePlan {
    from: PathBuf,
    to: PathBuf,
    entries: Vec<Entry>,
    total_bytes: u64,
}

/// What a finished move did.
#[derive(Debug, Default)]
pub(super) struct MoveReport {
    /// True when any library files were moved.
    pub migrated: bool,
    /// Old copies that could not be deleted after the switch (the library itself is
    /// safe in the new folder; these only take up space).
    pub leftovers: Vec<String>,
}

/// What happened to an entry so far, so a failure can undo it.
enum Done {
    /// Renamed on the same drive; undo renames it back.
    Renamed { src: PathBuf, dest: PathBuf },
    /// Copied (maybe only partly); undo deletes the copy, the source is untouched.
    Copied { src: PathBuf, dest: PathBuf },
}

/// Check that `to` can take the library in `from` and list what to move.
///
/// Refuses, with a message meant for the user: a folder inside the current library,
/// a folder that already holds a library, a OneDrive folder, a FAT32 drive, and a
/// drive without enough free space.
pub(super) fn plan_move(from: &Path, to: &Path) -> Result<MovePlan, String> {
    plan_move_keeping(from, to, &kept_folders())
}

/// [`plan_move`] that leaves behind any entry that is, or holds, one of `kept`: the user's
/// own folders and the app's install folders never move, whatever the library holds.
fn plan_move_keeping(from: &Path, to: &Path, kept: &[PathBuf]) -> Result<MovePlan, String> {
    if !to.is_absolute() {
        return Err("Data directory must be an absolute path".into());
    }
    if !paths_equal(from, to) && is_inside(to, from) {
        return Err(format!(
            "That folder is inside your current library. Pick a folder outside {}.",
            from.display()
        ));
    }
    if let Some(problem) = onedrive_problem(to, &onedrive_roots()) {
        return Err(problem);
    }
    if super::dir_has_migrate_payload(to) {
        return Err(format!(
            "{} already has an Open Gen Studio library in it. Pick an empty folder.",
            to.display()
        ));
    }

    let mut entries = Vec::new();
    for &name in MIGRATE_NAMES {
        // Never the user's own folders (a home-folder library's `downloads`), nor the
        // app's install folders.
        let Some(path) = library_entry_keeping(from, name, kept) else {
            continue;
        };
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let bytes = tree_size(&path)
            .map_err(|e| format!("Couldn't read {} to work out its size: {e}", path.display()))?;
        entries.push(Entry {
            name,
            is_dir: meta.is_dir(),
            bytes,
        });
    }
    let total_bytes = entries.iter().map(|e| e.bytes).sum();
    let plan = MovePlan {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        entries,
        total_bytes,
    };
    check_drive(&plan)?;
    Ok(plan)
}

/// Move the library as planned. `commit` runs once every entry is in place and
/// verified (switch the pointer); if it fails, the move is
/// undone like any other failure. Old copies are deleted only after `commit`.
pub(super) fn run_move(
    plan: &MovePlan,
    mover: &dyn MoveFs,
    progress: &mut dyn FnMut(DataDirProgress),
    commit: &mut dyn FnMut(&Path) -> Result<(), String>,
) -> Result<MoveReport, String> {
    let to_existed = plan.to.exists();
    fs::create_dir_all(&plan.to)
        .map_err(|e| format!("Couldn't create {}: {e}", plan.to.display()))?;

    let mut journal: Vec<Done> = Vec::new();
    let outcome = transfer(plan, mover, progress, &mut journal)
        .and_then(|()| {
            progress(tick(
                DataDirStage::Verifying,
                "Checking the copied files…",
                plan.total_bytes,
                plan.total_bytes,
            ));
            verify(&journal)
        })
        .and_then(|()| {
            progress(tick(
                DataDirStage::Switching,
                "Switching to the new folder…",
                plan.total_bytes,
                plan.total_bytes,
            ));
            commit(&plan.to)
        });

    if let Err(err) = outcome {
        let problems = roll_back(&plan.to, to_existed, &journal);
        return Err(failure_message(&err, &plan.from, &plan.to, &problems));
    }

    let mut report = MoveReport {
        migrated: !journal.is_empty(),
        leftovers: Vec::new(),
    };
    let copied: Vec<&PathBuf> = journal
        .iter()
        .filter_map(|d| match d {
            Done::Copied { src, .. } => Some(src),
            Done::Renamed { .. } => None,
        })
        .collect();
    if !copied.is_empty() {
        progress(tick(
            DataDirStage::Cleaning,
            "Removing the old copy…",
            plan.total_bytes,
            plan.total_bytes,
        ));
    }
    for src in copied {
        if let Err(e) = remove_path(src) {
            log::warn!("data move: couldn't delete old {}: {e}", src.display());
            report.leftovers.push(src.display().to_string());
        }
    }
    Ok(report)
}

fn tick(stage: DataDirStage, message: &str, current: u64, total: u64) -> DataDirProgress {
    DataDirProgress {
        stage,
        message: message.into(),
        current,
        total,
    }
}

/// Rename or copy every entry, recording each step in `journal` before it starts.
fn transfer(
    plan: &MovePlan,
    mover: &dyn MoveFs,
    progress: &mut dyn FnMut(DataDirProgress),
    journal: &mut Vec<Done>,
) -> Result<(), String> {
    let total = plan.total_bytes;
    let mut done_bytes = 0u64;
    for entry in &plan.entries {
        let src = plan.from.join(entry.name);
        let dest = plan.to.join(entry.name);
        // Files (the database, small caches) are always copied, so the old library's
        // database stays exactly as it was until the switch.
        if entry.is_dir {
            progress(tick(
                DataDirStage::Copying,
                &format!("Moving {}…", entry.name),
                done_bytes,
                total,
            ));
            match mover.rename(&src, &dest) {
                Ok(()) => {
                    journal.push(Done::Renamed { src, dest });
                    done_bytes += entry.bytes;
                    continue;
                }
                Err(e) if is_cross_device(&e) => {}
                Err(e) => {
                    return Err(format!(
                        "Couldn't move {} to the new folder: {e}",
                        src.display()
                    ));
                }
            }
        }
        journal.push(Done::Copied {
            src: src.clone(),
            dest: dest.clone(),
        });
        let message = format!("Copying {}…", entry.name);
        progress(tick(DataDirStage::Copying, &message, done_bytes, total));
        let mut on_bytes = |n: u64| {
            done_bytes += n;
            progress(tick(
                DataDirStage::Copying,
                &message,
                done_bytes.min(total),
                total,
            ));
        };
        copy_tree(mover, &src, &dest, &mut on_bytes)?;
        if !entry.is_dir {
            // Top-level files include the database, whose old copy is deleted right
            // after the switch: make sure the new one is on disk, whatever its size.
            flush_to_disk(&dest)
                .map_err(|e| format!("Couldn't save {} to disk: {e}", dest.display()))?;
        }
    }
    progress(tick(
        DataDirStage::Copying,
        "Everything is in the new folder.",
        total,
        total,
    ));
    Ok(())
}

/// Copy a file or folder (following links, so a junctioned runtime arrives as files).
fn copy_tree(
    mover: &dyn MoveFs,
    src: &Path,
    dest: &Path,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), String> {
    let meta = fs::metadata(src).map_err(|e| format!("Couldn't read {}: {e}", src.display()))?;
    if meta.is_dir() {
        fs::create_dir_all(dest).map_err(|e| format!("Couldn't create {}: {e}", dest.display()))?;
        let entries =
            fs::read_dir(src).map_err(|e| format!("Couldn't read {}: {e}", src.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("Couldn't read {}: {e}", src.display()))?;
            copy_tree(
                mover,
                &entry.path(),
                &dest.join(entry.file_name()),
                on_bytes,
            )?;
        }
        Ok(())
    } else {
        mover
            .copy_file(src, dest, on_bytes)
            .map_err(|e| format!("Couldn't copy {}: {e}", src.display()))
    }
}

/// Chunked copy that reports bytes as they land; big files are flushed to disk.
/// Keeps the file's modified time, like `fs::copy` does, so gallery images and
/// models don't all look new after a move.
fn copy_file_with_progress(
    from: &Path,
    to: &Path,
    on_bytes: &mut dyn FnMut(u64),
) -> io::Result<()> {
    let mut src = fs::File::open(from)?;
    let mut dest = fs::File::create(to)?;
    let mut buf = vec![0u8; COPY_CHUNK];
    let mut written = 0u64;
    loop {
        let n = src.read(&mut buf)?;
        if n == 0 {
            break;
        }
        dest.write_all(&buf[..n])?;
        written += n as u64;
        on_bytes(n as u64);
    }
    if written >= SYNC_FILE_BYTES {
        dest.sync_all()?;
    }
    if let Ok(modified) = src.metadata().and_then(|m| m.modified()) {
        // Best effort: a filesystem that can't store it still has the file.
        let _ = dest.set_modified(modified);
    }
    Ok(())
}

/// Flush one copied file to disk (needs a writable handle on Windows).
fn flush_to_disk(path: &Path) -> io::Result<()> {
    fs::OpenOptions::new().write(true).open(path)?.sync_all()
}

/// Every entry must be in the new folder: renamed ones gone from the old place,
/// copied ones present file for file with the same sizes.
fn verify(journal: &[Done]) -> Result<(), String> {
    for done in journal {
        match done {
            Done::Renamed { src, dest } => {
                if !dest.exists() || src.exists() {
                    return Err(format!(
                        "{} didn't arrive in the new folder.",
                        dest.display()
                    ));
                }
            }
            Done::Copied { src, dest } => verify_copy(src, dest)?,
        }
    }
    Ok(())
}

fn verify_copy(src: &Path, dest: &Path) -> Result<(), String> {
    let src_meta =
        fs::metadata(src).map_err(|e| format!("Couldn't read {}: {e}", src.display()))?;
    let mismatch = || format!("{} didn't copy completely.", dest.display());
    let dest_meta = fs::metadata(dest).map_err(|_| mismatch())?;
    if src_meta.is_dir() {
        if !dest_meta.is_dir() {
            return Err(mismatch());
        }
        let entries =
            fs::read_dir(src).map_err(|e| format!("Couldn't read {}: {e}", src.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("Couldn't read {}: {e}", src.display()))?;
            verify_copy(&entry.path(), &dest.join(entry.file_name()))?;
        }
        Ok(())
    } else if dest_meta.is_file() && dest_meta.len() == src_meta.len() {
        Ok(())
    } else {
        Err(mismatch())
    }
}

/// Undo `journal` newest first. Returns what could not be undone.
fn roll_back(to: &Path, to_existed: bool, journal: &[Done]) -> Vec<String> {
    let mut problems = Vec::new();
    // Folders holding the user's only copy (couldn't be renamed back): never delete.
    let mut stuck: Vec<&Path> = Vec::new();
    for done in journal.iter().rev() {
        match done {
            Done::Renamed { src, dest } => {
                if let Err(e) = fs::rename(dest, src) {
                    log::error!("data move rollback: rename {} back: {e}", dest.display());
                    problems.push(format!(
                        "{} couldn't be moved back to {} ({e})",
                        dest.display(),
                        src.display()
                    ));
                    stuck.push(dest);
                }
            }
            Done::Copied { dest, .. } => {
                if let Err(e) = remove_path(dest) {
                    log::warn!("data move rollback: delete copy {}: {e}", dest.display());
                }
            }
        }
    }
    // `plan_move` checked that `to` held none of these, so any still there are ours
    // (e.g. a `-wal` file SQLite left beside the copied DB); leaving them would make a retry
    // see "already has a library".
    for name in MIGRATE_NAMES {
        let path = to.join(name);
        if !stuck.contains(&path.as_path()) {
            let _ = remove_path(&path);
        }
    }
    if !to_existed {
        // Only empty: never delete anything that wasn't ours.
        let _ = fs::remove_dir(to);
    }
    problems
}

fn failure_message(err: &str, from: &Path, to: &Path, problems: &[String]) -> String {
    if problems.is_empty() {
        return format!(
            "{err}\n\nNothing was moved. Your library is still in {}.",
            from.display()
        );
    }
    format!(
        "{err}\n\nThe move was undone, but some folders couldn't be put back:\n{}\n\n\
         Move them back into {} by hand before using Open Gen Studio. \
         Nothing has been deleted; they are in {}.",
        problems.join("\n"),
        from.display(),
        to.display()
    )
}

/// Delete a file or folder. A link is removed as a link; its target is left alone.
pub(crate) fn remove_path(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path).or_else(|_| fs::remove_dir(path)),
    }
}

/// Bytes under `path`, following links the same way the copy does.
fn tree_size(path: &Path) -> io::Result<u64> {
    let meta = fs::metadata(path)?;
    if !meta.is_dir() {
        return Ok(meta.len());
    }
    let mut total = 0;
    for entry in fs::read_dir(path)? {
        total += tree_size(&entry?.path())?;
    }
    Ok(total)
}

/// True when a rename failed only because `from` and `to` are on different drives.
fn is_cross_device(e: &io::Error) -> bool {
    if e.kind() == io::ErrorKind::CrossesDevices {
        return true;
    }
    // ERROR_NOT_SAME_DEVICE on Windows, EXDEV elsewhere.
    let code = if cfg!(windows) { 17 } else { 18 };
    e.raw_os_error() == Some(code)
}

/// `path` with its deepest existing ancestor resolved (links, `..`, letter case), so
/// a folder that doesn't exist yet still compares against real paths.
fn normalized(path: &Path) -> PathBuf {
    let mut existing = path;
    let mut rest = Vec::new();
    loop {
        if let Ok(mut real) = fs::canonicalize(existing) {
            for part in rest.iter().rev() {
                real.push(part);
            }
            return real;
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// True when `child` is `parent` or somewhere below it.
pub(crate) fn is_inside(child: &Path, parent: &Path) -> bool {
    normalized(child).starts_with(normalized(parent))
}

/// OneDrive folders from the environment (personal and work accounts).
fn onedrive_roots() -> Vec<PathBuf> {
    ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
        .iter()
        .filter_map(std::env::var_os)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Refuse folders OneDrive syncs: it would upload gigabytes of models and can lock
/// or offload files while ComfyUI uses them.
fn onedrive_problem(to: &Path, roots: &[PathBuf]) -> Option<String> {
    roots.iter().any(|root| is_inside(to, root)).then(|| {
        "That folder is synced by OneDrive, which would upload gigabytes of models and \
         can lock files while ComfyUI uses them. Pick a folder outside OneDrive."
            .to_string()
    })
}

/// Refuse drives that can't hold big model files.
fn filesystem_problem(fs_name: &str) -> Option<String> {
    let fat = fs_name.eq_ignore_ascii_case("FAT32") || fs_name.eq_ignore_ascii_case("FAT");
    fat.then(|| {
        "That drive is formatted as FAT32, which can't hold files over 4 GB (most models \
         are bigger). Pick a drive formatted as NTFS or exFAT."
            .to_string()
    })
}

/// Refuse when the copy can't fit.
fn space_problem(needed: u64, free: u64) -> Option<String> {
    (needed > free).then(|| {
        format!(
            "There isn't enough free space on that drive. Your library needs {} and only {} is free.",
            format_bytes(needed),
            format_bytes(free)
        )
    })
}

/// FAT32 and free-space checks. Space only matters when the move will copy, i.e.
/// when the destination is on another drive.
fn check_drive(plan: &MovePlan) -> Result<(), String> {
    let Some(dest) = volume::info(&plan.to) else {
        return Ok(());
    };
    if let Some(problem) = dest.fs_name.as_deref().and_then(filesystem_problem) {
        return Err(problem);
    }
    let same_drive = matches!(
        (volume::info(&plan.from), dest.id),
        (Some(src), Some(id)) if src.id == Some(id)
    );
    if !same_drive {
        if let Some(problem) = dest
            .free
            .and_then(|free| space_problem(plan.total_bytes, free))
        {
            return Err(problem);
        }
    }
    Ok(())
}

/// Free space on the drive a path is on, as far as the OS can say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DriveSpace {
    /// Same value for two paths on the same drive.
    pub id: Option<u64>,
    /// Bytes this user may still write.
    pub free: Option<u64>,
    /// Size of the whole drive.
    pub total: Option<u64>,
}

/// [`DriveSpace`] for the drive holding `path`, or its nearest folder that exists (so it works
/// for a folder about to be made). Every field is `None` when the OS can't say.
pub(crate) fn drive_space(path: &Path) -> DriveSpace {
    volume::info(path)
        .map(|v| DriveSpace {
            id: v.id,
            free: v.free,
            total: v.total,
        })
        .unwrap_or_default()
}

/// One write that is about to happen: `bytes` landing on `drive`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SpaceNeed {
    /// The drive the bytes land on.
    pub drive: DriveSpace,
    /// How many bytes land there.
    pub bytes: u64,
}

/// The first drive that can't hold what lands on it, as `(needed, free)`. Needs on one drive
/// add up; a drive the OS can't measure is not checked.
pub(crate) fn space_shortfall(needs: &[SpaceNeed]) -> Option<(u64, u64)> {
    let mut drives: Vec<(DriveSpace, u64)> = Vec::new();
    for need in needs {
        match drives
            .iter_mut()
            .find(|(drive, _)| drive.id.is_some() && drive.id == need.drive.id)
        {
            Some((_, total)) => *total += need.bytes,
            None => drives.push((need.drive, need.bytes)),
        }
    }
    drives.into_iter().find_map(|(drive, total)| {
        drive
            .free
            .filter(|&free| total > free)
            .map(|free| (total, free))
    })
}

/// What we can learn about the drive a path is on.
mod volume {
    use std::path::Path;

    /// Drive facts; each is `None` when the OS can't say.
    pub(super) struct VolumeInfo {
        /// Same value for two paths on the same drive.
        pub id: Option<u64>,
        /// Filesystem name, e.g. `NTFS`, `exFAT`, `FAT32`.
        pub fs_name: Option<String>,
        /// Bytes this user may still write.
        pub free: Option<u64>,
        /// Size of the whole drive.
        pub total: Option<u64>,
    }

    /// The nearest folder at or above `path` that exists.
    fn existing_ancestor(path: &Path) -> Option<&Path> {
        path.ancestors().find(|p| p.is_dir())
    }

    #[cfg(windows)]
    pub(super) fn info(path: &Path) -> Option<VolumeInfo> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetDiskFreeSpaceExW, GetVolumeInformationW, GetVolumePathNameW,
        };

        let dir = existing_ancestor(path)?;
        let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut root = [0u16; 1024];
        // SAFETY: `wide` is NUL-terminated and outlives the call; `root` is a valid buffer.
        unsafe { GetVolumePathNameW(PCWSTR(wide.as_ptr()), &mut root) }.ok()?;

        let mut serial = 0u32;
        let mut fs_buf = [0u16; 64];
        // SAFETY: `root` was NUL-terminated by the call above; buffers are valid.
        let vol_ok = unsafe {
            GetVolumeInformationW(
                PCWSTR(root.as_ptr()),
                None,
                Some(&mut serial),
                None,
                None,
                Some(&mut fs_buf),
            )
        }
        .is_ok();
        let fs_name = vol_ok.then(|| {
            let len = fs_buf.iter().position(|&c| c == 0).unwrap_or(fs_buf.len());
            String::from_utf16_lossy(&fs_buf[..len])
        });

        let mut free = 0u64;
        let mut total = 0u64;
        // SAFETY: `wide` is NUL-terminated; `free` and `total` are valid out pointers.
        let space_ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(wide.as_ptr()),
                Some(&mut free),
                Some(&mut total),
                None,
            )
        }
        .is_ok();

        Some(VolumeInfo {
            id: vol_ok.then_some(serial as u64),
            fs_name,
            free: space_ok.then_some(free),
            total: space_ok.then_some(total),
        })
    }

    #[cfg(unix)]
    pub(super) fn info(path: &Path) -> Option<VolumeInfo> {
        use std::os::unix::fs::MetadataExt;
        let dir = existing_ancestor(path)?;
        let meta = std::fs::metadata(dir).ok()?;
        Some(VolumeInfo {
            id: Some(meta.dev()),
            fs_name: None,
            free: None,
            total: None,
        })
    }

    #[cfg(not(any(windows, unix)))]
    pub(super) fn info(_path: &Path) -> Option<VolumeInfo> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "ogs-move-{}-{}-{}",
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

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// A small library: DB, a cache file, two model files and a nested runtime file.
    fn library(name: &str) -> PathBuf {
        let from = tmp(name);
        write(&from.join("open-gen-studio.db"), b"db");
        write(&from.join("remote-size-cache.json"), b"{}");
        write(&from.join("models").join("a.safetensors"), &[1u8; 1000]);
        write(&from.join("models").join("b.safetensors"), &[2u8; 2000]);
        write(
            &from.join("runtimes").join("comfy").join("main.py"),
            b"print()",
        );
        from
    }

    fn assert_library_intact(from: &Path) {
        assert_eq!(fs::read(from.join("open-gen-studio.db")).unwrap(), b"db");
        assert_eq!(
            fs::read(from.join("remote-size-cache.json")).unwrap(),
            b"{}"
        );
        assert_eq!(
            fs::read(from.join("models").join("a.safetensors"))
                .unwrap()
                .len(),
            1000
        );
        assert_eq!(
            fs::read(from.join("models").join("b.safetensors"))
                .unwrap()
                .len(),
            2000
        );
        assert!(from
            .join("runtimes")
            .join("comfy")
            .join("main.py")
            .is_file());
    }

    fn cross_device() -> io::Error {
        io::Error::from(io::ErrorKind::CrossesDevices)
    }

    /// Renames report "different drive", so everything is copied; the `fail_on`th
    /// file copy (1-based) writes half the file and then fails.
    struct OtherDrive {
        fail_on: Option<usize>,
        copies: Cell<usize>,
    }

    impl OtherDrive {
        fn new(fail_on: Option<usize>) -> Self {
            Self {
                fail_on,
                copies: Cell::new(0),
            }
        }
    }

    impl MoveFs for OtherDrive {
        fn rename(&self, _from: &Path, _to: &Path) -> io::Result<()> {
            Err(cross_device())
        }

        fn copy_file(
            &self,
            from: &Path,
            to: &Path,
            on_bytes: &mut dyn FnMut(u64),
        ) -> io::Result<()> {
            let n = self.copies.get() + 1;
            self.copies.set(n);
            if self.fail_on == Some(n) {
                let data = fs::read(from)?;
                fs::write(to, &data[..data.len() / 2])?;
                return Err(io::Error::other("disk full"));
            }
            copy_file_with_progress(from, to, on_bytes)
        }
    }

    /// Renames fail for a reason other than "different drive".
    struct LockedRename;

    impl MoveFs for LockedRename {
        fn rename(&self, _from: &Path, _to: &Path) -> io::Result<()> {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        }
    }

    fn run(
        from: &Path,
        to: &Path,
        mover: &dyn MoveFs,
        commit: &mut dyn FnMut(&Path) -> Result<(), String>,
    ) -> (Result<MoveReport, String>, Vec<DataDirProgress>) {
        let plan = plan_move(from, to).unwrap();
        let mut ticks = Vec::new();
        let result = run_move(&plan, mover, &mut |p| ticks.push(p), commit);
        (result, ticks)
    }

    #[test]
    fn copy_move_switches_then_deletes_source() {
        let from = library("copy-ok");
        let to = tmp("copy-ok-dest").join("lib");
        let mut committed_with_source = false;
        let (result, ticks) = run(&from, &to, &OtherDrive::new(None), &mut |dest| {
            // The switch happens while the old library is still whole.
            assert_library_intact(&from);
            assert_library_intact(dest);
            committed_with_source = true;
            Ok(())
        });
        let report = result.unwrap();
        assert!(committed_with_source);
        assert!(report.migrated);
        assert!(report.leftovers.is_empty());
        assert_library_intact(&to);
        for name in MIGRATE_NAMES {
            assert!(!from.join(name).exists(), "{name} left behind");
        }
        // Progress is in bytes and climbs to the total.
        let copying: Vec<&DataDirProgress> = ticks
            .iter()
            .filter(|t| t.stage == DataDirStage::Copying)
            .collect();
        let total = 2 + 2 + 1000 + 2000 + 7;
        assert!(copying.iter().all(|t| t.total == total));
        assert!(copying.windows(2).all(|w| w[0].current <= w[1].current));
        assert_eq!(copying.last().unwrap().current, total);
        assert!(copying.len() > 5, "ticks per file, not per folder");
        let _ = fs::remove_dir_all(&from);
        let _ = fs::remove_dir_all(to.parent().unwrap());
    }

    #[test]
    fn copy_move_keeps_modified_times() {
        let from = library("copy-mtime");
        let to = tmp("copy-mtime-dest").join("lib");
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        for rel in ["open-gen-studio.db", "models/a.safetensors"] {
            fs::OpenOptions::new()
                .write(true)
                .open(from.join(rel))
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let (result, _) = run(&from, &to, &OtherDrive::new(None), &mut |_| Ok(()));
        result.unwrap();
        for rel in ["open-gen-studio.db", "models/a.safetensors"] {
            let modified = fs::metadata(to.join(rel)).unwrap().modified().unwrap();
            assert_eq!(modified, old, "{rel}");
        }
        let _ = fs::remove_dir_all(&from);
        let _ = fs::remove_dir_all(to.parent().unwrap());
    }

    #[test]
    fn same_drive_renames_folders_and_copies_files() {
        let from = library("rename-ok");
        let to = tmp("rename-ok-dest");
        let (result, _) = run(&from, &to, &RealFs, &mut |_| Ok(()));
        assert!(result.unwrap().migrated);
        assert_library_intact(&to);
        assert!(!from.join("models").exists());
        assert!(!from.join("open-gen-studio.db").exists());
        let _ = fs::remove_dir_all(&from);
        let _ = fs::remove_dir_all(&to);
    }

    #[test]
    fn failed_copy_midway_removes_partial_target_and_keeps_source() {
        let from = library("copy-fail");
        let parent = tmp("copy-fail-dest");
        let to = parent.join("lib");
        let mut committed = false;
        // Third file: the DB and one model are copied, then the next half-copies and fails.
        let (result, _) = run(&from, &to, &OtherDrive::new(Some(3)), &mut |_| {
            committed = true;
            Ok(())
        });
        let err = result.unwrap_err();
        assert!(err.contains("disk full"), "{err}");
        assert!(err.contains("Nothing was moved"), "{err}");
        assert!(!committed, "pointer must not switch");
        assert_library_intact(&from);
        assert!(!to.exists(), "partial target must be removed");
        let _ = fs::remove_dir_all(&from);
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn failed_commit_rolls_back_renames_and_copies() {
        let from = library("commit-fail");
        let to = tmp("commit-fail-dest");
        fs::write(to.join("keep.txt"), b"mine").unwrap();
        let (result, _) = run(&from, &to, &RealFs, &mut |dest| {
            // SQLite can leave side files next to the copied DB.
            fs::write(dest.join("open-gen-studio.db-wal"), b"wal").unwrap();
            Err("pointer write failed".into())
        });
        let err = result.unwrap_err();
        assert!(err.contains("pointer write failed"), "{err}");
        assert!(err.contains("Nothing was moved"), "{err}");
        assert_library_intact(&from);
        assert!(!from.join("open-gen-studio.db-wal").exists());
        // A retry is not refused as "already has a library".
        assert!(plan_move(&from, &to).is_ok());
        // An existing destination folder stays, with only its own files in it.
        let left: Vec<_> = fs::read_dir(&to)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from("keep.txt")]);
        let _ = fs::remove_dir_all(&from);
        let _ = fs::remove_dir_all(&to);
    }

    #[test]
    fn non_cross_device_rename_error_does_not_fall_back_to_copy() {
        let from = library("locked");
        let parent = tmp("locked-dest");
        let to = parent.join("lib");
        let (result, _) = run(&from, &to, &LockedRename, &mut |_| Ok(()));
        let err = result.unwrap_err();
        assert!(err.contains("Couldn't move"), "{err}");
        assert_library_intact(&from);
        assert!(!to.exists());
        let _ = fs::remove_dir_all(&from);
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn cross_device_error_is_recognised() {
        assert!(is_cross_device(&cross_device()));
        let code = if cfg!(windows) { 17 } else { 18 };
        assert!(is_cross_device(&io::Error::from_raw_os_error(code)));
        assert!(!is_cross_device(&io::Error::from(
            io::ErrorKind::PermissionDenied
        )));
    }

    #[test]
    fn plan_rejects_folder_inside_current_library() {
        let from = library("nested");
        for inside in [from.join("new"), from.join("models").join("deeper")] {
            let err = plan_move(&from, &inside).unwrap_err();
            assert!(err.contains("inside your current library"), "{err}");
        }
        let _ = fs::remove_dir_all(&from);
    }

    #[test]
    fn plan_allows_sibling_with_similar_name() {
        let from = library("sibling");
        let mut name = from.file_name().unwrap().to_os_string();
        name.push("-2");
        let sibling = from.with_file_name(name);
        assert!(plan_move(&from, &sibling).is_ok());
        let _ = fs::remove_dir_all(&from);
    }

    #[test]
    fn plan_rejects_existing_library() {
        let from = library("occupied");
        let to = tmp("occupied-dest");
        write(&to.join("models").join("x.bin"), b"x");
        let err = plan_move(&from, &to).unwrap_err();
        assert!(err.contains("already has"), "{err}");
        let _ = fs::remove_dir_all(&from);
        let _ = fs::remove_dir_all(&to);
    }

    #[test]
    fn plan_counts_bytes() {
        let from = library("count");
        let to = tmp("count-dest");
        let plan = plan_move(&from, &to).unwrap();
        assert_eq!(plan.total_bytes, 2 + 2 + 1000 + 2000 + 7);
        let _ = fs::remove_dir_all(&from);
        let _ = fs::remove_dir_all(&to);
    }

    /// The default library: the install folder, with the app and the catalogs it ships.
    /// Returns the folder and what [`super::super::app_folders`] gives for it.
    fn install_folder_library(name: &str) -> (PathBuf, Vec<PathBuf>) {
        use crate::official_catalogs::Catalog;
        let install = library(name);
        write(&install.join("open-gen-studio.exe"), b"exe");
        write(
            &install
                .join("blueprints")
                .join("user")
                .join("mine")
                .join("manifest.json"),
            b"{}",
        );
        for catalog in Catalog::ALL {
            write(
                &catalog
                    .bundled_dir(&install)
                    .join("pack")
                    .join("manifest.json"),
                b"{}",
            );
        }
        let kept = Catalog::ALL
            .iter()
            .map(|catalog| catalog.bundled_dir(&install))
            .chain([install.clone()])
            .collect();
        (install, kept)
    }

    #[test]
    fn moving_a_library_out_of_the_install_folder_leaves_the_shipped_catalogs() {
        use crate::official_catalogs::Catalog;
        let (install, kept) = install_folder_library("install");
        let to = tmp("install-dest").join("lib");
        let plan = plan_move_keeping(&install, &to, &kept).unwrap();
        let result = run_move(&plan, &RealFs, &mut |_| {}, &mut |_| Ok(()));
        assert!(result.unwrap().migrated);

        assert_library_intact(&to);
        assert!(to
            .join("blueprints")
            .join("user")
            .join("mine")
            .join("manifest.json")
            .is_file());
        assert!(!install.join("blueprints").exists());
        // The app and its catalogs stay where the app reads them.
        assert!(install.join("open-gen-studio.exe").is_file());
        for catalog in Catalog::ALL {
            let shipped = catalog.bundled_dir(&install).join("pack");
            assert!(shipped.join("manifest.json").is_file(), "{catalog:?}");
        }
        assert!(!to.join(crate::official_catalogs::RESOURCE_FOLDER).exists());
        let _ = fs::remove_dir_all(&install);
        let _ = fs::remove_dir_all(to.parent().unwrap());
    }

    #[test]
    fn a_library_entry_holding_the_apps_own_folders_never_moves() {
        // A layout that lines the shipped catalogs up with a library name again: the
        // install-folder library's `blueprints` is the Official catalog.
        let install = library("install-lined-up");
        let catalog = install.join("blueprints");
        write(&catalog.join("flux-dev").join("manifest.json"), b"{}");
        let kept = vec![install.clone(), catalog.clone()];
        let to = tmp("install-lined-up-dest").join("lib");
        let plan = plan_move_keeping(&install, &to, &kept).unwrap();
        assert!(plan.entries.iter().all(|e| e.name != "blueprints"));
        run_move(&plan, &OtherDrive::new(None), &mut |_| {}, &mut |_| Ok(())).unwrap();

        assert_library_intact(&to);
        assert!(catalog.join("flux-dev").join("manifest.json").is_file());
        assert!(!to.join("blueprints").exists());
        let _ = fs::remove_dir_all(&install);
        let _ = fs::remove_dir_all(to.parent().unwrap());
    }

    #[test]
    fn onedrive_folders_are_rejected() {
        let home = tmp("onedrive");
        let onedrive = home.join("OneDrive");
        fs::create_dir_all(&onedrive).unwrap();
        let roots = vec![onedrive.clone()];
        assert!(onedrive_problem(&onedrive.join("Open Gen Studio"), &roots).is_some());
        assert!(onedrive_problem(&home.join("Open Gen Studio"), &roots).is_none());
        assert!(onedrive_problem(&home.join("Open Gen Studio"), &[]).is_none());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn fat32_and_low_space_are_rejected_plainly() {
        assert!(filesystem_problem("FAT32").unwrap().contains("4 GB"));
        assert!(filesystem_problem("fat").is_some());
        assert!(filesystem_problem("NTFS").is_none());
        assert!(filesystem_problem("exFAT").is_none());
        let msg = space_problem(10 * 1024 * 1024 * 1024, 1024 * 1024 * 1024).unwrap();
        assert!(msg.contains("10.00 GB") && msg.contains("1.00 GB"), "{msg}");
        assert!(space_problem(5, 5).is_none());
    }

    #[test]
    fn needs_on_one_drive_add_up() {
        let c = DriveSpace {
            id: Some(1),
            free: Some(6_000),
            total: None,
        };
        let d = DriveSpace {
            id: Some(2),
            free: Some(10_000),
            total: None,
        };
        let need = |drive, bytes| SpaceNeed { drive, bytes };
        assert_eq!(space_shortfall(&[need(c, 5_000), need(d, 5_000)]), None);
        assert_eq!(
            space_shortfall(&[need(c, 5_000), need(c, 2_000)]),
            Some((7_000, 6_000))
        );
        // A drive the OS can't measure is never a reason to refuse.
        let unknown = DriveSpace::default();
        assert_eq!(space_shortfall(&[need(unknown, u64::MAX)]), None);
        // Unknown ids are not lumped together.
        let a = DriveSpace {
            id: None,
            free: Some(6_000),
            total: None,
        };
        assert_eq!(space_shortfall(&[need(a, 5_000), need(a, 5_000)]), None);
    }

    #[cfg(windows)]
    #[test]
    fn volume_info_reads_the_temp_drive() {
        let dir = tmp("volume");
        let info = volume::info(&dir.join("not-yet")).unwrap();
        assert!(info.id.is_some());
        assert!(info.free.is_some_and(|f| f > 0));
        assert!(info.total.is_some_and(|t| t >= info.free.unwrap()));
        assert!(info.fs_name.is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
