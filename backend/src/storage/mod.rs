//! Settings > Storage: how much space each part of the library takes, what can be freed,
//! and "Remove all app data".
//!
//! Every clean-up deletes only what the app made and nothing still needs:
//! - model downloads no pack lists any more (BP-17, `model_uninstall::orphaned_models`),
//!   which includes files a Delete couldn't remove because they were locked;
//! - Image-to-Prompt uploads no queued job reads (`prompt_tools`);
//! - partial downloads no download will continue, and old ones of paused downloads;
//! - old copies a library move couldn't delete (`app_paths::move_leftovers`);
//! - the ComfyUI archive kept for Reinstall, while no runtime install runs.

mod scan;
pub mod wipe;

use crate::app_paths::{self, MIGRATE_NAMES};
use crate::commands::AppState;
use crate::db::{DownloadKind, DownloadStatus};
use crate::{comfy, download_manager, model_uninstall, prompt_tools, relocating};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tauri::{AppHandle, Manager};

pub use wipe::run_from_command_line;

/// A part of the library, as Storage groups it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum StorageCategoryKind {
    /// Model weights (`models/`).
    Models,
    /// The ComfyUI runtime, including a tree kept under `%USERPROFILE%\.ogs`.
    Runtime,
    /// Generated images and their previews.
    Gallery,
    /// Installer downloads kept for reinstalling (the ComfyUI archive).
    Downloads,
    /// Image-to-Prompt uploads.
    Uploads,
    /// The database, Blueprints, LoRA packs, caches and temporary files.
    Other,
}

/// Space one part of the library takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageCategory {
    /// Which part.
    pub kind: StorageCategoryKind,
    /// Bytes on disk.
    pub bytes: u64,
}

/// Something Storage can free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CleanupKind {
    /// Downloaded model files no Blueprint, LoRA or tool lists any more.
    OrphanedModels,
    /// Image-to-Prompt uploads no queued job reads.
    Uploads,
    /// Partial downloads nothing will resume, and old ones of paused downloads.
    PartialDownloads,
    /// Old copies a data folder move couldn't delete.
    MoveLeftovers,
    /// The ComfyUI archive kept so Reinstall needn't download it again.
    ComfyArchive,
}

/// One thing Storage can free, with what it would delete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageCleanup {
    /// What it is.
    pub kind: CleanupKind,
    /// Bytes it frees.
    pub bytes: u64,
    /// The files or folders it deletes, as the user should see them.
    pub items: Vec<String>,
}

/// The Storage view: space by category, what can be freed, and where the app keeps data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageReport {
    /// The library folder.
    pub library_path: String,
    /// Space by category (largest first).
    pub categories: Vec<StorageCategory>,
    /// Sum of the categories.
    pub total_bytes: u64,
    /// What can be freed now; only kinds with something to free.
    pub cleanups: Vec<StorageCleanup>,
    /// Every place "Remove all app data" deletes from.
    pub data_locations: Vec<String>,
}

/// What a clean-up did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    /// Files or folders deleted.
    pub removed: u32,
    /// Bytes freed.
    pub freed_bytes: u64,
    /// Ones that couldn't be deleted (in use, or no permission); they are offered again.
    pub failed: Vec<String>,
}

/// The category a top-level library entry belongs to.
fn category_of(name: &str) -> StorageCategoryKind {
    match name {
        "models" => StorageCategoryKind::Models,
        "runtimes" => StorageCategoryKind::Runtime,
        "gallery" | "previews" => StorageCategoryKind::Gallery,
        "downloads" => StorageCategoryKind::Downloads,
        "prompt-tools" => StorageCategoryKind::Uploads,
        _ => StorageCategoryKind::Other,
    }
}

/// Space by category for `library`, plus ComfyUI `external` trees kept outside it.
fn categories(library: &Path, external: &[PathBuf]) -> Vec<StorageCategory> {
    let mut out: Vec<StorageCategory> = Vec::new();
    let mut add = |kind, bytes| match out.iter_mut().find(|c| c.kind == kind) {
        Some(c) => c.bytes += bytes,
        None => out.push(StorageCategory { kind, bytes }),
    };
    // The user's own folders (a home-folder library's `downloads`) aren't counted.
    for name in MIGRATE_NAMES {
        if let Some(entry) = app_paths::library_entry(library, name) {
            add(category_of(name), scan::tree_size(&entry));
        }
    }
    for tree in external {
        add(StorageCategoryKind::Runtime, scan::tree_size(tree));
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.bytes));
    out
}

