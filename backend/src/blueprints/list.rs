use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter};

use crate::download;
use crate::model_assets::{InstalledModels, KnownFile};
use crate::model_uninstall::{PackFiles, PackRef};
use crate::providers::{self, ProviderKind};

use super::cache::{cached_remote_size, probe_remote_size, save_remote_size_cache};
use super::crud::read_manifest;
use super::install::{model_is_ready, model_rel_path};
use super::paths::{official_dir, official_ref, path_for_asset_protocol, user_dir};
use super::types::{Blueprint, BlueprintProgress, ManifestFile};

static SIZE_PROBE_BUSY: AtomicBool = AtomicBool::new(false);
static SIZE_PROBE_PENDING: AtomicBool = AtomicBool::new(false);

/// List Official + user blueprints (`probe_remote` runs HEAD/Range size probes).
///
/// When a Mine pack and an Official one share an id, both are listed: the Mine pack keeps
/// the plain id and the Official one is listed as `official@<id>` (see `paths::official_ref`).
pub fn list_blueprints(app: &AppHandle, probe_remote: bool) -> Result<Vec<Blueprint>, String> {
    let installed = InstalledModels::load(app)?;
    let official = official_dir(app).map(|d| scan_root(&d)).unwrap_or_default();
    let user = user_dir(app).map(|d| scan_root(&d)).unwrap_or_default();

    let mut merged: Vec<Blueprint> = list_entries(official, user)
        .into_iter()
        .map(|entry| read_blueprint(entry, &installed, probe_remote))
        .collect();
    merged.sort_by(|a, b| {
        let by_name = a.name.to_lowercase().cmp(&b.name.to_lowercase());
        if by_name != std::cmp::Ordering::Equal {
            return by_name;
        }
        let by_source = match (a.source.as_str(), b.source.as_str()) {
            ("user", "official") => std::cmp::Ordering::Less,
            ("official", "user") => std::cmp::Ordering::Greater,
            _ => std::cmp::Ordering::Equal,
        };
        by_source.then_with(|| a.id.cmp(&b.id))
    });
    Ok(merged)
}

/// Every downloadable model file an Official or Mine Blueprint names, for the install
/// ledger's one-time back-fill. Entries with an unsafe path are left out.
pub(crate) fn download_files(app: &AppHandle) -> Vec<KnownFile> {
    let official = official_dir(app).map(|d| scan_root(&d)).unwrap_or_default();
    let user = user_dir(app).map(|d| scan_root(&d)).unwrap_or_default();
    official
        .into_iter()
        .chain(user)
        .flat_map(|(_, manifest)| manifest.models)
        .filter(|m| !m.url.trim().is_empty())
        .filter_map(|m| {
            Some(KnownFile {
                rel: model_rel_path(&m).ok()?,
                url: m.url,
            })
        })
        .collect()
}

/// Every listed Blueprint (by its list id) with all its model files, for the uninstall
/// protect set. A pack with an entry that could point outside the library is left out: it
/// can never be installed, so it protects nothing.
pub(crate) fn pack_files(app: &AppHandle) -> Vec<PackFiles> {
    let official = official_dir(app).map(|d| scan_root(&d)).unwrap_or_default();
    let user = user_dir(app).map(|d| scan_root(&d)).unwrap_or_default();
    list_entries(official, user)
        .into_iter()
        .filter_map(|entry| {
            let files = entry
                .manifest
                .models
                .iter()
                .map(|m| {
                    Ok(KnownFile {
                        rel: model_rel_path(m)?,
                        url: m.url.clone(),
                    })
                })
                .collect::<Result<Vec<_>, String>>()
                .ok()?;
            Some(PackFiles {
                pack: PackRef::Blueprint(entry.id),
                files,
            })
        })
        .collect()
}

/// A valid pack found on disk, ready to be turned into a list row.
struct ListEntry {
    /// Id the rest of the app uses for this row (plain, or `official@<id>`).
    id: String,
    source: &'static str,
    dir: PathBuf,
    manifest: ManifestFile,
}

/// Every valid pack from both sides. Nothing is hidden on an id clash: the Mine pack keeps
/// the plain id (as loads do) and the Official copy gets its `official@` id.
fn list_entries(
    official: Vec<(PathBuf, ManifestFile)>,
    user: Vec<(PathBuf, ManifestFile)>,
) -> Vec<ListEntry> {
    let user_ids: HashSet<String> = user.iter().map(|(_, m)| m.id.clone()).collect();
    let official = official.into_iter().map(|(dir, manifest)| {
        let id = if user_ids.contains(&manifest.id) {
            official_ref(&manifest.id)
        } else {
            manifest.id.clone()
        };
        ListEntry {
            id,
            source: "official",
            dir,
            manifest,
        }
    });
    let user = user.into_iter().map(|(dir, manifest)| ListEntry {
        id: manifest.id.clone(),
        source: "user",
        dir,
        manifest,
    });
    official.chain(user).collect()
}

