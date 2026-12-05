use super::state::AppState;
use super::util::run_blocking;
use crate::blueprints::{open_path_in_os, path_for_asset_protocol};
use crate::db::{FoundGalleryFile, GalleryBlueprint, GalleryFilter, GalleryItem, PageCursor};
use crate::gallery_export::{self, ExportBody};
use crate::gallery_record;
use crate::generate::{self, ensure_under_gallery};
use crate::ipc::{
    GalleryDeleted, GalleryExport, GalleryPage, GalleryRescan, GalleryUpdated, ReuseImages,
};
use crate::media::MediaCategory;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

fn gallery_root(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = generate::gallery_dir(app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// If `stored` is missing, the same file under `gallery_root`: first by its path below a
/// `gallery` folder, then by its name. A row that still names a folder the library is no
/// longer in (saved whole by an older build, or moved by hand) finds its image again.
fn remap_gallery_file(stored: &str, gallery_root: &Path) -> Option<PathBuf> {
    let stored_path = PathBuf::from(stored);
    if stored_path.is_file() {
        return None;
    }
    let normalized = stored.replace('\\', "/");
    if let Some(idx) = normalized.rfind("/gallery/") {
        let rel = &normalized[idx + "/gallery/".len()..];
        if !rel.is_empty() {
            let candidate = gallery_root.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(name) = stored_path.file_name() {
        let candidate = gallery_root.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn repair_stale_gallery_paths(app: &AppHandle, items: &mut [GalleryItem]) -> Result<(), String> {
    let root = gallery_root(app)?;
    let mut updates: Vec<(String, String, Option<String>)> = Vec::new();
    for item in items.iter_mut() {
        let mut changed = false;
        if let Some(next) = remap_gallery_file(&item.path, &root) {
            item.path = next.to_string_lossy().into_owned();
            changed = true;
        }
        if let Some(thumb) = item.thumbnail_path.clone() {
            if let Some(next) = remap_gallery_file(&thumb, &root) {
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

/// One page of the gallery images `filter` keeps (all of them when `None`), newest
/// first. `before` is the previous page's `next`, from the same filter; `None` starts
/// at the newest image. Thumbnails are backfilled for this page only.
#[tauri::command]
#[specta::specta]
pub async fn list_gallery(
    app: AppHandle,
    before: Option<PageCursor>,
    limit: Option<u32>,
    filter: Option<GalleryFilter>,
) -> Result<GalleryPage, String> {
    run_blocking(move || {
        list_gallery_items(
            &app,
            &app.state::<AppState>(),
            before,
            limit.unwrap_or(GALLERY_PAGE),
            &filter.unwrap_or_default(),
        )
    })
    .await
}

fn list_gallery_items(
    app: &AppHandle,
    state: &AppState,
    before: Option<PageCursor>,
    limit: u32,
    filter: &GalleryFilter,
) -> Result<GalleryPage, String> {
    let (mut items, next, total) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let (items, next) = db.list_gallery_page(before, limit, filter)?;
        (items, next, db.count_gallery(filter)?)
    };
    let _ = repair_stale_gallery_paths(app, &mut items);
    // Return DB rows immediately; decode/migrate thumbs off the critical path.
    let app_bg = app.clone();
    let items_bg = items.clone();
    std::thread::spawn(move || {
        let updates = generate::ensure_gallery_thumbnails(&app_bg, &items_bg);
        if updates.is_empty() {
            return;
        }
        // Each changed row as the DB now holds it (its thumbnail version bumped), so the
        // screens load the new thumbnail file rather than a cached one.
        let updated: Vec<_> = {
            let state = app_bg.state::<AppState>();
            let Ok(db) = state.db.lock() else {
                return;
            };
            updates
                .iter()
                .filter_map(|(id, path)| db.set_gallery_thumbnail(id, path).ok().flatten())
                .collect()
        };
        for item in updated {
            let _ = GalleryUpdated(item).emit(&app_bg);
        }
    });
    Ok(GalleryPage { items, next, total })
}

/// Look through the gallery folder for images with no gallery row (deleted, then put back
/// from the Recycle Bin) and list them again, each dated by its file. An image saved with
/// its record gets its prompt and settings back; any other lists with no prompt.
#[tauri::command]
#[specta::specta]
pub async fn rescan_gallery_folder(app: AppHandle) -> Result<GalleryRescan, String> {
    run_blocking(move || rescan_gallery(&app, &app.state::<AppState>())).await
}

fn rescan_gallery(app: &AppHandle, state: &AppState) -> Result<GalleryRescan, String> {
    let dir = gallery_root(app)?;
    let listed = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.listed_gallery_files()?
    };
    // Walking the folder, reading each file and writing its thumbnail happen outside the
    // lock; the insert checks again for rows added meanwhile.
    let unlisted = gallery_record::find_unlisted(
        &dir,
        |path| listed.contains(&path.to_string_lossy()),
        SystemTime::now(),
    );
    let mut found: Vec<FoundGalleryFile> = unlisted
        .into_iter()
        .map(|file| {
            let record = gallery_record::read_record(&file.path);
            let thumbnail_path = generate::write_gallery_thumbnail(app, &file.path)
                .ok()
                .map(|p| p.display().to_string());
            FoundGalleryFile {
                path: file.path.display().to_string(),
                thumbnail_path,
                metadata_json: record.unwrap_or_else(|| "{}".into()),
                created_at: file.modified,
            }
        })
        .collect();
    let added = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        // A delete drops the row first and moves the file to the Recycle Bin a moment later:
        // a file gone by now was being deleted, not put back.
        found.retain(|file| Path::new(&file.path).is_file());
        db.add_found_gallery_items(&found)?
    };
    let with_metadata = added.iter().filter(|i| i.metadata_json != "{}").count();
    if !added.is_empty() {
        log::info!(
            "gallery rescan added {} image(s), {with_metadata} with their record",
            added.len()
        );
    }
    Ok(GalleryRescan {
        added: added.len() as u32,
        with_metadata: with_metadata as u32,
    })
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

/// Delete the gallery images in `ids` (one, or a whole selection). Each image goes to
/// the OS Recycle Bin / Trash; ids that are already gone are skipped.
#[tauri::command]
#[specta::specta]
pub fn delete_gallery_items(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<(), String> {
    let roots = gallery_file_roots(&app)?;
    // One transaction: the image rows, plus each job's history row once the job
    // has no images left (see `Db::delete_gallery_items`).
    let items = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.delete_gallery_items(&ids)?
    };
    if items.is_empty() {
        return Ok(());
    }
    if items.iter().any(|item| item.job_id.is_some()) {
        // A job's history entry lists its images, so it changed either way.
        crate::gpu_jobs::emit_history_changed(&app);
    }
    // Notify UI before disk I/O so deletes feel instant.
    for item in &items {
        let _ = GalleryDeleted(item.id.clone()).emit(&app);
    }
    std::thread::spawn(move || {
        for item in &items {
            remove_gallery_files(item, &roots);
        }
    });
    Ok(())
}

/// Star (or unstar) the gallery images in `ids`. Runs on the main thread, in call
/// order, so quick toggles of one image land in the order they were made.
#[tauri::command]
#[specta::specta]
pub fn set_gallery_favorite(
    state: State<'_, AppState>,
    ids: Vec<String>,
    favorite: bool,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.set_gallery_favorite(&ids, favorite)?;
    Ok(())
}

/// The Blueprints the gallery holds images from, for its Blueprint filter. Includes
/// Blueprints that are no longer installed.
#[tauri::command]
#[specta::specta]
pub async fn list_gallery_blueprints(app: AppHandle) -> Result<Vec<GalleryBlueprint>, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_gallery_blueprints()
    })
    .await
}

/// Copy the gallery images in `ids` (full resolution, as saved) into a folder the user
/// picks. `None` when the picker is cancelled. Nothing in that folder is overwritten: a
/// name already there gets ` (2)`, ` (3)` … added. PNG, JPEG and WebP copies get the prompt
/// and settings as A1111-style `parameters` text unless Settings turned that off.
#[tauri::command]
#[specta::specta]
pub async fn export_gallery_items(
    app: AppHandle,
    ids: Vec<String>,
) -> Result<Option<GalleryExport>, String> {
    run_blocking(move || {
        let Some(folder) = pick_export_folder(&app)? else {
            return Ok(None);
        };
        export_to(&app, &app.state::<AppState>(), &ids, &folder).map(Some)
    })
    .await
}

/// Show the folder picker on the main thread (where native dialogs belong) and wait for
/// the answer. Call it from a worker thread, never the main one.
fn pick_export_folder(app: &AppHandle) -> Result<Option<PathBuf>, String> {
    let start = app.path().picture_dir().ok();
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let mut dialog = rfd::FileDialog::new().set_title("Export images to");
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        let _ = tx.send(dialog.pick_folder());
    })
    .map_err(|e| e.to_string())?;
    rx.recv().map_err(|e| e.to_string())
}

/// A gallery file to copy out, with the `parameters` text its copy gets (if any).
type ExportSource = (PathBuf, Option<String>);

/// Each id's gallery file (checked to be inside the gallery) and the `parameters` text its
/// copy gets, or why it can't be copied. One DB lock for the lot.
fn export_sources(
    app: &AppHandle,
    state: &AppState,
    ids: &[String],
) -> Result<Vec<Result<ExportSource, String>>, String> {
    let (items, with_parameters) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let items = ids
            .iter()
            .map(|id| Ok((id.clone(), db.get_gallery_item(id)?)))
            .collect::<Result<Vec<_>, String>>()?;
        (items, gallery_export::parameters_enabled(&db))
    };
    Ok(items
        .into_iter()
        .map(|(id, item)| {
            let item = item.ok_or_else(|| format!("gallery item not found: {id}"))?;
            let src = ensure_under_gallery(app, Path::new(&item.path))?;
            Ok((src, gallery_export::parameters_for(&item, with_parameters)))
        })
        .collect())
}

fn export_to(
    app: &AppHandle,
    state: &AppState,
    ids: &[String],
    folder: &Path,
) -> Result<GalleryExport, String> {
    let mut exported = 0;
    let mut failed = Vec::new();
    for source in export_sources(app, state, ids)? {
        let copied = source.and_then(|(src, parameters)| {
            copy_without_overwrite(&src, folder, parameters.as_deref()).map_err(|e| e.to_string())
        });
        match copied {
            Ok(_) => exported += 1,
            Err(e) => failed.push(e),
        }
    }
    Ok(GalleryExport {
        folder: folder.to_string_lossy().into_owned(),
        exported,
        failed,
    })
}

/// Copy `src` into `folder` under its own name, or `name (2).ext`, `name (3).ext` … when
/// that is taken, adding `parameters` to an image (see [`ExportBody`]). The new file is
/// created exclusively, so an existing file is never overwritten, even one that appears
/// mid-export. Returns where the copy went.
fn copy_without_overwrite(
    src: &Path,
    folder: &Path,
    parameters: Option<&str>,
) -> std::io::Result<PathBuf> {
    let name = src
        .file_name()
        .ok_or_else(|| std::io::Error::other(format!("not a file: {}", src.display())))?;
    let stem = Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = Path::new(name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let mut source = ExportBody::open(src, parameters)?;
    for n in 1..=COPY_NAME_TRIES {
        let dest = if n == 1 {
            folder.join(name)
        } else {
            folder.join(format!("{stem} ({n}){ext}"))
        };
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)
        {
            Ok(mut out) => {
                if let Err(e) = source.write_to(&mut out) {
                    drop(out);
                    let _ = fs::remove_file(&dest);
                    return Err(e);
                }
                return Ok(dest);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        format!(
            "too many copies of {} in the folder",
            name.to_string_lossy()
        ),
    ))
}

/// How many `name (n)` copies [`copy_without_overwrite`] tries before giving up.
const COPY_NAME_TRIES: u32 = 10_000;

/// Save a copy of one gallery image wherever the user picks in a Save dialog, under any
/// name (the dialog asks before replacing a file). Returns where it went, or `None` when
/// the dialog is cancelled. A PNG, JPEG or WebP gets the prompt and settings as A1111-style
/// `parameters` text unless Settings turned that off.
#[tauri::command]
#[specta::specta]
pub async fn save_gallery_item_as(app: AppHandle, id: String) -> Result<Option<String>, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let (src, parameters) = export_sources(&app, &state, std::slice::from_ref(&id))?
            .pop()
            .ok_or_else(|| format!("gallery item not found: {id}"))??;
        let Some(dest) = pick_save_path(&app, &src)? else {
            return Ok(None);
        };
        gallery_export::save_copy_as(&src, &dest, parameters.as_deref())
            .map_err(|e| e.to_string())?;
        Ok(Some(dest.to_string_lossy().into_owned()))
    })
    .await
}

