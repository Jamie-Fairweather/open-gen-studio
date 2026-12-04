//! Filesystem helpers for Comfy portable install: keeping the user's custom nodes safe across a
//! reinstall, purging app-managed packs, and deleting with retries.
//!
//! A reinstall moves the old `custom_nodes` folder to a timestamped backup in the runtimes dir,
//! and the configure step moves it into the fresh tree. A backup is never deleted before it has
//! been put back: not when a later attempt starts, and not when putting it back fails. Links
//! inside it (a junctioned dev node) stay links; nothing here follows one.

use super::install_placement::create_junction;
use crate::comfy::paths;
use crate::pins;
use crate::safe_path;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Backup folders are named this, then `_<unix seconds>` (and `_<n>` when that name is taken).
/// Older builds used the bare name as one fixed folder.
const BACKUP_PREFIX: &str = ".oga_custom_nodes_backup";

/// Names the backup the next configure step puts back: one line, the folder's name in the
/// runtimes dir. No file means nothing is waiting.
const PENDING_FILE: &str = ".oga_custom_nodes_restore";

/// A custom-nodes backup made by [`backup_custom_nodes`].
#[derive(Debug)]
pub(crate) struct Backup {
    /// The timestamped backup folder in the runtimes dir.
    pub(crate) path: PathBuf,
    /// Moved with a rename, so the old tree no longer has the folder. `false` when it was
    /// copied (another drive) and the old tree still has its own.
    moved: bool,
}

/// What happened to the waiting custom-nodes backup at configure.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Restore {
    /// No backup was waiting.
    Nothing,
    /// The user's custom nodes are back in the fresh tree.
    Restored,
    /// Putting them back failed. The backup stays at `backup` and is no longer waiting.
    Kept { backup: PathBuf, error: String },
}

/// Move `{root}/ComfyUI/custom_nodes` to a new timestamped backup in `base` (the runtimes dir,
/// outside every extract tree) and mark it as the one configure puts back.
///
/// It moves with a rename; on another drive it copies instead and leaves the original. An
/// existing backup is never touched. App-managed packs stay in it until configure puts it
/// back (and drops them then): a failed swap moves the folder back into the old tree, which
/// still needs them.
///
/// # Errors
/// When the folder can't be moved or copied, or the backup can't be marked as waiting (the
/// folder is then put back where it was).
pub(crate) fn backup_custom_nodes(root: &Path, base: &Path) -> Result<Option<Backup>, String> {
    let src = custom_nodes_dir(root);
    if !src.is_dir() {
        return Ok(None);
    }
    fs::create_dir_all(base).map_err(|e| format!("failed to create {}: {e}", base.display()))?;
    let dest = unique_backup_path(base);
    let moved = move_tree(&src, &dest)
        .map_err(|e| format!("Could not back up your custom nodes before the reinstall: {e}"))?;
    let backup = Backup { path: dest, moved };
    if let Err(e) = set_pending(base, &backup.path) {
        let _ = undo_backup(root, base, &backup);
        return Err(format!(
            "Could not back up your custom nodes before the reinstall: {e}"
        ));
    }
    Ok(Some(backup))
}

/// Undo [`backup_custom_nodes`] when the old tree stays live (the swap failed): move the folder
/// back, or drop the copy (the original never left). Nothing is waiting afterwards.
///
/// # Errors
/// When the folder can't be moved back. It then stays waiting, so the next install that
/// succeeds still puts it back.
pub(crate) fn undo_backup(root: &Path, base: &Path, backup: &Backup) -> Result<(), String> {
    if backup.moved {
        fs::rename(&backup.path, custom_nodes_dir(root)).map_err(|e| {
            format!(
                "could not move your custom nodes back from {}: {e}",
                backup.path.display()
            )
        })?;
    } else {
        let _ = fs::remove_dir_all(&backup.path);
    }
    if pending_backup(base).as_deref() == Some(backup.path.as_path()) {
        clear_pending(base);
    }
    Ok(())
}

