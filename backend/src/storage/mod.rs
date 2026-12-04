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
//!
//! Upscalers, ControlNet and style reference models, the app's optional custom nodes, each
//! Prompt Tools model and the old one older builds installed are listed on their own
//! ([`StorageExtra`]): their catalogs always list their files, so they are never "unused",
//! and each one is removed by its Catalog row's Uninstall.

mod scan;
pub mod wipe;

use crate::app_paths::{self, MIGRATE_NAMES};
use crate::commands::AppState;
use crate::db::{DownloadKind, DownloadStatus};
use crate::download_manager::DownloadSpec;
use crate::model_assets::InstalledModels;
use crate::prompt_tools::PromptToolsModelId;
use crate::{comfy, download_manager, model_uninstall, prompt_tools, relocating, upscale};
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

/// An installed upscaler, ControlNet or style reference model, optional custom node or
/// Prompt Tools model, which Storage offers to uninstall (see the module docs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageExtra {
    /// Its Catalog row; `uninstall_catalog_row` removes it.
    pub spec: DownloadSpec,
    /// What it is called.
    pub name: String,
    /// Space its own files take. A file it shares (SUPIR's SDXL checkpoint) isn't counted,
    /// and Uninstall keeps that file while another pack needs it.
    pub bytes: u64,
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
    /// Installed upscalers, ControlNet and style reference models, optional custom nodes
    /// (a left-over SUPIR node, Ultimate SD Upscale, the ControlNet preprocessors,
    /// IP-Adapter), each Prompt Tools model and the old one, each with its own Uninstall.
    pub extras: Vec<StorageExtra>,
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

/// What Storage calls Prompt Tools model `model`.
fn prompt_tools_name(model: PromptToolsModelId) -> String {
    format!("Prompt Tools ({})", model.name())
}

/// The extras in the open library.
fn extras(app: &AppHandle) -> Result<Vec<StorageExtra>, String> {
    let installed = InstalledModels::load(app)?;
    Ok(extra_rows(
        &installed,
        |pin_id| upscale::managed_node_dir(app, pin_id),
        prompt_tools::legacy_node_dir(app),
    ))
}