/// Show the Save dialog on the main thread, starting in Pictures with `src`'s name and
/// type, and wait for the answer. Call it from a worker thread, never the main one.
fn pick_save_path(app: &AppHandle, src: &Path) -> Result<Option<PathBuf>, String> {
    let start = app.path().picture_dir().ok();
    let name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = src
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save image as")
            .set_file_name(name);
        if let Some(ext) = ext {
            dialog = dialog.add_filter(format!("{} image", ext.to_ascii_uppercase()), &[ext]);
        }
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        let _ = tx.send(dialog.save_file());
    })
    .map_err(|e| e.to_string())?;
    rx.recv().map_err(|e| e.to_string())
}

/// Drag the gallery images in `ids` out of the window to Explorer, the desktop or another
/// app, as files. Call it from a tile's `dragstart` (with the webview's own drag cancelled)
/// while the mouse button is still down; it returns once the images are dropped or the
/// drag is cancelled.
///
/// Only gallery files can be dragged, and only as a copy, so a drop never takes an image
/// out of the gallery. An image that gets the prompt and settings (see [`gallery_export`])
/// is dragged as a copy holding them, written under `tmp/drag-out/` in the data folder.
#[tauri::command]
#[specta::specta]
pub async fn start_gallery_drag(
    app: AppHandle,
    window: tauri::Window,
    ids: Vec<String>,
) -> Result<(), String> {
    let worker = app.clone();
    let (files, icon) = run_blocking(move || {
        let state = worker.state::<AppState>();
        let sources = export_sources(&worker, &state, &ids)?
            .into_iter()
            .collect::<Result<Vec<_>, String>>()?;
        let Some((first, _)) = sources.first() else {
            return Err("no images to drag".into());
        };
        let icon =
            drag_icon_for(&worker, &state, &ids[0]).or_else(|| gallery_export::drag_icon(first));
        let drag_root = crate::app_paths::app_data_dir(&worker)?
            .join("tmp")
            .join("drag-out");
        let files = gallery_export::drag_files(&sources, &drag_root).map_err(|e| e.to_string())?;
        Ok((files, icon))
    })
    .await?;

    // The OS drag loop runs on the window's own (main) thread until the drop.
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(start_native_drag(&window, files, icon));
    })
    .map_err(|e| e.to_string())?;
    run_blocking(move || rx.recv().map_err(|e| e.to_string())?).await
}

