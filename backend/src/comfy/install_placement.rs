//! Where the ComfyUI portable lives on disk, decided once at install time.
//!
//! Normally the archive unpacks into `{runtimes}/portable`. When that is too deep
//! for pip (old MSIX installs under `Packages\…\LocalCache\…`), it unpacks straight
//! into a short per-install folder under `%USERPROFILE%\.ogs` instead, and
//! `{runtimes}/portable` becomes a junction to it. Junctions alone are not enough:
//! Python resolves them back to the long path, so the files must really live there.
//!
//! Every other lookup (`paths::process_portable_root`) only follows
//! that junction; nothing outside install ever moves or deletes the tree.

use super::install_fs::remove_dir_retries;
use crate::comfy::paths::path_too_long_for_pip;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

/// Folder the pinned portable archives unpack to inside the extract dir.
const PORTABLE_DIR_NAME: &str = "ComfyUI_windows_portable";

/// Physical layout of one install's portable extract.
pub(crate) struct PortableLayout {
    /// `{runtimes}/portable`: the path every lookup goes through (a junction when short).
    extract_to: PathBuf,
    /// `%USERPROFILE%\.ogs`: the only place short trees are created or deleted.
    short_home: Option<PathBuf>,
    /// This build + data root's own short tree (`{short_home}\cui-…`).
    short_dir: Option<PathBuf>,
}

impl PortableLayout {
    /// Layout for the real runtimes dir. Short placement is Windows-only.
    pub(crate) fn for_runtimes_dir(runtimes_dir: &Path) -> Self {
        let short_home = if cfg!(windows) {
            std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".ogs"))
        } else {
            None
        };
        Self::new(runtimes_dir, short_home)
    }

    /// Layout with an explicit short home (`None` = never use a short path).
    pub(crate) fn new(runtimes_dir: &Path, short_home: Option<PathBuf>) -> Self {
        let short_dir = short_home
            .as_deref()
            .map(|home| home.join(short_dir_name(runtimes_dir)));
        Self {
            extract_to: runtimes_dir.join("portable"),
            short_home,
            short_dir,
        }
    }

    /// `{runtimes}/portable`, the path lookups use whether or not it is a junction.
    pub(crate) fn extract_to(&self) -> &Path {
        &self.extract_to
    }

    /// True when a fresh extract under `{runtimes}/portable` would be too deep for pip
    /// and a short folder is available.
    pub(crate) fn needs_short_path(&self) -> bool {
        if self.short_dir.is_none() {
            return false;
        }
        // Measure the real location of `portable` itself, not where an existing
        // junction there points.
        let parent = self.extract_to.parent().unwrap_or(&self.extract_to);
        let mut real = canonical(parent);
        if let Some(name) = self.extract_to.file_name() {
            real.push(name);
        }
        path_too_long_for_pip(&real.join(PORTABLE_DIR_NAME))
    }

    /// True when a ready portable still sits somewhere too deep for pip (e.g. an
    /// older relocate that failed), so it must be re-extracted into the short folder.
    pub(crate) fn misplaced(&self, root: &Path) -> bool {
        let Some(short) = &self.short_dir else {
            return false;
        };
        let real = canonical(root);
        path_too_long_for_pip(&real) && !real.starts_with(canonical(short))
    }

    /// Short trees under `%USERPROFILE%\.ogs` that `{runtimes}/portable`, or an entry
    /// in it, is a junction to. Older builds linked `portable\ComfyUI_windows_portable`
    /// to one shared `.ogs\cui`; this build links `portable` to its own folder.
    pub(crate) fn linked_short_trees(&self) -> Vec<PathBuf> {
        let Some(home) = self
            .short_home
            .as_deref()
            .and_then(|h| fs::canonicalize(h).ok())
        else {
            return Vec::new();
        };
        let mut links = vec![self.extract_to.clone()];
        if let Ok(entries) = fs::read_dir(&self.extract_to) {
            links.extend(entries.flatten().map(|e| e.path()));
        }
        let mut trees: Vec<PathBuf> = Vec::new();
        for link in links.into_iter().filter(|p| is_link(p)) {
            let Ok(target) = fs::canonicalize(&link) else {
                continue;
            };
            if target != home && target.starts_with(&home) && !trees.contains(&target) {
                trees.push(target);
            }
        }
        trees
    }

    /// True when anything from an earlier extract is still on disk.
    pub(crate) fn has_leftovers(&self) -> bool {
        fs::symlink_metadata(&self.extract_to).is_ok()
            || self.short_dir.as_deref().is_some_and(Path::exists)
    }

    /// Delete the extract, every short tree it links to, and this install's own short
    /// folder, so a fresh extract can never be swapped for old files.
    ///
    /// Another build's tree (the old shared `.ogs\cui`) is removed best-effort: the
    /// fresh extract no longer depends on it.
    ///
    /// # Errors
    /// When `{runtimes}/portable` or this install's short folder can't be deleted.
    pub(crate) fn clear(&self) -> Result<(), String> {
        let linked = self.linked_short_trees();
        remove_dir_retries(&self.extract_to, 8)?;
        let own = self.short_dir.as_deref().map(canonical);
        for tree in linked {
            if own.as_ref() != Some(&tree) {
                let _ = remove_dir_retries(&tree, 3);
            }
        }
        if let Some(short) = &self.short_dir {
            remove_dir_retries(short, 8)?;
        }
        Ok(())
    }

    /// Unpack a fresh portable via `unpack(dest)`. When `short` is true (and a short
    /// folder exists) it unpacks straight into the short folder and links
    /// `{runtimes}/portable` to it; otherwise it unpacks in place.
    ///
    /// Call [`Self::clear`] first: this never reuses what is already there.
    ///
    /// # Errors
    /// When unpacking fails or the junction can't be created.
    pub(crate) fn unpack_fresh(
        &self,
        short: bool,
        unpack: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        match self.short_dir.as_deref().filter(|_| short) {
            Some(dir) => {
                fs::create_dir_all(dir)
                    .map_err(|e| format!("failed to create {}: {e}", dir.display()))?;
                unpack(dir)?;
                if let Some(parent) = self.extract_to.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
                }
                create_junction(&self.extract_to, dir)
            }
            None => unpack(&self.extract_to),
        }
    }
}