/// Valid pack folders under `root`, checked with the same `read_manifest` every load uses.
/// A folder that fails the check is left out and logged, so no row appears that can't be
/// opened or deleted. `_template` folders are skipped quietly.
fn scan_root(root: &Path) -> Vec<(PathBuf, ManifestFile)> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.join("manifest.json").is_file() {
            continue;
        }
        let Some(folder) = path.file_name().and_then(|s| s.to_str()) else {
            log::warn!(
                "skipping blueprint {}: folder name is not UTF-8",
                path.display()
            );
            continue;
        };
        if folder.starts_with('_') {
            continue;
        }
        match read_manifest(&path, folder) {
            Ok(manifest) => out.push((path.clone(), manifest)),
            Err(e) => log::warn!("skipping blueprint {}: {e}", path.display()),
        }
    }
    out
}

/// Kick a background size probe; emits `blueprints://probe` + `blueprints://sizes`.
pub fn enqueue_size_probe(app: &AppHandle) {
    if SIZE_PROBE_BUSY.swap(true, Ordering::SeqCst) {
        // Another probe is running (e.g. token saved mid-check) - rerun when it finishes.
        SIZE_PROBE_PENDING.store(true, Ordering::SeqCst);
        return;
    }
    SIZE_PROBE_PENDING.store(false, Ordering::SeqCst);
    let _ = app.emit(
        "blueprints://probe",
        BlueprintProgress {
            blueprint_id: String::new(),
            stage: "start".into(),
            message: "Checking remote file sizes…".into(),
            model_index: 0,
            model_total: 0,
            filename: None,
            downloaded: None,
            total: None,
        },
    );
    let app_bg = app.clone();
    std::thread::spawn(move || {
        let result = list_blueprints(&app_bg, true);
        match result {
            Ok(list) => {
                save_remote_size_cache(&app_bg);
                let _ = app_bg.emit("blueprints://sizes", &list);
                let _ = app_bg.emit(
                    "blueprints://probe",
                    BlueprintProgress {
                        blueprint_id: String::new(),
                        stage: "done".into(),
                        message: "Remote file sizes updated".into(),
                        model_index: 0,
                        model_total: 0,
                        filename: None,
                        downloaded: None,
                        total: None,
                    },
                );
            }
            Err(err) => {
                let _ = app_bg.emit(
                    "blueprints://probe",
                    BlueprintProgress {
                        blueprint_id: String::new(),
                        stage: "error".into(),
                        message: err,
                        model_index: 0,
                        model_total: 0,
                        filename: None,
                        downloaded: None,
                        total: None,
                    },
                );
            }
        }
        SIZE_PROBE_BUSY.store(false, Ordering::SeqCst);
        if SIZE_PROBE_PENDING.swap(false, Ordering::SeqCst) {
            enqueue_size_probe(&app_bg);
        }
    });
}