/// The drag picture made from `id`'s thumbnail, when it has one in `previews/`.
fn drag_icon_for(app: &AppHandle, state: &AppState, id: &str) -> Option<Vec<u8>> {
    let thumb = {
        let db = state.db.lock().ok()?;
        PathBuf::from(db.get_gallery_item(id).ok()??.thumbnail_path?)
    };
    // A row can't point the app at a file outside the thumbnails folder.
    if !inside_roots(&thumb, &[generate::thumbnails_dir(app).ok()?]) {
        return None;
    }
    gallery_export::drag_icon(&thumb)
}

/// Start the OS drag of `files` (copy only) with `icon` (PNG bytes) under the cursor, else
/// the first file. Blocks until the drop or cancel; call it on the main thread.
fn start_native_drag(
    window: &tauri::Window,
    files: Vec<PathBuf>,
    icon: Option<Vec<u8>>,
) -> Result<(), String> {
    let icon = match icon {
        Some(bytes) => drag::Image::Raw(bytes),
        None => drag::Image::File(files.first().cloned().unwrap_or_default()),
    };
    let options = drag::Options {
        mode: drag::DragMode::Copy,
        ..Default::default()
    };
    #[cfg(target_os = "linux")]
    let target = window.gtk_window().map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "linux"))]
    let target = window.clone();
    drag::start_drag(
        &target,
        drag::DragItem::Files(files),
        icon,
        |_, _| {},
        options,
    )
    .map_err(|e| format!("couldn't start the drag: {e}"))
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

