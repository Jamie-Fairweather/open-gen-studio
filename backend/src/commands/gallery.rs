use super::state::AppState;
use super::util::run_blocking;
use crate::blueprints::{open_path_in_os, path_for_asset_protocol};
use crate::db::{GalleryItem, PageCursor};
use crate::generate;
use crate::ipc::GalleryPage;
use crate::ipc::{GalleryDeleted, GalleryUpdated};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

fn gallery_root(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = generate::gallery_dir(app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Ensure `path` resolves inside the gallery directory (not arbitrary FS).
fn ensure_under_gallery(app: &AppHandle, path: &Path) -> Result<PathBuf, String> {
    let root = gallery_root(app)?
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

fn repair_stale_gallery_paths(app: &AppHandle, items: &mut [GalleryItem]) -> Result<(), String> {
    let root = gallery_root(app)?;
    let mut updates: Vec<(String, String, Option<String>)> = Vec::new();
    for item in items.iter_mut() {
        let mut changed = false;
        if let Some(next) = crate::db::remap_gallery_file(&item.path, &root) {
            item.path = next.to_string_lossy().into_owned();
            changed = true;
        }
        if let Some(thumb) = item.thumbnail_path.clone() {
            if let Some(next) = crate::db::remap_gallery_file(&thumb, &root) {
                item.thumbnail_path = Some(next.to_string_lossy().into_owned());
                changed = true;
            }
        }
        if changed {
            updates.push((
                item.id.clone(),
                item.path.clone(),
                item.thumbnail_path.clone(),
            ));
        }
    }
    if updates.is_empty() {
        return Ok(());
    }
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    for (id, path, thumb) in updates {
        db.set_gallery_paths(&id, &path, thumb.as_deref())?;
    }
    Ok(())
}

/// Rows a gallery page holds when the caller does not ask for a size.
const GALLERY_PAGE: u32 = 200;

/// One page of the gallery, newest first. `before` is the previous page's `next`;
/// `None` starts at the newest image. Thumbnails are backfilled for this page only.
#[tauri::command]
#[specta::specta]
pub async fn list_gallery(
    app: AppHandle,
    before: Option<PageCursor>,
    limit: Option<u32>,
) -> Result<GalleryPage, String> {
    run_blocking(move || {
        list_gallery_items(
            &app,
            &app.state::<AppState>(),
            before,
            limit.unwrap_or(GALLERY_PAGE),
        )
    })
    .await
}

fn list_gallery_items(
    app: &AppHandle,
    state: &AppState,
    before: Option<PageCursor>,
    limit: u32,
) -> Result<GalleryPage, String> {
    let (mut items, next) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_gallery_page(before, limit)?
    };
    let _ = repair_stale_gallery_paths(app, &mut items);
    // Return DB rows immediately; decode/migrate thumbs off the critical path.
    let app_bg = app.clone();
    let items_bg = items.clone();
    std::thread::spawn(move || {
        let (updated_items, updates) = generate::ensure_gallery_thumbnails(&app_bg, items_bg);
        if updates.is_empty() {
            return;
        }
        let updated_ids: HashSet<String> = updates.iter().map(|(id, _)| id.clone()).collect();
        {
            let state = app_bg.state::<AppState>();
            if let Ok(db) = state.db.lock() {
                for (id, path) in updates {
                    let _ = db.set_gallery_thumbnail(&id, &path);
                }
            };
        }
        for item in updated_items {
            if updated_ids.contains(&item.id) {
                let _ = GalleryUpdated(item).emit(&app_bg);
            }
        }
    });
    Ok(GalleryPage { items, next })
}

/// The only folders a gallery delete may remove files from: `gallery/` (images) and
/// `previews/` (thumbnails). Resolve them before a delete starts and pass them to
/// [`remove_gallery_files`].
pub(crate) fn gallery_file_roots(app: &AppHandle) -> Result<Vec<PathBuf>, String> {
    Ok(vec![
        generate::gallery_dir(app)?,
        generate::thumbnails_dir(app)?,
    ])
}

/// True when `path` resolves (through any links) to something strictly inside one of
/// `roots`. A path that is missing, or is a root itself, never counts.
fn inside_roots(path: &Path, roots: &[PathBuf]) -> bool {
    let Ok(resolved) = path.canonicalize() else {
        return false;
    };
    roots
        .iter()
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| resolved != root && resolved.starts_with(&root))
}

fn remove_empty_gallery_folder(path: &Path, job_id: Option<&str>, roots: &[PathBuf]) {
    let Some(parent) = path.parent() else {
        return;
    };
    let name = parent.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let is_job_folder = job_id == Some(name);
    let is_day_folder = name.len() == 10
        && name.as_bytes().get(4) == Some(&b'-')
        && name.as_bytes().get(7) == Some(&b'-')
        && name.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    if (is_job_folder || is_day_folder) && inside_roots(parent, roots) {
        let _ = fs::remove_dir(parent);
    }
}

/// Remove a deleted gallery row's files: the image goes to the OS Recycle Bin /
/// Trash so it can still be recovered; generated thumbnails are plain deleted.
///
/// Only files inside `roots` (see [`gallery_file_roots`]) are touched: a row that
/// points anywhere else keeps its file, so a bad row can never delete outside the
/// gallery.
///
/// Runs COM / shell work on Windows, so call it from a spawned thread rather
/// than the main (UI) thread.
pub(crate) fn remove_gallery_files(item: &GalleryItem, roots: &[PathBuf]) {
    remove_gallery_files_with(item, roots, |path| {
        trash::delete(path).map_err(|e| e.to_string())
    });
}

/// [`remove_gallery_files`] with the trash step injected (tests use a fake).
/// If trashing fails the image is left where it is: never fall back to a
/// permanent delete.
fn remove_gallery_files_with(
    item: &GalleryItem,
    roots: &[PathBuf],
    trash_file: impl Fn(&Path) -> Result<(), String>,
) {
    let path = PathBuf::from(&item.path);
    if path.is_file() {
        if !inside_roots(&path, roots) {
            log::warn!(
                "gallery image is outside the gallery folder, leaving it in place: {}",
                path.display()
            );
        } else if let Err(e) = trash_file(&path) {
            log::warn!(
                "could not move gallery image to the trash, leaving it in place: {}: {e}",
                path.display()
            );
        }
    }
    if let Some(thumb) = item.thumbnail_path.as_deref() {
        let thumb = PathBuf::from(thumb);
        if thumb.is_file() && inside_roots(&thumb, roots) {
            let _ = fs::remove_file(&thumb);
        }
        remove_empty_gallery_folder(&thumb, item.job_id.as_deref(), roots);
    }
    // Legacy sidecar next to the image (before thumbs lived under `previews/`).
    let sidecar = path.with_file_name(format!(
        "{}.thumb.jpg",
        path.file_stem().and_then(|s| s.to_str()).unwrap_or("image")
    ));
    if sidecar.is_file() && inside_roots(&sidecar, roots) {
        let _ = fs::remove_file(&sidecar);
    }
    // Remove empty day folder (YYYY-MM-DD) or legacy job folder (gallery/<job_id>/).
    remove_empty_gallery_folder(&path, item.job_id.as_deref(), roots);
}

#[tauri::command]
#[specta::specta]
pub fn delete_gallery_item(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let roots = gallery_file_roots(&app)?;
    // One transaction: the image row, plus its job's history row once the job
    // has no images left (see `Db::delete_gallery_item`).
    let item = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.delete_gallery_item(&id)?
    };
    if let Some(item) = item {
        if item.job_id.is_some() {
            // The job's history entry lists its images, so it changed either way.
            crate::gpu_jobs::emit_history_changed(&app);
        }
        // Notify UI before disk I/O so deletes feel instant.
        let _ = GalleryDeleted(id).emit(&app);
        std::thread::spawn(move || remove_gallery_files(&item, &roots));
    }
    Ok(())
}