/// The extras to list, given the ledger `installed` and where each managed custom node is
/// installed (`node_dir` by pin id, whether or not it is there; `None` without a ComfyUI):
/// - each upscaler whose weights are installed;
/// - the SUPIR node when it is on disk with no SUPIR model installed (a SUPIR model's own
///   Uninstall takes it otherwise);
/// - Ultimate SD Upscale when its node is on disk;
/// - each ControlNet or style reference row that is installed, or partly installed with a
///   download no installed row shares ([`crate::control_models::installed_entries`]);
/// - the ControlNet preprocessors and the IP-Adapter node when on disk (their weights live
///   in the node folder, so its size counts them);
/// - each Prompt Tools model whose recorded download is on disk;
/// - the old Prompt Tools model (Qwen3-VL) while any of its recorded weights, or its old
///   custom node (`legacy_node`, when on disk), is left.
fn extra_rows(
    installed: &InstalledModels,
    node_dir: impl Fn(&str) -> Option<PathBuf>,
    legacy_node: Option<PathBuf>,
) -> Vec<StorageExtra> {
    let on_disk = |pin_id: &str| node_dir(pin_id).filter(|dir| dir.exists());
    let models = installed.root();
    let mut rows: Vec<StorageExtra> = upscale::installed_models(installed)
        .into_iter()
        .map(|(entry, rel)| StorageExtra {
            spec: DownloadSpec::Upscale {
                id: entry.id.into(),
            },
            name: entry.name.into(),
            bytes: scan::tree_size(&models.join(rel)),
        })
        .collect();
    if let Some(dir) = on_disk(upscale::SUPIR_NODE_ID) {
        if upscale::supir_node_left_over(installed, true) {
            rows.push(StorageExtra {
                spec: DownloadSpec::Upscale {
                    id: upscale::SUPIR_NODE_ID.into(),
                },
                name: "SUPIR node".into(),
                bytes: scan::tree_size(&dir),
            });
        }
    }
    if let Some(dir) = on_disk(upscale::USDU_NODE_ID) {
        rows.push(StorageExtra {
            spec: DownloadSpec::Upscale {
                id: upscale::USDU_NODE_ID.into(),
            },
            name: "Ultimate SD Upscale".into(),
            bytes: scan::tree_size(&dir),
        });
    }
    // ControlNet and style reference models: installed rows and partial ones. A shared
    // encoder counts in the size of each installed row that lists it.
    for entry in crate::control_models::installed_entries(installed) {
        rows.push(StorageExtra {
            spec: DownloadSpec::ControlModel {
                id: entry.id.into(),
            },
            name: entry.name.into(),
            bytes: entry
                .files
                .iter()
                .filter(|f| installed.recorded_download(&f.rel_path()).is_some())
                .map(|f| scan::tree_size(&models.join(f.rel_path())))
                .sum(),
        });
    }
    for (id, name) in crate::control_models::custom_nodes() {
        if let Some(dir) = on_disk(id) {
            rows.push(StorageExtra {
                spec: DownloadSpec::CustomNode { id: (*id).into() },
                name: (*name).into(),
                bytes: scan::tree_size(&dir),
            });
        }
    }
    for model in PromptToolsModelId::ALL {
        let rel = model.rel_path();
        if installed.recorded_download(&rel).is_some() {
            rows.push(StorageExtra {
                spec: DownloadSpec::PromptTools {
                    provider: model.as_str().into(),
                },
                name: prompt_tools_name(model),
                bytes: scan::tree_size(&models.join(rel)),
            });
        }
    }
    let legacy_weights: u64 = prompt_tools::legacy_files(installed)
        .iter()
        .map(|rel| scan::tree_size(&models.join(rel)))
        .sum();
    let legacy_node = legacy_node.filter(|dir| dir.exists());
    if legacy_weights > 0 || legacy_node.is_some() {
        rows.push(StorageExtra {
            spec: DownloadSpec::PromptTools {
                provider: prompt_tools::LEGACY_PROVIDER_ID.into(),
            },
            name: prompt_tools::LEGACY_NAME.into(),
            bytes: legacy_weights + legacy_node.map_or(0, |dir| scan::tree_size(&dir)),
        });
    }
    rows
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
    let extras = extras(app).unwrap_or_else(|e| {
        log::warn!(
            "storage: couldn't list upscalers, ControlNet models, nodes and Prompt Tools: {e}"
        );
        Vec::new()
    });
    Ok(StorageReport {
        library_path: library.to_string_lossy().into_owned(),
        total_bytes: categories.iter().map(|c| c.bytes).sum(),
        categories,
        cleanups,
        extras,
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

    /// Download link of the upscale catalog file named `file`.
    fn upscale_url(file: &str) -> String {
        upscale::download_files()
            .into_iter()
            .find(|f| f.rel.ends_with(file))
            .unwrap()
            .url
    }

    /// Write `bytes` at `rel` under `root` and return the ledger row a download of it from
    /// `url` would have left.
    fn downloaded(root: &Path, rel: &str, url: &str, bytes: usize) -> crate::db::ModelAsset {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, vec![0u8; bytes]).unwrap();
        crate::db::ModelAsset {
            rel_path: rel.into(),
            url: url.into(),
            size: bytes as u64,
            sha256: None,
            completed_at: 1,
        }
    }

    #[test]
    fn extras_list_installed_upscalers_a_left_over_supir_node_and_prompt_tools() {
        let base = crate::user_packs::tests::temp_root("storage-extras");
        let models = base.join("models");
        let node = base.join("custom_nodes").join("ComfyUI-SUPIR");
        let sr_url = upscale_url("4x-UltraSharp.pth");
        let qwen = PromptToolsModelId::Qwen9B.known_file();
        let qwen_rel = crate::db::asset_key(qwen.rel.to_str().unwrap()).unwrap();
        let rows = vec![
            downloaded(&models, "upscale_models/4x-UltraSharp.pth", &sr_url, 40),
            downloaded(&models, &qwen_rel, &qwen.url, 70),
        ];
        let installed = InstalledModels::new(models.clone(), rows.clone());

        let nodes = |pin_id: &str| (pin_id == "supir").then(|| node.clone());
        // No SUPIR node on disk yet.
        let extras = extra_rows(&installed, nodes, None);
        let listed: Vec<(&str, u64)> = extras.iter().map(|e| (e.name.as_str(), e.bytes)).collect();
        assert_eq!(
            listed,
            vec![("4x UltraSharp", 40), ("Prompt Tools (Qwen3.5 9B)", 70)],
            "only the installed Prompt Tools model is listed"
        );
        assert_eq!(
            extras[0].spec,
            DownloadSpec::Upscale {
                id: "4x-ultrasharp".into()
            }
        );
        assert_eq!(
            extras[1].spec,
            DownloadSpec::PromptTools {
                provider: "qwen3.5-9b".into()
            }
        );

        // A SUPIR node with no SUPIR model is a left-over, listed with its size.
        fs::create_dir_all(&node).unwrap();
        fs::write(node.join("nodes.py"), vec![0u8; 5]).unwrap();
        let extras = extra_rows(&installed, nodes, None);
        let node_row = extras
            .iter()
            .find(|e| e.spec == DownloadSpec::Upscale { id: "supir".into() })
            .expect("left-over SUPIR node listed");
        assert_eq!(node_row.bytes, 5);

        // With a SUPIR model installed the node is part of it: only the model is listed.
        let supir_url = upscale_url("SUPIR-v0Q_fp16.safetensors");
        let mut with_supir = rows;
        with_supir.push(downloaded(
            &models,
            "checkpoints/SUPIR-v0Q_fp16.safetensors",
            &supir_url,
            9,
        ));
        let installed = InstalledModels::new(models.clone(), with_supir);
        let ids: Vec<String> = extra_rows(&installed, nodes, None)
            .into_iter()
            .filter_map(|e| match e.spec {
                DownloadSpec::Upscale { id } => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(ids, vec!["4x-ultrasharp", "supir-v0q"]);

        // Nothing installed, no ComfyUI: nothing listed.
        let empty = InstalledModels::empty(&base.join("nothing"));
        assert!(extra_rows(&empty, |_| None, None).is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn extras_list_both_prompt_tools_models_each_with_its_own_uninstall() {
        let base = crate::user_packs::tests::temp_root("storage-extra-qwen35");
        let models = base.join("models");
        let rows: Vec<crate::db::ModelAsset> = PromptToolsModelId::ALL
            .into_iter()
            .zip([9, 4])
            .map(|(model, bytes)| {
                let f = model.known_file();
                let rel = crate::db::asset_key(f.rel.to_str().unwrap()).unwrap();
                downloaded(&models, &rel, &f.url, bytes)
            })
            .collect();
        let installed = InstalledModels::new(models, rows);
        let listed: Vec<(DownloadSpec, String, u64)> = extra_rows(&installed, |_| None, None)
            .into_iter()
            .map(|e| (e.spec, e.name, e.bytes))
            .collect();
        let tools = |provider: &str| DownloadSpec::PromptTools {
            provider: provider.into(),
        };
        assert_eq!(
            listed,
            vec![
                (tools("qwen3.5-9b"), "Prompt Tools (Qwen3.5 9B)".into(), 9),
                (tools("qwen3.5-4b"), "Prompt Tools (Qwen3.5 4B)".into(), 4),
            ]
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn the_old_prompt_tools_model_is_listed_while_any_of_it_is_left() {
        let base = crate::user_packs::tests::temp_root("storage-extra-qwenvl");
        let models = base.join("models");
        let old_node = base.join("custom_nodes").join("ComfyUI-QwenVL");
        let old = |bytes: usize| {
            vec![
                downloaded(
                    &models,
                    "LLM/Qwen-VL/Qwen3-VL-8B-Instruct/config.json",
                    "https://huggingface.co/Qwen/Qwen3-VL-8B-Instruct/resolve/x/config.json",
                    bytes,
                ),
                downloaded(
                    &models,
                    "LLM/Qwen-VL/Qwen3-VL-8B-Instruct/model-00001-of-00004.safetensors",
                    "https://huggingface.co/Qwen/Qwen3-VL-8B-Instruct/resolve/x/m.safetensors",
                    bytes * 10,
                ),
            ]
        };
        let installed = InstalledModels::new(models.clone(), old(3));
        let tools_old = DownloadSpec::PromptTools {
            provider: prompt_tools::LEGACY_PROVIDER_ID.into(),
        };

        // The old weights: one row, with their size, never as two models.
        let listed: Vec<(DownloadSpec, String, u64)> = extra_rows(&installed, |_| None, None)
            .into_iter()
            .map(|e| (e.spec, e.name, e.bytes))
            .collect();
        assert_eq!(
            listed,
            vec![(tools_old.clone(), prompt_tools::LEGACY_NAME.into(), 33)]
        );

        // The old node counts too, and keeps the row once the weights are gone.
        fs::create_dir_all(&old_node).unwrap();
        fs::write(old_node.join("nodes.py"), vec![0u8; 2]).unwrap();
        let extras = extra_rows(&installed, |_| None, Some(old_node.clone()));
        assert_eq!(extras[0].bytes, 35);
        fs::remove_dir_all(models.join("LLM")).unwrap();
        let extras = extra_rows(&installed, |_| None, Some(old_node.clone()));
        assert_eq!(extras.len(), 1);
        assert_eq!((extras[0].spec.clone(), extras[0].bytes), (tools_old, 2));

        // Nothing left: no row.
        fs::remove_dir_all(&old_node).unwrap();
        assert!(extra_rows(&installed, |_| None, Some(old_node)).is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn extras_list_each_optional_node_that_is_on_disk() {
        let base = crate::user_packs::tests::temp_root("storage-extra-nodes");
        let custom_nodes = base.join("custom_nodes");
        let dir =
            |pin_id: &str| crate::pins::node_pin(pin_id).map(|pin| custom_nodes.join(pin.folder));
        let installed = InstalledModels::empty(&base.join("models"));
        // ComfyUI is there but none of the nodes is: nothing to list.
        assert!(extra_rows(&installed, dir, None).is_empty());

        for (pin_id, bytes) in [("usdu", 3), ("controlnet_aux", 11), ("ipadapter", 7)] {
            let node = dir(pin_id).unwrap();
            fs::create_dir_all(&node).unwrap();
            fs::write(node.join("nodes.py"), vec![0u8; bytes]).unwrap();
        }
        let listed: Vec<(DownloadSpec, String, u64)> = extra_rows(&installed, dir, None)
            .into_iter()
            .map(|e| (e.spec, e.name, e.bytes))
            .collect();
        assert_eq!(
            listed,
            vec![
                (
                    DownloadSpec::Upscale { id: "usdu".into() },
                    "Ultimate SD Upscale".into(),
                    3
                ),
                (
                    DownloadSpec::CustomNode {
                        id: "controlnet_aux".into()
                    },
                    "ControlNet preprocessors".into(),
                    11
                ),
                (
                    DownloadSpec::CustomNode {
                        id: "ipadapter".into()
                    },
                    "IP-Adapter node".into(),
                    7
                ),
            ]
        );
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
