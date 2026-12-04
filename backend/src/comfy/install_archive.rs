//! 7z archive extraction and completeness checks for Comfy portable install.

use crate::comfy::paths::{self, RuntimeStage};
use crate::download::{self, JobControl};
use crate::safe_path;
use sevenz_rust2::{ArchiveReader, Password};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::AppHandle;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(400);

/// LZMA2 decoder threads for the portable archive. It is one solid block, so more threads
/// can't split the work: measured on the v0.28.0 NVIDIA portable (2.09 GB packed, 4.07 GB
/// unpacked, 61,443 files, sevenz-rust2 0.21.4, release build), 16 threads buffered for
/// ~30 s before the first byte came out (Extract sat on 0%) and then ran at 22–24 MB/s,
/// about 3 minutes in all. One thread had its first byte out in 0.06 s and ran at 56 MB/s,
/// about 76 s in all (7-Zip's own 7z.exe: 46 s). The v0.46.0 NVIDIA portable is a little
/// bigger unpacked: 2.09 GB packed, 4.57 GB unpacked, 64,092 files.
const DECODER_THREADS: u32 = 1;

fn extract_pct(extracted: u64, total: u64) -> u32 {
    if total == 0 {
        return 0;
    }
    (extracted.saturating_mul(100) / total).min(100) as u32
}

fn emit_extract_pct(app: &AppHandle, extracted: u64, total: u64) {
    paths::emit_progress(
        app,
        RuntimeStage::Extract,
        &format!("Extracting… {}%", extract_pct(extracted, total)),
    );
}

/// Counts uncompressed bytes as sevenz-rust2 streams each entry, and stops the stream when
/// the job is paused or cancelled (one large file must not hold a pause for minutes).
struct ExtractProgressRead<'a> {
    inner: &'a mut dyn Read,
    extracted: &'a mut u64,
    total: u64,
    last_emit: &'a mut Instant,
    app: &'a AppHandle,
    control: &'a JobControl,
}

impl Read for ExtractProgressRead<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        // Not `Interrupted`: std's copy loops retry that kind.
        self.control.check().map_err(std::io::Error::other)?;
        let n = self.inner.read(buf)?;
        if n == 0 {
            return Ok(0);
        }
        *self.extracted = self.extracted.saturating_add(n as u64);
        if self.last_emit.elapsed() >= PROGRESS_INTERVAL {
            emit_extract_pct(self.app, *self.extracted, self.total);
            *self.last_emit = Instant::now();
        }
        Ok(n)
    }
}

/// Where an archive entry is written under `dest`. The name must be a plain relative path
/// (see [`safe_path::safe_relative_path`]): the 7z library only blocks `..`, and joining a
/// root- or drive-prefixed name (`\x`, `C:x`) would replace `dest` instead of nesting
/// under it. 7z extraction never creates links, so no on-disk check is needed.
fn entry_dest(dest: &Path, entry_name: &str) -> Result<PathBuf, String> {
    safe_path::safe_relative_path(entry_name.trim_end_matches(['/', '\\']))
        .map(|rel| dest.join(rel))
        .map_err(|_| format!("archive entry would land outside the install folder: {entry_name:?}"))
}

/// Unpack `archive` into `dest`. A pause or cancel stops it between (and inside) entries; the
/// next attempt clears the partial tree and starts again.
fn extract_archive(app: &AppHandle, archive: &Path, dest: &Path) -> Result<(), String> {
    let control = download::current_control();
    paths::emit_progress(app, RuntimeStage::Extract, "Extracting… 0%");

    let mut reader = ArchiveReader::open(archive, Password::empty()).map_err(|e| e.to_string())?;
    // sevenz-rust2 otherwise uses every core.
    reader.set_thread_count(DECODER_THREADS);

    let total: u64 = reader.archive().files.iter().map(|e| e.size()).sum();
    let mut extracted = 0u64;
    let mut last_emit = Instant::now()
        .checked_sub(PROGRESS_INTERVAL)
        .unwrap_or_else(Instant::now);

    reader
        .for_each_entries(|entry, reader| {
            control
                .check()
                .map_err(|stop| sevenz_rust2::Error::Other(stop.to_string().into()))?;
            let out =
                entry_dest(dest, entry.name()).map_err(|e| sevenz_rust2::Error::Other(e.into()))?;
            let mut progress = ExtractProgressRead {
                inner: reader,
                extracted: &mut extracted,
                total,
                last_emit: &mut last_emit,
                app,
                control: &control,
            };
            sevenz_rust2::default_entry_extract_fn(entry, &mut progress, &out)?;
            Ok(true)
        })
        .map_err(|e| e.to_string())?;
    control.check()?;

    emit_extract_pct(app, total.max(extracted), total);
    paths::emit_progress(app, RuntimeStage::Extract, "Extract complete");
    Ok(())
}