/// Reveal a gallery file in the OS file manager, or open the gallery folder.
#[tauri::command]
#[specta::specta]
pub async fn reveal_gallery_item(app: AppHandle, id: Option<String>) -> Result<String, String> {
    run_blocking(move || reveal_gallery_path(&app, &app.state::<AppState>(), id)).await
}

fn reveal_gallery_path(
    app: &AppHandle,
    state: &AppState,
    id: Option<String>,
) -> Result<String, String> {
    if let Some(id) = id.as_deref().filter(|s| !s.is_empty()) {
        let item = {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            db.get_gallery_item(id)?
                .ok_or_else(|| format!("gallery item not found: {id}"))?
        };
        let path = ensure_under_gallery(app, Path::new(&item.path))?;
        if !path.is_file() {
            return Err(format!("gallery image missing: {}", path.display()));
        }
        open_path_in_os(&path)?;
        return Ok(path_for_asset_protocol(path));
    }

    let dir = gallery_root(app)?;
    open_path_in_os(&dir)?;
    Ok(path_for_asset_protocol(dir))
}

/// Copy a gallery image (full resolution) to the system clipboard.
#[tauri::command]
#[specta::specta]
pub async fn copy_gallery_image_to_clipboard(app: AppHandle, id: String) -> Result<(), String> {
    run_blocking(move || copy_image_to_clipboard(&app, &app.state::<AppState>(), id)).await
}