/// The OS folders this app's data hangs off.
fn app_bases(app: &AppHandle) -> Result<wipe::Bases, String> {
    let path = app.path();
    Ok(wipe::Bases {
        roaming: path.data_dir().map_err(|e| e.to_string())?,
        local: path.local_data_dir().map_err(|e| e.to_string())?,
        short_home: comfy::short_tree_home(),
    })
}

/// `path` as the user should see it (relative to `base` when inside it).
fn shown(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// A file or folder a clean-up deletes.
struct Doomed {
    path: PathBuf,
    bytes: u64,
    label: String,
}

/// Partial downloads that may go, with the sidecar of each.
fn stale_partials(app: &AppHandle, library: &Path) -> Result<Vec<Doomed>, String> {
    let (active, paused) = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let keys = |statuses: &[DownloadStatus]| -> Result<HashSet<String>, String> {
            Ok(download_manager::download_dests(&db, statuses)?
                .iter()
                .map(|p| scan::path_key(p))
                .collect())
        };
        (
            keys(&[DownloadStatus::Queued, DownloadStatus::Running])?,
            keys(&[DownloadStatus::Paused])?,
        )
    };
    // Never the user's own Downloads (a home-folder library's `downloads`): its `.part`
    // files are a browser's.
    let mut parts = Vec::new();
    for name in ["models", "downloads"] {
        if let Some(entry) = app_paths::library_entry(library, name) {
            parts.extend(scan::part_files(&entry));
        }
    }
    Ok(
        scan::stale_parts(parts, &active, &paused, SystemTime::now())
            .into_iter()
            .flat_map(|p| {
                let label = shown(&p.part, library);
                let [part, meta] = p.paths();
                [
                    Doomed {
                        path: part,
                        bytes: p.bytes,
                        label,
                    },
                    Doomed {
                        path: meta,
                        bytes: 0,
                        label: String::new(),
                    },
                ]
            })
            .collect(),
    )
}

/// True while a ComfyUI install or reinstall is queued, running or paused.
fn runtime_install_unfinished(app: &AppHandle) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    Ok(db
        .list_download_jobs_by_status(&[
            DownloadStatus::Queued,
            DownloadStatus::Running,
            DownloadStatus::Paused,
        ])?
        .iter()
        .any(|job| job.spec.kind() == DownloadKind::Runtime))
}

/// What `kind` would delete right now.
fn doomed(app: &AppHandle, kind: CleanupKind, library: &Path) -> Result<Vec<Doomed>, String> {
    let file = |path: PathBuf, label: String| Doomed {
        bytes: scan::tree_size(&path),
        path,
        label,
    };
    Ok(match kind {
        CleanupKind::OrphanedModels => {
            let models = comfy::models_dir(app)?;
            model_uninstall::orphaned_models(app)?
                .into_iter()
                .map(|o| Doomed {
                    path: models.join(&o.rel),
                    bytes: o.bytes,
                    label: o.rel,
                })
                .collect()
        }
        CleanupKind::Uploads => prompt_tools::leftover_uploads(app)?
            .into_iter()
            .map(|p| {
                let label = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                file(p, label)
            })
            .collect(),
        CleanupKind::PartialDownloads => stale_partials(app, library)?,
        CleanupKind::MoveLeftovers => {
            let locator = app_paths::locator_dir(app)?;
            app_paths::move_leftovers(&locator, library)
                .into_iter()
                .map(|p| {
                    let label = p.display().to_string();
                    file(p, label)
                })
                .collect()
        }
        CleanupKind::ComfyArchive => {
            if runtime_install_unfinished(app)? {
                Vec::new()
            } else {
                comfy::kept_portable_archive(app)
                    .into_iter()
                    .map(|p| {
                        let label = shown(&p, library);
                        file(p, label)
                    })
                    .collect()
            }
        }
    })
}

const ALL_CLEANUPS: [CleanupKind; 5] = [
    CleanupKind::OrphanedModels,
    CleanupKind::PartialDownloads,
    CleanupKind::MoveLeftovers,
    CleanupKind::ComfyArchive,
    CleanupKind::Uploads,
];

