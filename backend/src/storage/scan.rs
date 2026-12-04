//! File-system walks for Settings > Storage: folder sizes and partial downloads.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Suffix of an in-flight download (`download::transfer`).
const PART_SUFFIX: &str = ".part";
/// Suffix of a `.part`'s sidecar.
const PART_META_SUFFIX: &str = ".part.json";

/// A paused download's partial file counts as old (and may be cleaned up) once nothing
/// has written to it for this long. Resuming it later just starts that file again.
pub(super) const PAUSED_PART_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Bytes under `path`. Links (and Windows junctions) are not followed, so nothing outside
/// is counted twice or at all; unreadable entries count as 0.
pub(super) fn tree_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if !meta.is_dir() {
        return meta.len();
    }
    fs::read_dir(path)
        .map(|entries| entries.flatten().map(|e| tree_size(&e.path())).sum())
        .unwrap_or(0)
}

/// A partial download on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PartFile {
    /// The `.part` file.
    pub(super) part: PathBuf,
    /// The file it will become once finished.
    pub(super) dest: PathBuf,
    /// Last written.
    pub(super) modified: SystemTime,
    /// Size of the `.part` and its sidecar.
    pub(super) bytes: u64,
}

impl PartFile {
    /// The `.part` and its sidecar, to delete together.
    pub(super) fn paths(&self) -> [PathBuf; 2] {
        let mut meta = self.dest.as_os_str().to_owned();
        meta.push(PART_META_SUFFIX);
        [self.part.clone(), PathBuf::from(meta)]
    }
}

/// Every `.part` under `root` (not following links).
pub(super) fn part_files(root: &Path) -> Vec<PartFile> {
    let mut out = Vec::new();
    collect_parts(root, &mut out);
    out
}

fn collect_parts(dir: &Path, out: &mut Vec<PartFile>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect_parts(&path, out);
            continue;
        }
        if !kind.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(stem) = name
            .to_str()
            .and_then(|n| n.strip_suffix(PART_SUFFIX))
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let dest = path.with_file_name(stem);
        let mut part = PartFile {
            part: path,
            dest,
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            bytes: meta.len(),
        };
        part.bytes += fs::metadata(&part.paths()[1]).map(|m| m.len()).unwrap_or(0);
        out.push(part);
    }
}

/// Comparable form of a path (case-folded where the file system ignores case).
pub(super) fn path_key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if cfg!(any(windows, target_os = "macos")) {
        s.to_lowercase()
    } else {
        s
    }
}

/// The partials that may go: those no download will continue, and those of paused
/// downloads untouched for [`PAUSED_PART_MAX_AGE`]. A queued or running download's
/// partial is always kept. `active` and `paused` hold [`path_key`]s of download dests.
pub(super) fn stale_parts(
    parts: Vec<PartFile>,
    active: &HashSet<String>,
    paused: &HashSet<String>,
    now: SystemTime,
) -> Vec<PartFile> {
    parts
        .into_iter()
        .filter(|p| {
            let key = path_key(&p.dest);
            if active.contains(&key) {
                return false;
            }
            if paused.contains(&key) {
                let idle = now.duration_since(p.modified).unwrap_or_default();
                return idle >= PAUSED_PART_MAX_AGE;
            }
            true
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "oga-storage-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn put(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0u8; bytes]).unwrap();
    }

    #[test]
    fn tree_size_counts_files_without_following_links() {
        let base = tmp("size");
        put(&base.join("lib/a.bin"), 10);
        put(&base.join("lib/sub/b.bin"), 5);
        put(&base.join("outside/big.bin"), 1000);
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(base.join("lib").join("link"))
                .arg(base.join("outside"))
                .output()
                .unwrap()
                .status;
            assert!(status.success(), "mklink /J failed");
        }
        assert_eq!(tree_size(&base.join("lib")), 15);
        assert_eq!(tree_size(&base.join("lib/a.bin")), 10);
        assert_eq!(tree_size(&base.join("missing")), 0);
        #[cfg(windows)]
        let _ = fs::remove_dir(base.join("lib").join("link"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn finds_partials_with_their_sidecars() {
        let base = tmp("parts");
        put(&base.join("unet/a.safetensors.part"), 100);
        put(&base.join("unet/a.safetensors.part.json"), 7);
        put(&base.join("vae/b.safetensors.part"), 3);
        put(&base.join("vae/b.safetensors"), 50);
        put(&base.join("vae/.part"), 1);
        let mut parts = part_files(&base);
        parts.sort_by(|a, b| a.part.cmp(&b.part));
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].dest, base.join("unet").join("a.safetensors"));
        assert_eq!(parts[0].bytes, 107);
        assert_eq!(
            parts[0].paths()[1],
            base.join("unet").join("a.safetensors.part.json")
        );
        assert_eq!(parts[1].bytes, 3);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn keeps_partials_a_download_will_continue() {
        let now = SystemTime::now();
        let part = |dest: &str, age_days: u64| PartFile {
            part: PathBuf::from(format!("{dest}.part")),
            dest: PathBuf::from(dest),
            modified: now - Duration::from_secs(age_days * 24 * 60 * 60),
            bytes: 1,
        };
        let parts = vec![
            part("/m/running.safetensors", 30),
            part("/m/paused-fresh.safetensors", 1),
            part("/m/paused-old.safetensors", 8),
            part("/m/abandoned.safetensors", 0),
        ];
        let keys = |list: &[&str]| -> HashSet<String> {
            list.iter().map(|p| path_key(Path::new(p))).collect()
        };
        let stale = stale_parts(
            parts,
            &keys(&["/m/running.safetensors"]),
            &keys(&["/m/paused-fresh.safetensors", "/m/paused-old.safetensors"]),
            now,
        );
        let names: Vec<_> = stale.iter().map(|p| p.dest.display().to_string()).collect();
        assert_eq!(
            names,
            vec!["/m/paused-old.safetensors", "/m/abandoned.safetensors"]
        );
    }
}
