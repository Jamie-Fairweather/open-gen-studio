use crate::db::{GalleryItem, RuntimeInstall};
use crate::generate::types::ComfyImageRef;
use crate::safe_path;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use uuid::Uuid;

/// The gallery folder's name under the library.
pub(crate) const GALLERY_DIR: &str = "gallery";

pub fn gallery_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::app_paths::app_data_dir(app)?.join(GALLERY_DIR))
}

/// `path` resolved, when it is inside the gallery folder. Anything else on disk is refused, so
/// a gallery row can never make the app read, copy or reveal some other file.
///
/// # Errors
/// When `path` is missing or outside the gallery folder.
pub(crate) fn ensure_under_gallery(app: &AppHandle, path: &Path) -> Result<PathBuf, String> {
    let dir = gallery_dir(app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    resolve_under_gallery(&dir, path)
}

/// `path` resolved (links followed), when it is inside the gallery folder `dir`.
///
/// # Errors
/// When `dir` or `path` is missing, or `path` is outside `dir`.
pub(crate) fn resolve_under_gallery(dir: &Path, path: &Path) -> Result<PathBuf, String> {
    let root = dir
        .canonicalize()
        .map_err(|e| format!("gallery dir: {e}"))?;
    let resolved = path
        .canonicalize()
        .map_err(|e| format!("gallery path missing: {e}"))?;
    if !resolved.starts_with(&root) {
        return Err("path is outside the gallery folder".into());
    }
    Ok(resolved)
}

/// Gallery thumbnails (`previews/`). Not the live-preview frames of a running job, which
/// go to `tmp/` (`wait::live_preview_dir`).
pub fn thumbnails_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::app_paths::app_data_dir(app)?.join("previews"))
}

/// `gallery/YYYY-MM-DD` (local calendar day).
pub(crate) fn gallery_day_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    Ok(gallery_dir(app)?.join(day))
}

/// Gallery-grid JPEG under `previews/` - keeps the rail from decoding full 2K–4K PNGs.
const GALLERY_THUMB_MAX: u32 = 384;

fn legacy_sidecar_thumb(image_path: &Path) -> PathBuf {
    let stem = image_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    image_path.with_file_name(format!("{stem}.thumb.jpg"))
}

/// `gallery/<folder>/<stem>.png` → `previews/<folder>/<stem>.thumb.jpg`
fn gallery_thumbnail_path(previews_root: &Path, image_path: &Path) -> PathBuf {
    let stem = image_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let filename = format!("{stem}.thumb.jpg");
    match image_path.parent().and_then(|p| p.file_name()) {
        Some(folder) => previews_root.join(folder).join(filename),
        None => previews_root.join(filename),
    }
}

fn relocate_thumb(from: &Path, dest: &Path) -> bool {
    if !from.is_file() || from == dest {
        return dest.is_file();
    }
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::rename(from, dest).is_ok() {
        return true;
    }
    if fs::copy(from, dest).is_ok() {
        let _ = fs::remove_file(from);
        return dest.is_file();
    }
    false
}

/// Render `image_path`'s thumbnail into `dest`, replacing whatever file is there.
fn render_thumbnail(image_path: &Path, dest: &Path) -> Result<(), String> {
    if !image_path.is_file() {
        return Err(format!("gallery image missing: {}", image_path.display()));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create previews dir: {e}"))?;
    }
    let img = image::open(image_path).map_err(|e| format!("open gallery image: {e}"))?;
    let thumb = img.thumbnail(GALLERY_THUMB_MAX, GALLERY_THUMB_MAX);
    thumb
        .save_with_format(dest, image::ImageFormat::Jpeg)
        .map_err(|e| format!("write gallery thumbnail: {e}"))
}

/// Write a fresh small JPEG under `previews/` for an image that just joined the gallery
/// (saved, or found by a rescan). Returns the thumbnail path. A file already at that path
/// is replaced, never reused: it was made from an earlier image with the same name.
pub fn write_gallery_thumbnail(app: &AppHandle, image_path: &Path) -> Result<PathBuf, String> {
    let dest = gallery_thumbnail_path(&thumbnails_dir(app)?, image_path);
    render_thumbnail(image_path, &dest)?;
    Ok(dest)
}