fn read_blueprint(entry: ListEntry, installed: &InstalledModels, probe_remote: bool) -> Blueprint {
    let ListEntry {
        id,
        source,
        dir,
        manifest,
    } = entry;
    let mut models_ready = 0usize;
    let mut local_size_bytes = 0u64;
    let mut remote_sizes: Vec<u64> = Vec::new();
    let mut requires_hf_token = false;
    let mut requires_civitai_token = false;

    for model in &manifest.models {
        // An entry that could point outside the library has no local file.
        local_size_bytes += model_rel_path(model)
            .ok()
            .and_then(|rel| download::local_file_len(&installed.root().join(rel)))
            .unwrap_or(0);
        if model_is_ready(model, installed) {
            models_ready += 1;
        }

        if !model.url.trim().is_empty()
            && matches!(providers::detect(&model.url), ProviderKind::CivitAi)
        {
            requires_civitai_token = true;
        }

        let gated = if model.gated {
            true
        } else if probe_remote && !model.url.trim().is_empty() {
            download::url_is_gated(&model.url)
        } else {
            false
        };
        if gated {
            requires_hf_token = true;
        }

        if model.url.trim().is_empty() {
            continue;
        }

        // Remote sizes are for showing the download size only, never for readiness.
        let remote = if probe_remote {
            probe_remote_size(&model.url)
        } else {
            cached_remote_size(&model.url)
        };
        if let Some(remote) = remote {
            remote_sizes.push(remote);
        }
    }

    // Only expose a total when every downloadable model has a known size.
    // Partial sums (e.g. gated HF files failing HEAD without a token) looked like
    // a complete blueprint total and disagreed with live download Content-Length.
    let downloadable = manifest
        .models
        .iter()
        .filter(|m| !m.url.trim().is_empty())
        .count();
    let total_size_bytes = if downloadable > 0 && remote_sizes.len() == downloadable {
        Some(remote_sizes.iter().sum())
    } else {
        None
    };

    let thumbnail_path = crate::thumbnails::find_in_dir(&dir).map(path_for_asset_protocol);

    Blueprint {
        id,
        name: manifest.name,
        category: manifest.category,
        description: manifest.description,
        arch: manifest.arch,
        runtime: manifest.runtime,
        source: source.into(),
        minimum_vram_gb: manifest.minimum_vram_gb,
        model_count: manifest.models.len() as u32,
        models_ready: models_ready as u32,
        total_size_bytes,
        local_size_bytes,
        dir: path_for_asset_protocol(dir),
        thumbnail_path,
        requires_hf_token,
        requires_civitai_token,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_packs::tests::temp_root;

    fn add_recipe(root: &Path, folder: &str, manifest_id: &str, name: &str) {
        let dir = root.join(folder);
        fs::create_dir_all(&dir).unwrap();
        let manifest = serde_json::json!({
            "id": manifest_id,
            "name": name,
            "category": "image",
            "runtime": "comfyui",
            "arch": "flux",
        });
        fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    }

    #[test]
    fn mine_and_official_with_the_same_id_are_both_listed_and_loadable() {
        let root = temp_root("bp-list-clash");
        let (user, official) = (root.join("user"), root.join("official"));
        add_recipe(&official, "flux-dev", "flux-dev", "Flux Dev (Official)");
        add_recipe(&official, "z-image", "z-image", "Z-Image");
        add_recipe(&user, "flux-dev", "flux-dev", "Flux Dev (Mine)");

        let entries = list_entries(scan_root(&official), scan_root(&user));
        let mut rows: Vec<(String, &str, String)> = entries
            .iter()
            .map(|e| (e.id.clone(), e.source, e.manifest.name.clone()))
            .collect();
        rows.sort();
        assert_eq!(
            rows,
            vec![
                ("flux-dev".into(), "user", "Flux Dev (Mine)".into()),
                (
                    "official@flux-dev".into(),
                    "official",
                    "Flux Dev (Official)".into()
                ),
                ("z-image".into(), "official", "Z-Image".into()),
            ]
        );

        // Every listed id loads the same pack the list showed.
        for entry in &entries {
            let found = super::super::crud::locate_in(Some(&user), Some(&official), &entry.id)
                .unwrap_or_else(|e| panic!("{}: {e}", entry.id));
            assert_eq!(found.source, entry.source, "{}", entry.id);
            assert_eq!(found.manifest.name, entry.manifest.name, "{}", entry.id);
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn list_and_load_skip_the_same_broken_packs() {
        let root = temp_root("bp-list-ghost");
        let (user, official) = (root.join("user"), root.join("official"));
        // Renamed folder: manifest id no longer matches.
        add_recipe(&user, "renamed", "old-name", "Renamed");
        // Not a recipe (no arch) and unreadable JSON.
        fs::create_dir_all(user.join("no-arch")).unwrap();
        fs::write(
            user.join("no-arch").join("manifest.json"),
            r#"{"id":"no-arch","name":"x","category":"image","runtime":"comfyui"}"#,
        )
        .unwrap();
        fs::create_dir_all(user.join("broken")).unwrap();
        fs::write(user.join("broken").join("manifest.json"), "{ not json").unwrap();
        // Template folder.
        add_recipe(&user, "_example", "_example", "Example");
        // A broken Mine copy must not hide a good Official pack with the same id.
        add_recipe(&official, "shared", "shared", "Shared (Official)");
        fs::create_dir_all(user.join("shared")).unwrap();
        fs::write(user.join("shared").join("manifest.json"), "oops").unwrap();

        let entries = list_entries(scan_root(&official), scan_root(&user));
        let ids: Vec<&str> = entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["shared"]);

        for id in ["renamed", "old-name", "no-arch", "broken", "_example"] {
            assert!(
                super::super::crud::locate_in(Some(&user), Some(&official), id).is_err(),
                "{id} should not load"
            );
        }
        let shared = super::super::crud::locate_in(Some(&user), Some(&official), "shared").unwrap();
        assert_eq!(shared.source, "official");
        let _ = fs::remove_dir_all(&root);
    }
}