/// `cui-<hash>` (`cui-dev-<hash>` for Dev builds): one short folder per build flavour
/// and data root, so Dev, release and other data roots never share a tree.
fn short_dir_name(runtimes_dir: &Path) -> String {
    let key = crate::app_paths::path_visible_outside_msix(runtimes_dir)
        .to_string_lossy()
        // Windows paths are case-insensitive; one root must always map to one folder.
        .to_lowercase();
    let digest = Sha256::digest(key.as_bytes());
    let hash: String = digest[..4].iter().map(|b| format!("{b:02x}")).collect();
    let flavour = if cfg!(debug_assertions) { "dev-" } else { "" };
    format!("cui-{flavour}{hash}")
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

/// Create a directory junction at `link` pointing to `target` (an existing directory).
///
/// Uses `FSCTL_SET_REPARSE_POINT` directly, not `cmd /C mklink`, so paths with
/// characters `cmd` treats specially (`&`, `^`, `%`) work.
///
/// # Errors
/// When `link` already exists, `target` isn't an absolute local path, or Windows
/// refuses the reparse point.
#[cfg(windows)]
pub(crate) fn create_junction(link: &Path, target: &Path) -> Result<(), String> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::IO::DeviceIoControl;

    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    let buffer = mount_point_reparse_buffer(target)?;
    fs::create_dir(link).map_err(|e| format!("failed to create {}: {e}", link.display()))?;
    let result = fs::OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(link)
        .map_err(|e| e.to_string())
        .and_then(|dir| {
            let len = u32::try_from(buffer.len()).map_err(|e| e.to_string())?;
            // SAFETY: `dir` is an open handle for the whole call, and `buffer` is a
            // complete REPARSE_DATA_BUFFER of exactly `len` bytes that outlives it.
            unsafe {
                DeviceIoControl(
                    HANDLE(dir.as_raw_handle()),
                    FSCTL_SET_REPARSE_POINT,
                    Some(buffer.as_ptr().cast()),
                    len,
                    None,
                    0,
                    None,
                    None,
                )
            }
            .map_err(|e| e.to_string())
        });
    result.map_err(|err| {
        let _ = fs::remove_dir(link);
        format!(
            "failed to create junction {} -> {}: {err}",
            link.display(),
            target.display()
        )
    })
}

/// Symlink stand-in so placement logic and its tests run off Windows too.
///
/// # Errors
/// When the symlink can't be created.
#[cfg(unix)]
pub(crate) fn create_junction(link: &Path, target: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, link).map_err(|e| {
        format!(
            "failed to link {} -> {}: {e}",
            link.display(),
            target.display()
        )
    })
}