/// Make sure each row has its thumbnail under `previews/`: one stored elsewhere (or a
/// legacy sidecar) is moved there, and a missing one is made again. Returns
/// `(id, thumb_path)` for each row whose thumbnail path or file changed, to store with
/// `Db::set_gallery_thumbnail` (which bumps the row's `thumbnail_rev`, so the screens load
/// the new file).
pub fn ensure_gallery_thumbnails(app: &AppHandle, items: &[GalleryItem]) -> Vec<(String, String)> {
    let Ok(previews) = thumbnails_dir(app) else {
        return Vec::new();
    };
    let mut updates = Vec::new();
    for item in items {
        let image = Path::new(&item.path);
        let dest = gallery_thumbnail_path(&previews, image);
        let dest_s = dest.display().to_string();
        if dest.is_file() {
            if item.thumbnail_path.as_deref() != Some(dest_s.as_str()) {
                updates.push((item.id.clone(), dest_s));
            }
            continue;
        }
        let moved = item
            .thumbnail_path
            .as_deref()
            .is_some_and(|old| relocate_thumb(Path::new(old), &dest))
            || relocate_thumb(&legacy_sidecar_thumb(image), &dest);
        if moved {
            updates.push((item.id.clone(), dest_s));
            continue;
        }
        match render_thumbnail(image, &dest) {
            Ok(()) => updates.push((item.id.clone(), dest_s)),
            Err(e) => log::warn!("gallery thumbnail skipped for {}: {e}", item.id),
        }
    }
    updates
}

/// Comfy-style name: `{prefix}_{NNNNN}_.ext`, numbered per day folder and prefix.
/// (Deleting Comfy's output makes it reuse `00001_`, so we own the sequence.)
///
/// `reserve(folder, prefix, at_least)` hands out the number (`Db::next_gallery_number`):
/// it never gives the same one twice, so a new image never takes a deleted image's name,
/// which the webview would answer with the deleted picture from its cache. `at_least` is
/// one past the highest number on disk in any file type, so a folder from before the
/// counter carries on where it was, and a thumbnail (named from the file's stem) is never
/// shared by two images.
///
/// # Errors
/// When `reserve` fails.
pub(crate) fn next_gallery_dest(
    dir: &Path,
    prefix: &str,
    ext: &str,
    mut reserve: impl FnMut(&str, &str, u32) -> Result<u32, String>,
) -> Result<PathBuf, String> {
    let prefix = {
        let p = prefix.trim();
        if p.is_empty() {
            "image"
        } else {
            p
        }
    };
    let ext = ext.trim_start_matches('.');
    let ext = if ext.is_empty() { "png" } else { ext };
    let folder = dir.file_name().and_then(|f| f.to_str()).unwrap_or("");
    let mut max = 0u32;
    if let Ok(entries) = fs::read_dir(dir) {
        for ent in entries.flatten() {
            let name = ent.file_name();
            let Some(name) = name.to_str() else { continue };
            if let Some(n) = gallery_sequence_number(name, prefix) {
                max = max.max(n);
            }
        }
    }
    let mut at_least = max.saturating_add(1);
    loop {
        let next = reserve(folder, prefix, at_least)?;
        if next > 99_999 {
            return Ok(dir.join(format!("{prefix}_{}_.{}", Uuid::new_v4().simple(), ext)));
        }
        let dest = dir.join(format!("{prefix}_{next:05}_.{ext}"));
        if !dest.exists() {
            return Ok(dest);
        }
        at_least = next.saturating_add(1);
    }
}

/// `krea2-turbo_00007_.png` (any file type) → Some(7); ignores collision junk like
/// `…_00001_2.png`.
fn gallery_sequence_number(filename: &str, prefix: &str) -> Option<u32> {
    let rest = filename.strip_prefix(prefix)?.strip_prefix('_')?;
    let digits = rest.get(..5)?;
    rest.get(5..)?.strip_prefix("_.")?;
    if digits.bytes().all(|b| b.is_ascii_digit()) {
        digits.parse().ok()
    } else {
        None
    }
}

/// On-disk ComfyUI file for a `/view` image ref (portable layout). `None` when the
/// subfolder or filename ComfyUI reported could lead outside its folder (the same checks as
/// every other untrusted path, see [`safe_path`]).
pub(crate) fn comfy_disk_path(runtime: &RuntimeInstall, image: &ComfyImageRef) -> Option<PathBuf> {
    if runtime.install_path.is_empty() {
        return None;
    }
    let folder = match image.image_type.as_str() {
        "temp" => "temp",
        "input" => "input",
        _ => "output",
    };
    let root = PathBuf::from(&runtime.install_path)
        .join("ComfyUI")
        .join(folder);
    let mut rel = PathBuf::new();
    if !image.subfolder.is_empty() {
        rel.push(safe_path::safe_relative_path(&image.subfolder).ok()?);
    }
    rel.push(safe_path::safe_file_name(&image.filename).ok()?);
    safe_path::contained_join(&root, &rel).ok()
}

pub(crate) fn remove_comfy_output(runtime: &RuntimeInstall, image: &ComfyImageRef) {
    let Some(path) = comfy_disk_path(runtime, image) else {
        return;
    };
    if path.is_file() {
        let _ = fs::remove_file(path);
    }
}