pub(crate) fn extract_7z(app: &AppHandle, archive: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    extract_archive(app, archive, dest)?;
    if !extract_looks_ready(dest) {
        return Err(
            "extract finished but python_embeded is missing python3XX.dll \
(incomplete archive or extractor failure)"
                .into(),
        );
    }
    Ok(())
}

/// Total size of `archive`'s files once unpacked, read from its header (nothing is unpacked).
///
/// # Errors
/// The archive can't be opened or read as 7z.
pub(crate) fn unpacked_size(archive: &Path) -> Result<u64, String> {
    let reader = ArchiveReader::open(archive, Password::empty()).map_err(|e| e.to_string())?;
    Ok(reader.archive().files.iter().map(|e| e.size()).sum())
}

fn extract_looks_ready(dest: &Path) -> bool {
    paths::find_portable_root(dest)
        .map(|root| paths::portable_ready(&root))
        .unwrap_or(false)
}

/// Check the downloaded portable `archive` against its pinned SHA-256 before it is
/// unpacked (and later run). A damaged or swapped archive is deleted, so Retry downloads
/// it again instead of failing on the same file forever.
///
/// # Errors
/// The archive is missing, unreadable, or doesn't match (and was deleted).
pub(crate) fn check_archive(archive: &Path, sha256: &str) -> Result<(), String> {
    if !archive.is_file() {
        return Err(format!(
            "ComfyUI download is missing at {}. Install ComfyUI again to download it.",
            archive.display()
        ));
    }
    download::check_sha256(archive, sha256)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_pct_zero_total() {
        assert_eq!(extract_pct(0, 0), 0);
        assert_eq!(extract_pct(10, 0), 0);
    }

    #[test]
    fn entry_names_must_stay_inside_dest() {
        let dest = Path::new("portable");
        let want: PathBuf = ["portable", "ComfyUI", "main.py"].iter().collect();
        assert_eq!(entry_dest(dest, "ComfyUI/main.py").unwrap(), want);
        assert_eq!(entry_dest(dest, "ComfyUI\\main.py").unwrap(), want);
        assert_eq!(entry_dest(dest, "ComfyUI/").unwrap(), dest.join("ComfyUI"));
        for bad in [
            "\\Users\\me\\Startup\\x.bat",
            "/etc/x",
            "C:x.bat",
            "C:\\x.bat",
            "\\\\server\\share\\x",
            "../x",
            "a:b",
            "",
        ] {
            assert!(entry_dest(dest, bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn archive_must_match_its_pin_before_extract() {
        let dir = std::env::temp_dir().join(format!(
            "ogs-archive-check-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("ComfyUI_windows_portable_nvidia_v0.28.0.7z");

        let err = check_archive(&archive, &"0".repeat(64)).unwrap_err();
        assert!(err.contains("missing"), "{err}");

        fs::write(&archive, b"pinned bytes").unwrap();
        let sha = format!(
            "{:x}",
            <sha2::Sha256 as sha2::Digest>::digest(b"pinned bytes")
        );
        check_archive(&archive, &sha).unwrap();
        assert!(archive.exists());

        // Same size, different bytes: the old 1.5 GB size check could never catch this.
        fs::write(&archive, b"pinned bytez").unwrap();
        let err = check_archive(&archive, &sha).unwrap_err();
        assert!(err.contains("checksum mismatch"), "{err}");
        assert!(!archive.exists(), "Retry must download it again");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_pct_bounds() {
        assert_eq!(extract_pct(0, 100), 0);
        assert_eq!(extract_pct(50, 100), 50);
        assert_eq!(extract_pct(100, 100), 100);
        assert_eq!(extract_pct(200, 100), 100);
    }
}