fn copy_image_to_clipboard(app: &AppHandle, state: &AppState, id: String) -> Result<(), String> {
    let item = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_gallery_item(&id)?
            .ok_or_else(|| format!("gallery item not found: {id}"))?
    };
    let path = ensure_under_gallery(app, Path::new(&item.path))?;
    if !path.is_file() {
        return Err(format!("gallery image missing: {}", path.display()));
    }

    let img = image::open(&path).map_err(|e| format!("open gallery image: {e}"))?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("clipboard unavailable: {e}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: rgba.into_raw().into(),
        })
        .map_err(|e| format!("copy image failed: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A data folder with `gallery/` and `previews/` (each with a day folder), plus
    /// those two as the delete roots.
    fn temp_data_dir() -> (PathBuf, Vec<PathBuf>) {
        let dir = std::env::temp_dir().join(format!("ogs-gallery-files-{}", uuid::Uuid::new_v4()));
        let roots = vec![dir.join("gallery"), dir.join("previews")];
        for root in &roots {
            fs::create_dir_all(root.join("2026-12-04")).unwrap();
        }
        (dir, roots)
    }

    fn item_with(image: PathBuf, thumb: PathBuf) -> GalleryItem {
        fs::write(&image, b"png").unwrap();
        fs::write(&thumb, b"jpg").unwrap();
        GalleryItem {
            id: "g1".into(),
            job_id: None,
            path: image.to_string_lossy().into_owned(),
            thumbnail_path: Some(thumb.to_string_lossy().into_owned()),
            metadata_json: "{}".into(),
            created_at: 0,
        }
    }

    fn item_in(dir: &Path) -> GalleryItem {
        item_with(
            dir.join("gallery").join("2026-12-04").join("img.png"),
            dir.join("previews")
                .join("2026-12-04")
                .join("img.thumb.jpg"),
        )
    }

    /// Fake trash: record the path, then remove it like the real bin would.
    fn recording_trash(
        trashed: &RefCell<Vec<PathBuf>>,
    ) -> impl Fn(&Path) -> Result<(), String> + '_ {
        |p| {
            trashed.borrow_mut().push(p.to_path_buf());
            fs::remove_file(p).map_err(|e| e.to_string())
        }
    }

    #[test]
    fn image_goes_to_trash_and_thumbnail_is_removed() {
        let (dir, roots) = temp_data_dir();
        let item = item_in(&dir);
        let trashed = RefCell::new(Vec::new());

        remove_gallery_files_with(&item, &roots, recording_trash(&trashed));

        assert_eq!(*trashed.borrow(), vec![PathBuf::from(&item.path)]);
        assert!(!Path::new(item.thumbnail_path.as_deref().unwrap()).exists());
        // The emptied day folders go too, but never the roots themselves.
        assert!(!dir.join("gallery").join("2026-12-04").exists());
        assert!(!dir.join("previews").join("2026-12-04").exists());
        assert!(roots.iter().all(|r| r.is_dir()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_is_kept_when_trash_fails() {
        let (dir, roots) = temp_data_dir();
        let item = item_in(&dir);

        remove_gallery_files_with(&item, &roots, |_| Err("no recycle bin".into()));

        assert!(
            Path::new(&item.path).is_file(),
            "a failed trash must never become a permanent delete"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_outside_gallery_and_previews_are_never_removed() {
        let (dir, roots) = temp_data_dir();
        // A row pointing somewhere else in the data folder, inside a folder whose
        // name looks like a gallery day folder.
        let outside = dir.join("models").join("2026-12-04");
        fs::create_dir_all(&outside).unwrap();
        let item = item_with(outside.join("weights.png"), outside.join("notes.thumb.jpg"));
        let sidecar = outside.join("weights.thumb.jpg");
        fs::write(&sidecar, b"jpg").unwrap();
        let trashed = RefCell::new(Vec::new());

        remove_gallery_files_with(&item, &roots, recording_trash(&trashed));

        assert!(
            trashed.borrow().is_empty(),
            "nothing outside the gallery is trashed"
        );
        assert!(Path::new(&item.path).is_file());
        assert!(Path::new(item.thumbnail_path.as_deref().unwrap()).is_file());
        assert!(sidecar.is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_day_or_job_folders_outside_the_gallery_are_kept() {
        let (dir, roots) = temp_data_dir();
        // Empty folders named like a day folder and a legacy job folder, outside the roots.
        let day = dir.join("models").join("2026-12-04");
        let job = dir.join("job-1");
        fs::create_dir_all(&day).unwrap();
        fs::create_dir_all(&job).unwrap();
        let item = GalleryItem {
            id: "g1".into(),
            job_id: Some("job-1".into()),
            path: job.join("gone.png").to_string_lossy().into_owned(),
            thumbnail_path: Some(day.join("gone.thumb.jpg").to_string_lossy().into_owned()),
            metadata_json: "{}".into(),
            created_at: 0,
        };

        remove_gallery_files_with(&item, &roots, |_| Ok(()));

        assert!(
            day.is_dir(),
            "an empty day folder outside the gallery stays"
        );
        assert!(
            job.is_dir(),
            "an empty job folder outside the gallery stays"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dot_dot_paths_that_leave_the_gallery_are_refused() {
        let (dir, roots) = temp_data_dir();
        fs::write(dir.join("app.db"), b"db").unwrap();
        // Starts under gallery/ but climbs back out to the data folder.
        let sneaky = dir.join("gallery").join("..").join("app.db");
        let item = GalleryItem {
            id: "g1".into(),
            job_id: None,
            path: sneaky.to_string_lossy().into_owned(),
            thumbnail_path: None,
            metadata_json: "{}".into(),
            created_at: 0,
        };
        let trashed = RefCell::new(Vec::new());

        remove_gallery_files_with(&item, &roots, recording_trash(&trashed));

        assert!(trashed.borrow().is_empty());
        assert!(dir.join("app.db").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_root_itself_is_not_inside_the_roots() {
        let (dir, roots) = temp_data_dir();
        assert!(!inside_roots(&roots[0], &roots));
        assert!(inside_roots(&roots[0].join("2026-12-04"), &roots));
        assert!(!inside_roots(&roots[0].join("missing.png"), &roots));
        let _ = fs::remove_dir_all(&dir);
    }
}