/// The backup the next configure step puts back, if one is waiting.
pub(crate) fn pending_backup(base: &Path) -> Option<PathBuf> {
    adopt_legacy_backup(base);
    let name = fs::read_to_string(base.join(PENDING_FILE)).ok()?;
    let name = name.trim();
    // Only one of our backup folders, directly in the runtimes dir.
    if !name.starts_with(BACKUP_PREFIX) || safe_path::safe_file_name(name).is_err() {
        return None;
    }
    let path = base.join(name);
    path.is_dir().then_some(path)
}

/// Put the waiting backup (if any) into the fresh tree at `root`, replacing its stock
/// `custom_nodes`. Whatever happens, the backup is no longer waiting afterwards; when putting
/// it back fails it is kept where it is, never deleted.
pub(crate) fn restore_pending_custom_nodes(base: &Path, root: &Path) -> Restore {
    let Some(backup) = pending_backup(base) else {
        return Restore::Nothing;
    };
    let result = restore_custom_nodes(root, &backup);
    // Waiting only until this attempt: the tree it would go into may change from here on.
    clear_pending(base);
    match result {
        Ok(()) => Restore::Restored,
        Err(error) => Restore::Kept { backup, error },
    }
}

fn restore_custom_nodes(root: &Path, backup: &Path) -> Result<(), String> {
    // App-managed packs reinstall fresh at their pin; an old copy could bring back a broken
    // one. Dropped from the backup first, so a backup that is kept holds only the user's own.
    purge_managed_folders(backup);
    let dest = custom_nodes_dir(root);
    // The fresh tree's stock folder: the backup holds the user's copy of the same files.
    if fs::symlink_metadata(&dest).is_ok() {
        fs::remove_dir_all(&dest)
            .map_err(|e| format!("could not clear {}: {e}", dest.display()))?;
    }
    match move_tree(backup, &dest) {
        // Copied to another drive in full: the backup has done its job.
        Ok(false) => {
            let _ = fs::remove_dir_all(backup);
        }
        Ok(true) => {}
        Err(e) => {
            // ComfyUI expects the folder, even empty.
            let _ = fs::create_dir_all(&dest);
            return Err(e);
        }
    }
    // Never carry over managed packs - they are re-pinned fresh (avoids restoring a
    // broken QwenVL/SUPIR tree that already matched HEAD and skipped re-clone).
    purge_managed_custom_nodes(root);
    Ok(())
}

/// Delete app-managed custom node folders. Their Python packages went with the re-extract, so
/// each pack reads not installed and reinstalls through its own row when next needed.
pub(crate) fn purge_managed_custom_nodes(root: &Path) {
    purge_managed_folders(&custom_nodes_dir(root));
}

fn purge_managed_folders(custom_nodes_dir: &Path) {
    if !custom_nodes_dir.is_dir() {
        return;
    }
    for pin in pins::MANAGED_NODES {
        // Removes a linked pack as a link; never what it points to.
        let _ = fs::remove_dir_all(custom_nodes_dir.join(pin.folder));
    }
}

/// Retry delete - Windows often holds locks for a few seconds after process kill.
///
/// A junction (even a dangling one) is removed as a link; its target is left alone.
pub(crate) fn remove_dir_retries(path: &Path, attempts: u32) -> Result<(), String> {
    for i in 0..attempts {
        // `exists()` follows links, so it says "gone" for a dangling junction.
        if fs::symlink_metadata(path).is_err() {
            return Ok(());
        }
        match fs::remove_dir_all(path) {
            Ok(()) => return Ok(()),
            Err(e) if i + 1 >= attempts => {
                return Err(format!(
                    "Could not delete ComfyUI folder (a file is still in use): {e}. \
                     Close anything using that folder, reboot if needed, then retry Reinstall."
                ));
            }
            Err(_) => {
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }
    Ok(())
}

/// Retry rename - like [`remove_dir_retries`], for a folder Windows still holds open.
///
/// A junction is moved as a link.
pub(crate) fn rename_retries(from: &Path, to: &Path, attempts: u32) -> Result<(), String> {
    for i in 0..attempts {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if i + 1 >= attempts => {
                return Err(format!(
                    "Could not move {} to {} (a file may still be in use): {e}. \
                     Close anything using that folder, reboot if needed, then retry Reinstall.",
                    from.display(),
                    to.display()
                ));
            }
            Err(_) => std::thread::sleep(Duration::from_secs(2)),
        }
    }
    Ok(())
}

fn custom_nodes_dir(root: &Path) -> PathBuf {
    root.join("ComfyUI").join("custom_nodes")
}

/// A backup folder name in `base` that nothing uses yet.
fn unique_backup_path(base: &Path) -> PathBuf {
    let stamp = format!("{BACKUP_PREFIX}_{}", paths::now_secs());
    let mut path = base.join(&stamp);
    let mut n = 1;
    while fs::symlink_metadata(&path).is_ok() {
        path = base.join(format!("{stamp}_{n}"));
        n += 1;
    }
    path
}

fn set_pending(base: &Path, backup: &Path) -> Result<(), String> {
    let name = backup
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("backup has no usable name: {}", backup.display()))?;
    fs::write(base.join(PENDING_FILE), name).map_err(|e| e.to_string())
}