/// The pictures gallery image `id` was made from that are still there (its start image and
/// inpaint mask, its control image, its style reference), for Reuse all settings. A start
/// image is found by its gallery row first, then by the path it was read from.
#[tauri::command]
#[specta::specta]
pub async fn find_reuse_images(app: AppHandle, id: String) -> Result<ReuseImages, String> {
    run_blocking(move || reuse_images(&app, &app.state::<AppState>(), &id)).await
}

fn reuse_images(app: &AppHandle, state: &AppState, id: &str) -> Result<ReuseImages, String> {
    let item = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_gallery_item(id)?
            .ok_or_else(|| format!("gallery item not found: {id}"))?
    };
    // A record that isn't valid JSON names no pictures.
    let values = serde_json::from_str::<serde_json::Value>(&item.metadata_json)
        .ok()
        .and_then(|metadata| metadata.get("values").cloned())
        .unwrap_or_default();
    let gallery_file = |source_id: &str| {
        let row = state.db.lock().ok()?.get_gallery_item(source_id).ok()??;
        let on_disk = row.category == MediaCategory::Image
            && ensure_under_gallery(app, Path::new(&row.path)).is_ok_and(|file| file.is_file());
        on_disk.then_some(row.path)
    };
    Ok(generate::find_reuse_images(&values, gallery_file, |path| {
        generate::is_input_image(app, path)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn remaps_missing_gallery_file_under_new_root() {
        let gallery =
            std::env::temp_dir().join(format!("ogs-gallery-remap-{}", uuid::Uuid::new_v4()));
        let day = gallery.join("2026-01-01");
        fs::create_dir_all(&day).unwrap();
        let file = day.join("car.png");
        fs::write(&file, b"x").unwrap();

        let stale = r"C:\Users\someone\AppData\Roaming\test\gallery\2026-01-01\car.png";
        let remapped = remap_gallery_file(stale, &gallery).unwrap();
        assert_eq!(remapped, file);
        assert!(remap_gallery_file(file.to_str().unwrap(), &gallery).is_none());
        let _ = fs::remove_dir_all(&gallery);
    }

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
            thumbnail_rev: 0,
            metadata_json: "{}".into(),
            created_at: 0,
            favorite: false,
            category: crate::media::MediaCategory::Image,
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
            thumbnail_rev: 0,
            metadata_json: "{}".into(),
            created_at: 0,
            favorite: false,
            category: crate::media::MediaCategory::Image,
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
            thumbnail_rev: 0,
            metadata_json: "{}".into(),
            created_at: 0,
            favorite: false,
            category: crate::media::MediaCategory::Image,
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

    #[test]
    fn export_copies_never_overwrite_what_is_in_the_folder() {
        let (dir, roots) = temp_data_dir();
        let src = roots[0].join("2026-12-04").join("img.png");
        fs::write(&src, b"new").unwrap();
        let out = dir.join("export");
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("img.png"), b"theirs").unwrap();

        let second = copy_without_overwrite(&src, &out, None).unwrap();
        let third = copy_without_overwrite(&src, &out, None).unwrap();

        assert_eq!(second, out.join("img (2).png"));
        assert_eq!(third, out.join("img (3).png"));
        assert_eq!(fs::read(out.join("img.png")).unwrap(), b"theirs");
        assert_eq!(fs::read(&second).unwrap(), b"new");
        assert_eq!(fs::read(&src).unwrap(), b"new", "the gallery copy stays");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_keeps_the_saved_name_and_handles_no_extension() {
        let (dir, roots) = temp_data_dir();
        let png = roots[0].join("2026-12-04").join("castle.png");
        let bare = roots[0].join("2026-12-04").join("render");
        fs::write(&png, b"png").unwrap();
        fs::write(&bare, b"raw").unwrap();
        let out = dir.join("export");
        fs::create_dir_all(&out).unwrap();

        assert_eq!(
            copy_without_overwrite(&png, &out, None).unwrap(),
            out.join("castle.png")
        );
        assert_eq!(
            copy_without_overwrite(&bare, &out, None).unwrap(),
            out.join("render")
        );
        assert_eq!(
            copy_without_overwrite(&bare, &out, None).unwrap(),
            out.join("render (2)")
        );
        assert!(copy_without_overwrite(&dir.join("missing.png"), &out, None).is_err());
        assert!(
            !out.join("missing.png").exists(),
            "a failed copy leaves no file"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn exported_pngs_carry_the_parameters_and_the_gallery_copy_does_not() {
        use crate::gallery_export::{text_chunks, tiny_png};
        let (dir, roots) = temp_data_dir();
        let src = roots[0].join("2026-12-04").join("fox.png");
        fs::write(&src, tiny_png()).unwrap();
        let out = dir.join("export");
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("fox.png"), b"theirs").unwrap();

        let copy = copy_without_overwrite(&src, &out, Some("a fox\nSeed: 1")).unwrap();

        assert_eq!(copy, out.join("fox (2).png"));
        assert_eq!(
            text_chunks(&fs::read(&copy).unwrap()),
            vec![(
                "tEXt".to_string(),
                "parameters".to_string(),
                "a fox\nSeed: 1".to_string()
            )]
        );
        assert_eq!(
            fs::read(&src).unwrap(),
            tiny_png(),
            "the gallery file is untouched"
        );
        assert_eq!(fs::read(out.join("fox.png")).unwrap(), b"theirs");
        let _ = fs::remove_dir_all(&dir);
    }
}
