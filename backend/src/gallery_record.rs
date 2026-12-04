//! The record a gallery image carries in its own file, and finding gallery files that have
//! no gallery row.
//!
//! Every PNG the app saves to the gallery holds its `GalleryMetadata` (prompt, Blueprint,
//! settings) as JSON in a text chunk. The row in the DB is what the screens read; the copy
//! in the file is what lets a rescan of the gallery folder list an image again with its
//! prompt and settings once its row is gone (deleted, then put back from the Recycle Bin).

use crate::gallery_export::png_text;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The PNG text keyword the record is stored under.
const RECORD_KEYWORD: &str = "open-gen-studio";

/// Write `metadata_json` into the PNG at `path` as its record, replacing any record it has.
/// The new file is written beside it and then moved into place, so a failed write never
/// leaves half an image. Returns false, leaving the file as it is, when it is not a
/// well-formed PNG (a video, a JPEG).
///
/// # Errors
/// When the file cannot be read or the new one cannot be written.
pub(crate) fn embed_record(path: &Path, metadata_json: &str) -> io::Result<bool> {
    let bytes = fs::read(path)?;
    if !png_text::is_png(&bytes) {
        return Ok(false);
    }
    let Some(tagged) = png_text::with_text(&bytes, RECORD_KEYWORD, metadata_json) else {
        return Ok(false);
    };
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other(format!("not a file: {}", path.display())))?;
    // A leading dot: a scan never takes a leftover part file for an image.
    let part = path.with_file_name(format!(".{}.part", name.to_string_lossy()));
    match fs::write(&part, &tagged).and_then(|()| fs::rename(&part, path)) {
        Ok(()) => Ok(true),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

/// The record the file at `path` holds, when it is a PNG with one that is a JSON object.
pub(crate) fn read_record(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let text = png_text::text(&bytes, RECORD_KEYWORD)?;
    serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text).ok()?;
    Some(text)
}

/// File types the gallery lists: what the generate and upscale jobs save, plus the video
/// and audio types the Video and Audio tabs read.
const MEDIA_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "mp4", "webm", "mov", "mkv", "mp3", "wav", "flac", "ogg",
    "m4a", "aac",
];

/// How deep below the gallery folder a scan looks: day folders (`gallery/2026-01-01/`) and
/// the job folders older builds made are one level down.
const MAX_DEPTH: usize = 3;

/// How long a file must have been left alone before a scan adds it. A running job writes
/// its image a moment before its row, so a newer file may be about to get one.
pub(crate) const SETTLE_TIME: Duration = Duration::from_secs(60);

/// A gallery file that a scan found with no row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnlistedFile {
    /// The file's full path.
    pub path: PathBuf,
    /// When it was last changed (unix seconds), which is when it was saved for a file put
    /// back from the Recycle Bin.
    pub modified: i64,
}

/// Every media file under `dir` (see [`MEDIA_EXTENSIONS`]) that `is_listed` says has no
/// row and that has not changed within [`SETTLE_TIME`] of `now`, oldest first. Links, hidden
/// files (part files among them) and the thumbnails older builds kept beside each image
/// (`*.thumb.jpg`) are skipped.
pub(crate) fn find_unlisted(
    dir: &Path,
    is_listed: impl Fn(&Path) -> bool,
    now: SystemTime,
) -> Vec<UnlistedFile> {
    let mut out = Vec::new();
    collect(dir, 0, &mut |path, modified| {
        let settled = now
            .duration_since(modified)
            .is_ok_and(|age| age >= SETTLE_TIME);
        if settled && !is_listed(path) {
            out.push(UnlistedFile {
                path: path.to_path_buf(),
                modified: unix_secs(modified),
            });
        }
    });
    out.sort_by(|a, b| {
        a.modified
            .cmp(&b.modified)
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

fn collect(dir: &Path, depth: usize, found: &mut impl FnMut(&Path, SystemTime)) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        // Not followed through links: a scan never lists a file outside the folder.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            if depth + 1 < MAX_DEPTH {
                collect(&path, depth + 1, found);
            }
        } else if kind.is_file() && is_media(&name) {
            if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                found(&path, modified);
            }
        }
    }
}