fn clear_pending(base: &Path) {
    let _ = fs::remove_file(base.join(PENDING_FILE));
}

/// Older builds kept one fixed backup folder (and deleted it on the next attempt). One left
/// behind may hold the only copy of the user's nodes: it becomes the waiting backup, under a
/// timestamped name like the rest.
fn adopt_legacy_backup(base: &Path) {
    let legacy = base.join(BACKUP_PREFIX);
    if !legacy.is_dir() || base.join(PENDING_FILE).is_file() {
        return;
    }
    let dest = unique_backup_path(base);
    if fs::rename(&legacy, &dest).is_ok() {
        let _ = set_pending(base, &dest);
    }
}

/// Move `src` to `dest`: a rename when it can (`Ok(true)`), else a copy that leaves `src`
/// alone (`Ok(false)`), e.g. across drives. A failed copy removes what it wrote.
///
/// # Errors
/// When neither the rename nor the copy worked.
pub(crate) fn move_tree(src: &Path, dest: &Path) -> Result<bool, String> {
    let rename_err = match fs::rename(src, dest) {
        Ok(()) => return Ok(true),
        Err(e) => e,
    };
    match copy_tree_no_follow(src, dest) {
        Ok(()) => Ok(false),
        Err(e) => {
            let _ = fs::remove_dir_all(dest);
            Err(format!(
                "could not move {} to {} ({rename_err}) or copy it ({e})",
                src.display(),
                dest.display()
            ))
        }
    }
}

/// Copy `src` to `dest` without following links: a link (junction or symlink) is recreated
/// pointing where it points, so a linked dev node stays linked and a link loop can't recurse.
fn copy_tree_no_follow(src: &Path, dest: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
    if meta.file_type().is_symlink() {
        return copy_link(src, dest);
    }
    if meta.is_dir() {
        fs::create_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        for entry in fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_tree_no_follow(&entry.path(), &dest.join(entry.file_name()))?;
        }
        return Ok(());
    }
    fs::copy(src, dest)
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", src.display()))
}

