//! Copies of gallery images that leave the app (Export, Save as, drag-out), with the
//! prompt and settings written in as A1111-style `parameters` text when Settings allows it:
//! a PNG text chunk, or a JPEG's or WebP's EXIF `UserComment`, where A1111 puts it.

mod exif;
mod parameters;
pub(crate) mod png_text;

use crate::db::{Db, GalleryItem, SettingKey};
use std::fs;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) use parameters::a1111_parameters;
#[cfg(test)]
pub(crate) use png_text::tests::{text_chunks, tiny_png};

/// The PNG text keyword A1111 stores its prompt and settings under.
const PARAMETERS_KEYWORD: &str = "parameters";

/// True unless Settings turned off adding the prompt and settings to copies.
pub(crate) fn parameters_enabled(db: &Db) -> bool {
    db.get_setting(SettingKey::ExportParameters.as_str())
        .ok()
        .flatten()
        .is_none_or(|v| v.trim() != "0")
}

/// The `parameters` text to write into `item`'s copies, when `enabled` and the row has any.
pub(crate) fn parameters_for(item: &GalleryItem, enabled: bool) -> Option<String> {
    enabled
        .then(|| a1111_parameters(&item.metadata_json))
        .flatten()
}

/// The image formats a copy can carry `parameters` in, judged by the file's first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaggedFormat {
    Png,
    Jpeg,
    Webp,
}

impl TaggedFormat {
    /// The format a file starting with `head` (its first 12 bytes or fewer) is in, if it is
    /// one that takes `parameters`.
    fn of(head: &[u8]) -> Option<Self> {
        if png_text::is_png(head) {
            Some(Self::Png)
        } else if exif::is_jpeg(head) {
            Some(Self::Jpeg)
        } else if exif::is_webp(head) {
            Some(Self::Webp)
        } else {
            None
        }
    }

    /// `bytes` (a whole file in this format) with `text` added; `None` when the file does not
    /// parse.
    fn with_parameters(self, bytes: &[u8], text: &str) -> Option<Vec<u8>> {
        match self {
            Self::Png => png_text::with_text(bytes, PARAMETERS_KEYWORD, text),
            Self::Jpeg => exif::jpeg_with_comment(bytes, text),
            Self::Webp => exif::webp_with_comment(bytes, text),
        }
    }
}

/// What a copy of a gallery file holds: the file as saved, or (a PNG, JPEG or WebP given
/// parameters) the same image with its `parameters` text added.
pub(crate) enum ExportBody {
    /// Copy the open file as it is.
    File(fs::File),
    /// Write these bytes.
    Bytes(Vec<u8>),
}

impl ExportBody {
    /// Open `src` for copying, adding `parameters` when it is a PNG, JPEG or WebP. Anything
    /// else (video, audio, an image that does not parse) is copied unchanged, and only an
    /// image that takes parameters is read into memory.
    ///
    /// # Errors
    /// When `src` cannot be read.
    pub(crate) fn open(src: &Path, parameters: Option<&str>) -> io::Result<Self> {
        let mut file = fs::File::open(src)?;
        let Some(text) = parameters else {
            return Ok(Self::File(file));
        };
        let mut head = [0u8; 12];
        let format = file
            .read_exact(&mut head)
            .ok()
            .and_then(|()| TaggedFormat::of(&head));
        file.rewind()?;
        if let Some(format) = format {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            if let Some(tagged) = format.with_parameters(&bytes, text) {
                return Ok(Self::Bytes(tagged));
            }
            file.rewind()?;
        }
        Ok(Self::File(file))
    }

    /// Write the copy to `out`.
    ///
    /// # Errors
    /// When reading the source or writing `out` fails.
    pub(crate) fn write_to(&mut self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Self::File(file) => io::copy(file, out).map(drop),
            Self::Bytes(bytes) => out.write_all(bytes),
        }
    }

    /// The copy differs from the file on disk (it has parameters added).
    pub(crate) fn is_changed(&self) -> bool {
        matches!(self, Self::Bytes(_))
    }
}