fn is_media(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".thumb.jpg") {
        return false;
    }
    Path::new(&lower)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| MEDIA_EXTENSIONS.contains(&ext))
}

fn unix_secs(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gallery_export::{text_chunks, tiny_png};
    use std::collections::HashSet;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ogs-gallery-record-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_saved_png_keeps_its_record_and_its_pixels() {
        let dir = temp_dir();
        let png = dir.join("a.png");
        fs::write(&png, tiny_png()).unwrap();
        let record = r#"{"prompt":"a red fox 🦊","blueprintId":"flux"}"#;

        assert!(embed_record(&png, record).unwrap());
        assert_eq!(read_record(&png).as_deref(), Some(record));
        let saved = fs::read(&png).unwrap();
        assert_eq!(text_chunks(&saved).len(), 1);
        assert_eq!(
            image::load_from_memory(&saved).unwrap().to_rgba8(),
            image::load_from_memory(&tiny_png()).unwrap().to_rgba8()
        );
        // Written again: replaced, not added.
        embed_record(&png, r#"{"prompt":"b"}"#).unwrap();
        assert_eq!(read_record(&png).as_deref(), Some(r#"{"prompt":"b"}"#));
        assert_eq!(text_chunks(&fs::read(&png).unwrap()).len(), 1);
        let leftovers: Vec<_> = fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(leftovers.len(), 1, "no part file left behind");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_files_are_left_alone_and_have_no_record() {
        let dir = temp_dir();
        let clip = dir.join("a.mp4");
        fs::write(&clip, b"not a png").unwrap();
        assert!(!embed_record(&clip, "{}").unwrap());
        assert_eq!(fs::read(&clip).unwrap(), b"not a png");
        assert_eq!(read_record(&clip), None);
        assert!(embed_record(&dir.join("missing.png"), "{}").is_err());

        // A PNG with no record, or one that is not a JSON object.
        let plain = dir.join("plain.png");
        fs::write(&plain, tiny_png()).unwrap();
        assert_eq!(read_record(&plain), None);
        embed_record(&plain, "[1, 2]").unwrap();
        assert_eq!(read_record(&plain), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_only_settled_media_files_with_no_row_oldest_first() {
        let dir = temp_dir();
        let day = dir.join("2026-01-01");
        fs::create_dir_all(&day).unwrap();
        fs::create_dir_all(dir.join("a").join("b").join("c")).unwrap();
        for name in [
            "2026-01-01/old.png",
            "2026-01-01/listed.png",
            "2026-01-01/clip.MP4",
            "2026-01-01/old.thumb.jpg",
            "2026-01-01/.old.png.part",
            "2026-01-01/notes.txt",
            "loose.webp",
            "a/b/c/too-deep.png",
        ] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        let listed: HashSet<PathBuf> = [day.join("listed.png")].into();
        let is_listed = |p: &Path| listed.contains(p);

        // Everything was just written: nothing has settled yet.
        assert!(find_unlisted(&dir, is_listed, SystemTime::now()).is_empty());

        let later = SystemTime::now() + SETTLE_TIME;
        let found = find_unlisted(&dir, is_listed, later);
        let mut paths: Vec<PathBuf> = found.iter().map(|f| f.path.clone()).collect();
        paths.sort();
        let mut want = vec![
            day.join("old.png"),
            day.join("clip.MP4"),
            dir.join("loose.webp"),
        ];
        want.sort();
        assert_eq!(paths, want);
        assert!(found.windows(2).all(|w| w[0].modified <= w[1].modified));
        let now = unix_secs(SystemTime::now());
        assert!(found.iter().all(|f| (now - f.modified).abs() < 120));

        assert!(find_unlisted(&dir.join("missing"), is_listed, later).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