/// A mount-point `REPARSE_DATA_BUFFER` for `target`: substitute name `\??\C:\…`,
/// print name `C:\…`, both NUL-terminated UTF-16.
#[cfg(windows)]
fn mount_point_reparse_buffer(target: &Path) -> Result<Vec<u8>, String> {
    use std::os::windows::ffi::OsStrExt;

    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;

    let visible = crate::app_paths::path_visible_outside_msix(target);
    let print: Vec<u16> = visible.as_os_str().encode_wide().collect();
    let is_drive_absolute = print.len() >= 3
        && print[1] == u16::from(b':')
        && (print[2] == u16::from(b'\\') || print[2] == u16::from(b'/'));
    if !is_drive_absolute {
        return Err(format!(
            "junction target must be an absolute local path: {}",
            target.display()
        ));
    }
    let substitute: Vec<u16> = r"\??\"
        .encode_utf16()
        .chain(print.iter().copied())
        .collect();

    let substitute_bytes = substitute.len() * 2;
    let print_bytes = print.len() * 2;
    let to_u16 =
        |n: usize| u16::try_from(n).map_err(|_| "junction target path is too long".to_string());
    // Four u16 name offsets/lengths, then both names with their NULs.
    let data_len = to_u16(8 + substitute_bytes + 2 + print_bytes + 2)?;

    let mut buf = Vec::with_capacity(8 + usize::from(data_len));
    buf.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buf.extend_from_slice(&data_len.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    buf.extend_from_slice(&0u16.to_le_bytes()); // SubstituteNameOffset
    buf.extend_from_slice(&to_u16(substitute_bytes)?.to_le_bytes());
    buf.extend_from_slice(&to_u16(substitute_bytes + 2)?.to_le_bytes()); // PrintNameOffset
    buf.extend_from_slice(&to_u16(print_bytes)?.to_le_bytes());
    for unit in substitute.iter().chain(&[0]).chain(&print).chain(&[0]) {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comfy::paths::{find_portable_root, process_portable_root};

    fn tmp(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("oga_{name}_{}_{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Fake extract: `{dir}/ComfyUI_windows_portable` with a version tag file.
    fn fake_extract(dir: &Path, version: &str) -> Result<(), String> {
        fake_root(&dir.join(PORTABLE_DIR_NAME), version);
        Ok(())
    }

    fn fake_root(root: &Path, version: &str) {
        fs::create_dir_all(root.join("python_embeded")).unwrap();
        fs::create_dir_all(root.join("ComfyUI")).unwrap();
        fs::write(root.join("ComfyUI").join("main.py"), b"#").unwrap();
        fs::write(root.join("version.txt"), version).unwrap();
    }

    fn live_version(layout: &PortableLayout) -> String {
        let root = find_portable_root(layout.extract_to()).unwrap();
        fs::read_to_string(process_portable_root(&root).join("version.txt")).unwrap()
    }

    #[test]
    fn short_dir_is_per_data_root_and_stable() {
        let a = short_dir_name(Path::new(r"C:\Data A\runtimes\comfyui"));
        let b = short_dir_name(Path::new(r"C:\Data B\runtimes\comfyui"));
        assert_ne!(a, b, "two data roots must not share a short tree");
        assert_eq!(a, short_dir_name(Path::new(r"C:\Data A\runtimes\comfyui")));
        // Tests build with debug assertions, i.e. the Dev flavour.
        assert!(a.starts_with("cui-dev-"), "{a}");
        assert_ne!(a, "cui", "must not reuse the old shared folder");
    }

    #[test]
    fn junction_works_when_path_contains_ampersand() {
        let dir = tmp("junction_amp");
        let target = dir.join("Tom & Jerry").join("cui");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("probe.txt"), b"ok").unwrap();
        let link = dir.join("R&D ^ 100%").join("portable");
        fs::create_dir_all(link.parent().unwrap()).unwrap();

        create_junction(&link, &target).unwrap();

        assert!(is_link(&link));
        assert_eq!(fs::read(link.join("probe.txt")).unwrap(), b"ok");
        assert_eq!(canonical(&link), canonical(&target));
        // Removing the link leaves the target alone.
        remove_dir_retries(&link, 1).unwrap();
        assert!(target.join("probe.txt").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reinstall_on_long_path_keeps_the_fresh_copy() {
        let dir = tmp("long_reinstall");
        let home = dir.join("home").join(".ogs");
        let base = dir.join("data").join("runtimes").join("comfyui");
        fs::create_dir_all(&base).unwrap();

        // Old build's layout: portable\ComfyUI_windows_portable -> shared .ogs\cui.
        let legacy_root = home.join("cui");
        fake_root(&legacy_root, "old");
        fs::create_dir_all(base.join("portable")).unwrap();
        create_junction(&base.join("portable").join(PORTABLE_DIR_NAME), &legacy_root).unwrap();

        let layout = PortableLayout::new(&base, Some(home.clone()));
        assert_eq!(live_version(&layout), "old");
        assert_eq!(layout.linked_short_trees(), vec![canonical(&legacy_root)]);

        // Reinstall: wipe, then unpack straight into the short folder.
        layout.clear().unwrap();
        assert!(
            !legacy_root.exists(),
            "old shared tree must not survive a reinstall"
        );
        layout
            .unpack_fresh(true, |dest| fake_extract(dest, "new"))
            .unwrap();
        assert_eq!(live_version(&layout), "new");
        let short = layout.short_dir.clone().unwrap();
        let root = find_portable_root(layout.extract_to()).unwrap();
        assert!(process_portable_root(&root).starts_with(canonical(&short)));

        // Lookups are pure: resolving again moves nothing.
        let again = process_portable_root(&root);
        assert_eq!(again, process_portable_root(&root));
        assert!(is_link(layout.extract_to()));
        assert!(short.join(PORTABLE_DIR_NAME).join("version.txt").is_file());

        // A second reinstall replaces this install's own short tree too.
        fs::write(short.join(PORTABLE_DIR_NAME).join("stale.txt"), b"x").unwrap();
        layout.clear().unwrap();
        assert!(!layout.has_leftovers());
        layout
            .unpack_fresh(true, |dest| fake_extract(dest, "newer"))
            .unwrap();
        assert_eq!(live_version(&layout), "newer");
        assert!(!short.join(PORTABLE_DIR_NAME).join("stale.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_handles_a_dangling_junction() {
        let dir = tmp("dangling");
        let home = dir.join(".ogs");
        let base = dir.join("runtimes");
        let layout = PortableLayout::new(&base, Some(home.clone()));
        layout
            .unpack_fresh(true, |dest| fake_extract(dest, "v1"))
            .unwrap();
        // Short tree deleted behind our back (e.g. by hand).
        fs::remove_dir_all(layout.short_dir.as_ref().unwrap()).unwrap();
        assert!(layout.has_leftovers());

        layout.clear().unwrap();
        assert!(!layout.has_leftovers());
        layout
            .unpack_fresh(false, |dest| fake_extract(dest, "v2"))
            .unwrap();
        assert!(!is_link(layout.extract_to()));
        assert_eq!(live_version(&layout), "v2");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn never_deletes_link_targets_outside_the_short_home() {
        let dir = tmp("foreign_link");
        let base = dir.join("runtimes");
        let foreign = dir.join("user files");
        fs::create_dir_all(&foreign).unwrap();
        fs::write(foreign.join("keep.txt"), b"keep").unwrap();
        fs::create_dir_all(&base).unwrap();
        create_junction(&base.join("portable"), &foreign).unwrap();

        let layout = PortableLayout::new(&base, Some(dir.join(".ogs")));
        assert!(layout.linked_short_trees().is_empty());
        layout.clear().unwrap();
        assert!(foreign.join("keep.txt").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_placement_only_when_too_long_and_available() {
        let dir = tmp("placement");
        let base = dir.join("runtimes");
        fs::create_dir_all(&base).unwrap();
        assert!(!PortableLayout::new(&base, Some(dir.join(".ogs"))).needs_short_path());

        let deep = dir.join("d".repeat(200)).join("runtimes");
        fs::create_dir_all(&deep).unwrap();
        assert!(PortableLayout::new(&deep, Some(dir.join(".ogs"))).needs_short_path());
        assert!(!PortableLayout::new(&deep, None).needs_short_path());

        // A ready tree left in the deep path is misplaced; one in the short tree is not.
        let layout = PortableLayout::new(&deep, Some(dir.join(".ogs")));
        fake_extract(layout.extract_to(), "deep").unwrap();
        let deep_root = layout.extract_to().join(PORTABLE_DIR_NAME);
        assert!(layout.misplaced(&deep_root));
        layout.clear().unwrap();
        layout
            .unpack_fresh(true, |dest| fake_extract(dest, "short"))
            .unwrap();
        assert!(!layout.misplaced(&find_portable_root(layout.extract_to()).unwrap()));
        let _ = fs::remove_dir_all(&dir);
    }
}