/// Write a copy of `src` to `dest`, replacing what is there (the Save dialog already asked).
/// The copy is written beside `dest` first and then moved into place, so a failed write
/// never leaves half a file or loses the one it was replacing.
///
/// # Errors
/// When `dest` is `src` itself, or reading or writing fails.
pub(crate) fn save_copy_as(src: &Path, dest: &Path, parameters: Option<&str>) -> io::Result<()> {
    if fs::canonicalize(dest).is_ok_and(|d| fs::canonicalize(src).is_ok_and(|s| s == d)) {
        return Err(io::Error::other(
            "That is the gallery's own file. Choose another name or folder.",
        ));
    }
    let mut body = ExportBody::open(src, parameters)?;
    let name = dest
        .file_name()
        .ok_or_else(|| io::Error::other(format!("not a file name: {}", dest.display())))?;
    let part = dest.with_file_name(format!(".{}.part", name.to_string_lossy()));
    let written = fs::File::create(&part).and_then(|mut out| {
        body.write_to(&mut out)?;
        out.sync_all()
    });
    match written.and_then(|()| fs::rename(&part, dest)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

/// How long a drag-out copy is kept. A drop target may read the file a while after the
/// drop (a browser uploading it), so copies are only swept once they are this old.
const DRAG_COPY_TTL: Duration = Duration::from_secs(60 * 60);

/// The files a drag-out hands to the OS, one per `(gallery file, parameters)`.
///
/// A file that gets parameters is copied into a new folder under `drag_root` (keeping
/// its name) and that copy is dragged; any other file is dragged from the gallery as it
/// is. The drag only ever offers to copy, so the gallery's own files are never moved.
/// Copies from earlier drags that are older than an hour are swept first.
///
/// # Errors
/// When a gallery file cannot be read or a copy cannot be written.
pub(crate) fn drag_files(
    files: &[(PathBuf, Option<String>)],
    drag_root: &Path,
) -> io::Result<Vec<PathBuf>> {
    sweep_old_drag_copies(drag_root, DRAG_COPY_TTL);
    let mut folder: Option<PathBuf> = None;
    let mut out = Vec::with_capacity(files.len());
    for (src, parameters) in files {
        let mut body = ExportBody::open(src, parameters.as_deref())?;
        if !body.is_changed() {
            out.push(src.clone());
            continue;
        }
        let dir = match &folder {
            Some(dir) => dir.clone(),
            None => {
                let dir = drag_root.join(uuid::Uuid::new_v4().to_string());
                fs::create_dir_all(&dir)?;
                folder = Some(dir.clone());
                dir
            }
        };
        let name = src
            .file_name()
            .ok_or_else(|| io::Error::other(format!("not a file: {}", src.display())))?;
        let dest = unique_name(&dir, name);
        body.write_to(&mut fs::File::create(&dest)?)?;
        out.push(dest);
    }
    Ok(out)
}

/// `dir/name`, or `dir/stem (2).ext` … when two dragged images share a name.
fn unique_name(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let as_path = Path::new(name);
    let stem = as_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = as_path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Remove drag-out folders under `drag_root` last changed more than `ttl` ago.
fn sweep_old_drag_copies(drag_root: &Path, ttl: Duration) {
    let Ok(entries) = fs::read_dir(drag_root) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > ttl);
        if old && entry.path().is_dir() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Longest side of the picture under the cursor while dragging images out.
const DRAG_ICON_PX: u32 = 128;

/// A small PNG of `path` (a thumbnail or the image) for the drag picture, or `None` when
/// it cannot be read.
pub(crate) fn drag_icon(path: &Path) -> Option<Vec<u8>> {
    let img = image::open(path)
        .ok()?
        .thumbnail(DRAG_ICON_PX, DRAG_ICON_PX);
    let mut out = io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ogs-gallery-export-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn item(metadata: &str) -> GalleryItem {
        GalleryItem {
            id: "g1".into(),
            job_id: None,
            path: String::new(),
            thumbnail_path: None,
            thumbnail_rev: 0,
            metadata_json: metadata.into(),
            created_at: 0,
            favorite: false,
            category: crate::media::MediaCategory::Image,
        }
    }

    #[test]
    fn parameters_follow_the_setting() {
        let dir = temp_dir();
        let db = Db::open(&dir).unwrap();
        assert!(parameters_enabled(&db), "on until turned off");
        db.set_setting(SettingKey::ExportParameters.as_str(), "0")
            .unwrap();
        assert!(!parameters_enabled(&db));
        db.set_setting(SettingKey::ExportParameters.as_str(), "1")
            .unwrap();
        assert!(parameters_enabled(&db));

        let row = item(r#"{"prompt":"fox","values":{"seed":3}}"#);
        assert_eq!(parameters_for(&row, true).as_deref(), Some("fox\nSeed: 3"));
        assert_eq!(parameters_for(&row, false), None);
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_png_body_gets_parameters_and_other_files_are_copied_as_is() {
        let dir = temp_dir();
        let png = dir.join("img.png");
        fs::write(&png, tiny_png()).unwrap();
        let jpg = dir.join("img.jpg");
        fs::write(&jpg, b"\xFF\xD8\xFF not a png").unwrap();

        let mut out = Vec::new();
        let mut body = ExportBody::open(&png, Some("fox")).unwrap();
        assert!(body.is_changed());
        body.write_to(&mut out).unwrap();
        assert_eq!(
            text_chunks(&out),
            vec![("tEXt".into(), "parameters".into(), "fox".into())]
        );

        // Not a PNG, a PNG cut short, a file shorter than the signature: copied as is.
        let broken = dir.join("broken.png");
        let whole = tiny_png();
        fs::write(&broken, &whole[..whole.len() - 6]).unwrap();
        let tiny = dir.join("tiny.png");
        fs::write(&tiny, b"\x89P").unwrap();
        for (path, want) in [
            (&jpg, b"\xFF\xD8\xFF not a png".to_vec()),
            (&broken, whole[..whole.len() - 6].to_vec()),
            (&tiny, b"\x89P".to_vec()),
        ] {
            let mut out = Vec::new();
            let mut body = ExportBody::open(path, Some("fox")).unwrap();
            assert!(!body.is_changed(), "{}", path.display());
            body.write_to(&mut out).unwrap();
            assert_eq!(out, want, "{}", path.display());
        }

        let body = ExportBody::open(&png, None).unwrap();
        assert!(!body.is_changed(), "no parameters: the file as saved");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn jpeg_and_webp_bodies_get_parameters_in_exif() {
        use image::ImageDecoder;
        let dir = temp_dir();
        let pixels = image::RgbImage::from_pixel(2, 2, image::Rgb([10, 200, 10]));
        let jpg = dir.join("img.jpg");
        pixels.save(&jpg).unwrap();
        let webp = dir.join("img.webp");
        pixels.save(&webp).unwrap();

        let copy = |path: &Path| {
            let mut out = Vec::new();
            let mut body = ExportBody::open(path, Some("fox\nSeed: 3")).unwrap();
            assert!(body.is_changed(), "{}", path.display());
            body.write_to(&mut out).unwrap();
            out
        };
        let jpeg_exif = image::codecs::jpeg::JpegDecoder::new(io::Cursor::new(copy(&jpg)))
            .unwrap()
            .exif_metadata()
            .unwrap()
            .unwrap();
        let webp_exif = image::codecs::webp::WebPDecoder::new(io::Cursor::new(copy(&webp)))
            .unwrap()
            .exif_metadata()
            .unwrap()
            .unwrap();
        // The UTF-16BE text after the `UNICODE` character code.
        let comment: Vec<u8> = "UNICODE\0"
            .bytes()
            .chain("fox\nSeed: 3".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert!(jpeg_exif.ends_with(&comment));
        assert!(webp_exif.ends_with(&comment));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_as_replaces_the_chosen_file_and_never_the_gallery_one() {
        let dir = temp_dir();
        let src = dir.join("img.png");
        fs::write(&src, tiny_png()).unwrap();
        let dest = dir.join("out.png");
        fs::write(&dest, b"old").unwrap();

        save_copy_as(&src, &dest, Some("fox")).unwrap();
        assert_eq!(text_chunks(&fs::read(&dest).unwrap())[0].2, "fox");
        assert!(!dir.join(".out.png.part").exists(), "no leftover part file");
        assert!(text_chunks(&fs::read(&src).unwrap()).is_empty());

        assert!(save_copy_as(&src, &src, Some("fox")).is_err());
        assert_eq!(
            fs::read(&src).unwrap(),
            tiny_png(),
            "the gallery file stays"
        );

        assert!(save_copy_as(&dir.join("missing.png"), &dest, None).is_err());
        assert_eq!(text_chunks(&fs::read(&dest).unwrap())[0].2, "fox");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn drag_copies_only_files_that_get_parameters() {
        let dir = temp_dir();
        let gallery = dir.join("gallery");
        fs::create_dir_all(gallery.join("a")).unwrap();
        fs::create_dir_all(gallery.join("b")).unwrap();
        let first = gallery.join("a").join("img.png");
        let second = gallery.join("b").join("img.png");
        let plain = gallery.join("a").join("plain.png");
        for p in [&first, &second, &plain] {
            fs::write(p, tiny_png()).unwrap();
        }
        let root = dir.join("drag");

        let out = drag_files(
            &[
                (first.clone(), Some("one".into())),
                (second.clone(), Some("two".into())),
                (plain.clone(), None),
            ],
            &root,
        )
        .unwrap();

        assert_eq!(out.len(), 3);
        assert!(out[0].starts_with(&root));
        assert_eq!(out[0].file_name().unwrap(), "img.png");
        assert_eq!(out[1].file_name().unwrap(), "img (2).png");
        assert_eq!(out[0].parent(), out[1].parent(), "one folder per drag");
        assert_eq!(text_chunks(&fs::read(&out[0]).unwrap())[0].2, "one");
        assert_eq!(text_chunks(&fs::read(&out[1]).unwrap())[0].2, "two");
        assert_eq!(out[2], plain, "nothing to add: the gallery file itself");
        assert!(text_chunks(&fs::read(&first).unwrap()).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_drag_copies_are_swept_and_recent_ones_kept() {
        let dir = temp_dir();
        let old = dir.join("old");
        let fresh = dir.join("fresh");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&fresh).unwrap();
        fs::write(old.join("img.png"), b"x").unwrap();

        sweep_old_drag_copies(&dir, Duration::from_secs(3600));
        assert!(old.is_dir() && fresh.is_dir(), "nothing is old yet");

        std::thread::sleep(Duration::from_millis(20));
        sweep_old_drag_copies(&dir, Duration::from_millis(1));
        assert!(!old.exists() && !fresh.exists());
        assert!(dir.is_dir(), "the drag folder itself stays");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn drag_icon_is_a_small_png() {
        let dir = temp_dir();
        let big = dir.join("big.png");
        image::RgbaImage::from_pixel(600, 300, image::Rgba([0, 0, 0, 255]))
            .save(&big)
            .unwrap();
        let icon = image::load_from_memory(&drag_icon(&big).unwrap()).unwrap();
        assert_eq!((icon.width(), icon.height()), (128, 64));
        assert!(drag_icon(&dir.join("missing.png")).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