/// Recreate the link at `src` as a link at `dest` with the same target. A directory link
/// becomes a junction (no admin rights needed); a file symlink stays a symlink.
fn copy_link(src: &Path, dest: &Path) -> Result<(), String> {
    let target = fs::read_link(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let made = if link_is_dir(src) {
        let target = strip_verbatim(&target);
        if target.is_absolute() {
            create_junction(dest, &target)
        } else {
            symlink_dir(&target, dest)
        }
    } else {
        symlink_file(&target, dest)
    };
    made.map_err(|e| {
        format!(
            "could not recreate the link {} -> {}: {e}",
            src.display(),
            target.display()
        )
    })
}

#[cfg(windows)]
fn link_is_dir(link: &Path) -> bool {
    use std::os::windows::fs::FileTypeExt;
    fs::symlink_metadata(link)
        .map(|m| m.file_type().is_symlink_dir())
        .unwrap_or(false)
}

#[cfg(windows)]
fn symlink_dir(target: &Path, link: &Path) -> Result<(), String> {
    std::os::windows::fs::symlink_dir(target, link).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn symlink_file(target: &Path, link: &Path) -> Result<(), String> {
    std::os::windows::fs::symlink_file(target, link).map_err(|e| e.to_string())
}

/// `\\?\C:\x` → `C:\x`: `read_link` hands back a junction's target in verbatim form, which a
/// new junction can't take.
#[cfg(windows)]
fn strip_verbatim(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

#[cfg(unix)]
fn link_is_dir(link: &Path) -> bool {
    link.is_dir()
}

#[cfg(unix)]
fn symlink_dir(target: &Path, link: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, link).map_err(|e| e.to_string())
}

#[cfg(unix)]
fn symlink_file(target: &Path, link: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, link).map_err(|e| e.to_string())
}

#[cfg(unix)]
fn strip_verbatim(path: &Path) -> PathBuf {
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ogs-install-fs-{name}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn tree_with_nodes(root: &Path) {
        let nodes = custom_nodes_dir(root);
        fs::create_dir_all(nodes.join("my_node")).unwrap();
        fs::write(nodes.join("my_node").join("__init__.py"), b"mine").unwrap();
        // An app-managed pack: dropped from the backup.
        fs::create_dir_all(nodes.join(pins::MANAGED_NODES[0].folder)).unwrap();
    }

    fn is_link(path: &Path) -> bool {
        fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    }

    #[test]
    fn backups_are_timestamped_and_never_replace_one_another() {
        let dir = tmp("unique");
        let base = dir.join("runtimes");
        let root = dir.join("portable");
        tree_with_nodes(&root);

        let first = backup_custom_nodes(&root, &base).unwrap().unwrap();
        assert!(first.moved, "same drive: moved with a rename");
        assert!(!custom_nodes_dir(&root).exists());
        assert!(first.path.join("my_node").join("__init__.py").is_file());
        // Kept until configure: a failed swap moves the folder back into the old tree.
        assert!(first.path.join(pins::MANAGED_NODES[0].folder).is_dir());
        assert_eq!(pending_backup(&base).as_deref(), Some(first.path.as_path()));

        // A second backup in the same second gets its own folder; the first is left alone.
        fs::create_dir_all(custom_nodes_dir(&root).join("stock")).unwrap();
        let second = backup_custom_nodes(&root, &base).unwrap().unwrap();
        assert_ne!(first.path, second.path);
        assert!(first.path.join("my_node").join("__init__.py").is_file());
        let name = second
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        assert!(name.starts_with(BACKUP_PREFIX), "{name}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_restore_keeps_the_backup() {
        let dir = tmp("restore-fails");
        let base = dir.join("runtimes");
        let old = dir.join("old");
        tree_with_nodes(&old);
        let backup = backup_custom_nodes(&old, &base).unwrap().unwrap();

        // `ComfyUI` is a file in the new tree, so nothing can be put back under it.
        let new = dir.join("new");
        fs::create_dir_all(&new).unwrap();
        fs::write(new.join("ComfyUI"), b"not a folder").unwrap();

        match restore_pending_custom_nodes(&base, &new) {
            Restore::Kept { backup: kept, .. } => assert_eq!(kept, backup.path),
            other => panic!("expected Kept, got {other:?}"),
        }
        assert!(backup.path.join("my_node").join("__init__.py").is_file());
        assert!(
            !backup.path.join(pins::MANAGED_NODES[0].folder).exists(),
            "a kept backup holds only the user's own nodes"
        );
        assert_eq!(pending_backup(&base), None, "no longer waiting");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_replaces_the_stock_folder_and_drops_managed_packs() {
        let dir = tmp("restore");
        let base = dir.join("runtimes");
        let old = dir.join("old");
        tree_with_nodes(&old);
        let backup = backup_custom_nodes(&old, &base).unwrap().unwrap();

        let new = dir.join("new");
        fs::create_dir_all(custom_nodes_dir(&new).join("stock_node")).unwrap();
        assert_eq!(restore_pending_custom_nodes(&base, &new), Restore::Restored);
        let nodes = custom_nodes_dir(&new);
        assert!(nodes.join("my_node").join("__init__.py").is_file());
        assert!(!nodes.join("stock_node").exists());
        assert!(!nodes.join(pins::MANAGED_NODES[0].folder).exists());
        assert!(!backup.path.exists(), "moved into place");
        assert_eq!(restore_pending_custom_nodes(&base, &new), Restore::Nothing);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_legacy_fixed_backup_becomes_the_waiting_one() {
        let dir = tmp("legacy");
        let base = dir.join("runtimes");
        fs::create_dir_all(base.join(BACKUP_PREFIX).join("my_node")).unwrap();

        let pending = pending_backup(&base).expect("adopted");
        assert_ne!(pending, base.join(BACKUP_PREFIX));
        assert!(pending.join("my_node").is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_puts_a_moved_folder_back() {
        let dir = tmp("undo");
        let base = dir.join("runtimes");
        let root = dir.join("portable");
        tree_with_nodes(&root);
        let backup = backup_custom_nodes(&root, &base).unwrap().unwrap();
        undo_backup(&root, &base, &backup).unwrap();
        assert!(custom_nodes_dir(&root).join("my_node").is_dir());
        assert!(
            custom_nodes_dir(&root)
                .join(pins::MANAGED_NODES[0].folder)
                .is_dir(),
            "the old tree keeps its app-managed packs"
        );
        assert!(!backup.path.exists());
        assert_eq!(pending_backup(&base), None);
        let _ = fs::remove_dir_all(&dir);
    }

    /// `a.txt`, and `sub/b.txt` two folders down, as a downloaded node folder has.
    fn nested_tree(root: &Path) {
        fs::create_dir_all(root.join("sub").join("deeper")).unwrap();
        fs::write(root.join("a.txt"), b"a").unwrap();
        fs::write(root.join("sub").join("deeper").join("b.txt"), b"b").unwrap();
    }

    fn assert_nested_tree(root: &Path) {
        assert_eq!(fs::read(root.join("a.txt")).unwrap(), b"a");
        assert_eq!(
            fs::read(root.join("sub").join("deeper").join("b.txt")).unwrap(),
            b"b"
        );
    }

    #[test]
    fn move_renames_a_tree_into_place() {
        let dir = tmp("move");
        let src = dir.join("extract").join("node-abc123");
        nested_tree(&src);
        let dest = dir.join("custom_nodes").join("node");
        fs::create_dir_all(dest.parent().unwrap()).unwrap();

        assert!(move_tree(&src, &dest).unwrap(), "same drive: a rename");
        assert!(!src.exists());
        assert_nested_tree(&dest);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_copies_nested_folders_and_leaves_the_source() {
        // What a move across drives falls back to.
        let dir = tmp("copy");
        let src = dir.join("src");
        nested_tree(&src);
        let dest = dir.join("dest");

        copy_tree_no_follow(&src, &dest).unwrap();

        assert_nested_tree(&dest);
        assert_nested_tree(&src);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_keeps_links_as_links_and_survives_a_loop() {
        let dir = tmp("links");
        let dev = dir.join("dev checkout");
        fs::create_dir_all(&dev).unwrap();
        fs::write(dev.join("node.py"), b"dev").unwrap();
        let src = dir.join("custom_nodes");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("plain.py"), b"plain").unwrap();
        // A junctioned dev node, and a junction back to its own parent (a loop).
        create_junction(&src.join("dev_node"), &dev).unwrap();
        create_junction(&src.join("loop"), &src).unwrap();

        let dest = dir.join("backup");
        copy_tree_no_follow(&src, &dest).unwrap();

        assert_eq!(fs::read(dest.join("plain.py")).unwrap(), b"plain");
        assert!(is_link(&dest.join("dev_node")), "still a link, not a copy");
        assert_eq!(
            fs::read(dest.join("dev_node").join("node.py")).unwrap(),
            b"dev"
        );
        assert!(is_link(&dest.join("loop")));
        // Deleting the copy leaves the dev checkout alone.
        fs::remove_dir_all(&dest).unwrap();
        assert!(dev.join("node.py").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