/// The Storage view for the open library.
///
/// # Errors
/// When the library or the app's folders can't be found or read.
pub fn report(app: &AppHandle) -> Result<StorageReport, String> {
    let library = app_paths::app_data_dir(app)?;
    let bases = app_bases(app)?;
    let plan = wipe::plan(&bases);
    let external = comfy::external_portable_trees(
        &library.join("runtimes").join(comfy::ENGINE),
        bases.short_home.clone(),
    );
    let categories = categories(&library, &external);
    let mut cleanups = Vec::new();
    for kind in ALL_CLEANUPS {
        let doomed = match doomed(app, kind, &library) {
            Ok(d) => d,
            Err(e) => {
                log::warn!("storage: couldn't check {kind:?}: {e}");
                continue;
            }
        };
        if doomed.is_empty() {
            continue;
        }
        cleanups.push(StorageCleanup {
            kind,
            bytes: doomed.iter().map(|d| d.bytes).sum(),
            items: doomed
                .into_iter()
                .filter(|d| !d.label.is_empty())
                .map(|d| d.label)
                .collect(),
        });
    }
    Ok(StorageReport {
        library_path: library.to_string_lossy().into_owned(),
        total_bytes: categories.iter().map(|c| c.bytes).sum(),
        categories,
        cleanups,
        data_locations: plan
            .locations()
            .into_iter()
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    })
}

/// Delete each of `doomed`, going on past failures.
fn remove_doomed(doomed: Vec<Doomed>) -> CleanupResult {
    let mut result = CleanupResult::default();
    for d in doomed {
        match app_paths::remove_path(&d.path) {
            Ok(()) => {
                if !d.label.is_empty() {
                    result.removed += 1;
                }
                result.freed_bytes += d.bytes;
            }
            Err(e) => {
                log::warn!("storage: couldn't delete {}: {e}", d.path.display());
                if !d.label.is_empty() {
                    result.failed.push(d.label);
                }
            }
        }
    }
    result
}

/// Free what `kind` names.
///
/// # Errors
/// While the data folder moves, while a ComfyUI install runs (for the archive), or when the
/// library can't be read. Files that can't be deleted are no error: they are listed in
/// [`CleanupResult::failed`].
pub fn clean(app: &AppHandle, kind: CleanupKind) -> Result<CleanupResult, String> {
    relocating::ensure_not_relocating()?;
    let library = app_paths::app_data_dir(app)?;
    match kind {
        CleanupKind::OrphanedModels => {
            let before = model_uninstall::orphaned_models(app)?;
            let summary = model_uninstall::remove_orphaned_models(app)?;
            Ok(CleanupResult {
                removed: summary.removed,
                freed_bytes: before
                    .iter()
                    .filter(|o| !summary.failed.contains(&o.rel))
                    .map(|o| o.bytes)
                    .sum(),
                failed: summary.failed,
            })
        }
        CleanupKind::ComfyArchive if runtime_install_unfinished(app)? => Err(
            "ComfyUI is being installed. Let it finish (or cancel it in Downloads), then try again."
                .into(),
        ),
        CleanupKind::MoveLeftovers => {
            let result = remove_doomed(doomed(app, kind, &library)?);
            app_paths::forget_move_leftovers(&app_paths::locator_dir(app)?, &library);
            Ok(result)
        }
        _ => Ok(remove_doomed(doomed(app, kind, &library)?)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn categories_group_every_library_entry() {
        let base = std::env::temp_dir().join(format!(
            "oga-storage-categories-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let put = |rel: &str, n: usize| {
            let p = base.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, vec![0u8; n]).unwrap();
        };
        put("library/models/unet/a.safetensors", 100);
        put("library/gallery/a.png", 10);
        put("library/previews/a.webp", 5);
        put("library/open-gen-studio.db", 3);
        put("library/prompt-tools/upload_x.png", 2);
        put("library/not-ours.txt", 1000);
        put("short/cui-1/python.exe", 40);

        let cats = categories(&base.join("library"), &[base.join("short").join("cui-1")]);
        let bytes = |kind| cats.iter().find(|c| c.kind == kind).unwrap().bytes;
        assert_eq!(bytes(StorageCategoryKind::Models), 100);
        assert_eq!(bytes(StorageCategoryKind::Runtime), 40);
        assert_eq!(bytes(StorageCategoryKind::Gallery), 15);
        assert_eq!(bytes(StorageCategoryKind::Uploads), 2);
        assert_eq!(bytes(StorageCategoryKind::Downloads), 0);
        // Files the app didn't make aren't counted.
        assert_eq!(bytes(StorageCategoryKind::Other), 3);
        assert_eq!(cats[0].kind, StorageCategoryKind::Models, "largest first");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn every_library_entry_has_a_category() {
        for name in MIGRATE_NAMES {
            let kind = category_of(name);
            if name.starts_with("open-gen-studio.db") || name.ends_with(".json") {
                assert_eq!(kind, StorageCategoryKind::Other, "{name}");
            }
        }
        assert_eq!(category_of("models"), StorageCategoryKind::Models);
        assert_eq!(category_of("runtimes"), StorageCategoryKind::Runtime);
    }
}
