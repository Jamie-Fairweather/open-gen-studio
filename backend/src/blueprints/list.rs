use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::AppHandle;
use tauri_specta::Event;

use crate::download;
use crate::ipc::CatalogOrigin;
use crate::model_assets::{InstalledModels, KnownFile};
use crate::model_uninstall::{PackFiles, PackRef};
use crate::providers::{self, ProviderKind};

use super::cache::{
    cached_remote_size, probe_remote_size, remote_size_due, save_probe_caches, size_probe_wanted,
};
use super::choice;
use super::crud::read_manifest;
use super::install::{model_is_ready, model_rel_path};
use super::paths::{official_dir, official_ref, path_for_asset_protocol, user_dir};
use super::types::{
    Blueprint, BlueprintProbe, BlueprintSizes, ManifestFile, ModelEntry, ProbeStage,
};

static SIZE_PROBE_BUSY: AtomicBool = AtomicBool::new(false);
static SIZE_PROBE_PENDING: AtomicBool = AtomicBool::new(false);

/// List Official + user blueprints. Without `probe_remote` it never touches the network
/// (sizes and gated answers come from the saved caches); with it, cache misses are probed.
///
/// When a Mine pack and an Official one share an id, both are listed: the Mine pack keeps
/// the plain id and the Official one is listed as `official@<id>` (see `paths::official_ref`).
pub fn list_blueprints(app: &AppHandle, probe_remote: bool) -> Result<Vec<Blueprint>, String> {
    let installed = InstalledModels::load(app)?;
    let mut merged: Vec<Blueprint> = listed(app, Some(&installed))
        .into_iter()
        .map(|entry| read_blueprint(entry, &installed, probe_remote))
        .collect();
    merged.sort_by(|a, b| {
        let by_name = a.name.to_lowercase().cmp(&b.name.to_lowercase());
        if by_name != std::cmp::Ordering::Equal {
            return by_name;
        }
        // Mine before Official on a name tie.
        let by_source = b.source.cmp(&a.source);
        by_source.then_with(|| a.id.cmp(&b.id))
    });
    Ok(merged)
}

/// Every listed pack from both sides, each model pointed at the file this machine uses
/// (as [`super::crud::locate`] does), `installed` telling which files are installed.
fn listed(app: &AppHandle, installed: Option<&InstalledModels>) -> Vec<ListEntry> {
    let official = official_dir(app).map(|d| scan_root(&d)).unwrap_or_default();
    let user = user_dir(app).map(|d| scan_root(&d)).unwrap_or_default();
    let mut entries = list_entries(official, user);
    choice::choose_for_machine(app, entries.iter_mut().map(|e| &mut e.manifest), installed);
    entries
}

/// Every downloadable model file an Official or Mine Blueprint names (each model's smaller
/// alternatives included), for the install ledger's one-time back-fill. Entries with an
/// unsafe path are left out.
pub(crate) fn download_files(app: &AppHandle) -> Vec<KnownFile> {
    let official = official_dir(app).map(|d| scan_root(&d)).unwrap_or_default();
    let user = user_dir(app).map(|d| scan_root(&d)).unwrap_or_default();
    official
        .into_iter()
        .chain(user)
        .flat_map(|(_, manifest)| manifest.models)
        .flat_map(|m| m.every_file().collect::<Vec<_>>())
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
///
/// Each model counts with the file this machine uses (the pack is installed when those
/// are), so an alternative no pack picks reads as unused.
pub(crate) fn pack_files(app: &AppHandle) -> Vec<PackFiles> {
    let installed = InstalledModels::load(app)
        .inspect_err(|e| log::warn!("uninstall: couldn't read the install ledger: {e}"))
        .ok();
    packs_of(listed(app, installed.as_ref()))
}

/// [`pack_files`] for the Blueprints in the `official` and `user` folders (either may be
/// missing). No machine pick is made, so each model counts with its standard file.
#[cfg(test)]
pub(crate) fn pack_files_in(official: Option<&Path>, user: Option<&Path>) -> Vec<PackFiles> {
    let official = official.map(scan_root).unwrap_or_default();
    let user = user.map(scan_root).unwrap_or_default();
    packs_of(list_entries(official, user))
}

/// The protect-set row for each of `entries`, leaving out a pack with an unsafe path.
fn packs_of(entries: Vec<ListEntry>) -> Vec<PackFiles> {
    entries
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
    source: CatalogOrigin,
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
            source: CatalogOrigin::Official,
            dir,
            manifest,
        }
    });
    let user = user.into_iter().map(|(dir, mut manifest)| {
        manifest.drop_official_only();
        ListEntry {
            id: manifest.id.clone(),
            source: CatalogOrigin::Mine,
            dir,
            manifest,
        }
    });
    official.chain(user).collect()
}

/// Valid pack folders under `root`, checked with the same `read_manifest` every load uses.
/// A folder that fails the check is left out and logged, so no row appears that can't be
/// opened or deleted. `_template` folders are skipped quietly.
fn scan_root(root: &Path) -> Vec<(PathBuf, ManifestFile)> {
    scan_root_with_failures(root).0
}

/// [`scan_root`], plus the pack folders it left out because they couldn't be read.
fn scan_root_with_failures(root: &Path) -> (Vec<(PathBuf, ManifestFile)>, Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return (Vec::new(), Vec::new());
    };
    let mut out = Vec::new();
    let mut failed = Vec::new();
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
            failed.push(path);
            continue;
        };
        if folder.starts_with('_') {
            continue;
        }
        match read_manifest(&path, folder) {
            Ok(manifest) => out.push((path.clone(), manifest)),
            Err(e) => {
                log::warn!("skipping blueprint {}: {e}", path.display());
                failed.push(path);
            }
        }
    }
    (out, failed)
}

/// Blueprint folders that couldn't be read, or the Official folder when it can't be found.
/// Their models are missing from [`pack_files`], so a clean-up that deletes the files no
/// pack lists must not run while this is non-empty.
pub(crate) fn unreadable_packs(app: &AppHandle) -> Vec<String> {
    let official = match official_dir(app) {
        Ok(dir) => dir,
        Err(e) => return vec![e],
    };
    let user = match user_dir(app) {
        Ok(dir) => dir,
        Err(e) => return vec![e],
    };
    scan_root_with_failures(&official)
        .1
        .into_iter()
        .chain(scan_root_with_failures(&user).1)
        .map(|p| p.display().to_string())
        .collect()
}

/// Kick a background size probe; emits `blueprints://probe` + `blueprints://sizes`.
///
/// Only runs when some Blueprint model still needs a network check (an unknown size or
/// gated answer that isn't waiting after a failure). With the saved caches warm it sends
/// nothing and emits nothing: the list the caller already has is complete.
pub fn enqueue_size_probe(app: &AppHandle) {
    if SIZE_PROBE_BUSY.swap(true, Ordering::SeqCst) {
        // Another probe is running (e.g. token saved mid-check) - rerun when it finishes.
        SIZE_PROBE_PENDING.store(true, Ordering::SeqCst);
        return;
    }
    SIZE_PROBE_PENDING.store(false, Ordering::SeqCst);
    let app_bg = app.clone();
    std::thread::spawn(move || {
        if remote_probe_needed(&app_bg) {
            run_size_probe(&app_bg);
        }
        SIZE_PROBE_BUSY.store(false, Ordering::SeqCst);
        if SIZE_PROBE_PENDING.swap(false, Ordering::SeqCst) {
            enqueue_size_probe(&app_bg);
        }
    });
}

/// List with network probes for whatever is missing, save what was found and send the
/// new list.
fn run_size_probe(app: &AppHandle) {
    let _ = BlueprintProbe {
        stage: ProbeStage::Start,
        message: "Checking remote file sizes…".into(),
    }
    .emit(app);
    match list_blueprints(app, true) {
        Ok(list) => {
            save_probe_caches(app);
            let _ = BlueprintSizes(list).emit(app);
            let _ = BlueprintProbe {
                stage: ProbeStage::Done,
                message: "Remote file sizes updated".into(),
            }
            .emit(app);
        }
        Err(err) => {
            let _ = BlueprintProbe {
                stage: ProbeStage::Error,
                message: err,
            }
            .emit(app);
        }
    }
}

/// True when any listed Blueprint has a model [`needs_remote_probe`] picks. Only the files
/// the list shows count: an alternative this machine doesn't use is never probed.
fn remote_probe_needed(app: &AppHandle) -> bool {
    let installed = InstalledModels::load(app).ok();
    listed(app, installed.as_ref())
        .iter()
        .flat_map(|entry| &entry.manifest.models)
        .any(needs_remote_probe)
}

/// True when listing `model` with probes would go to the network now: its gated answer or
/// its size is unknown and not waiting after a failed check. Readiness never needs one (it
/// comes from the install ledger).
fn needs_remote_probe(model: &ModelEntry) -> bool {
    let url = model.url.trim();
    if url.is_empty() {
        return false;
    }
    if !model.url_is_gated() && download::gated_check_due(url) {
        return true;
    }
    let gated = model.url_is_gated() || download::url_is_gated_cached(url);
    // The size cache and its backoff are keyed by the URL as written, like `read_blueprint`.
    remote_size_due(&model.url, gated)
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
            && providers::detect(&model.url) == Some(ProviderKind::CivitAi)
        {
            requires_civitai_token = true;
        }

        // Without probes, the saved answer (unknown counts as not gated until checked).
        let gated = model.url_is_gated()
            || if probe_remote {
                download::url_is_gated(&model.url).unwrap_or(false)
            } else {
                download::url_is_gated_cached(&model.url)
            };
        // A license accepted on Hugging Face needs the token too, even from an open mirror.
        if gated || model.is_gated() {
            requires_hf_token = true;
        }

        if model.url.trim().is_empty() {
            continue;
        }

        // Remote sizes are for showing the download size only, never for readiness.
        let can_probe = size_probe_wanted(gated, providers::auth_header_for(&model.url).is_some());
        let remote = if probe_remote && can_probe {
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
        flow_type: manifest.flow_type,
        runtime: manifest.runtime,
        source,
        minimum_vram_gb: manifest.minimum_vram_gb,
        model_count: manifest.models.len() as u32,
        models_ready: models_ready as u32,
        total_size_bytes,
        local_size_bytes,
        dir: path_for_asset_protocol(dir),
        thumbnail_path,
        requires_hf_token,
        requires_civitai_token,
        license: manifest.license,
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

    fn model(url: &str, gated: bool) -> ModelEntry {
        ModelEntry {
            filename: "m.safetensors".into(),
            path: "checkpoints".into(),
            url: url.into(),
            sha256: None,
            gated,
            role: String::new(),
            acceptance: None,
            alternatives: Vec::new(),
        }
    }

    #[test]
    fn a_warm_cache_needs_no_network_check() {
        let direct = "https://example.com/list-warm/direct.safetensors";
        let hf = "https://huggingface.co/list-warm/repo/resolve/main/m.safetensors";
        super::super::cache::remember_remote_size(direct, 10);
        super::super::cache::remember_remote_size(hf, 20);
        providers::remember_hf_gated(hf, false);

        assert!(!needs_remote_probe(&model(direct, false)));
        assert!(!needs_remote_probe(&model(hf, false)));
        assert!(!needs_remote_probe(&model("", false)), "local-only");
        assert!(!needs_remote_probe(&model("  ", true)), "local-only");
    }

    #[test]
    fn a_missing_size_or_gated_answer_needs_a_check() {
        let direct = "https://example.com/list-cold/direct.safetensors";
        assert!(needs_remote_probe(&model(direct, false)), "size unknown");

        let hf = "https://huggingface.co/list-cold/repo/resolve/main/m.safetensors";
        super::super::cache::remember_remote_size(hf, 20);
        assert!(needs_remote_probe(&model(hf, false)), "gated unknown");
        // A manifest that says gated needs no check for it.
        assert!(!needs_remote_probe(&model(hf, true)));
    }

    /// A pack whose one model comes from an open mirror, with a license and a license to
    /// accept on the maker's page.
    fn add_licensed(root: &Path, id: &str) {
        let dir = root.join(id);
        fs::create_dir_all(&dir).unwrap();
        let manifest = serde_json::json!({
            "id": id,
            "name": id,
            "runtime": "comfyui",
            "arch": "krea2",
            "license": {
                "name": "Krea 2 Community License",
                "url": "https://krea.ai/krea-2-licensing",
                "commercialUse": "revenueCap",
                "terms": "Under US$1M a year.",
            },
            "models": [{
                "role": "unet",
                "path": "diffusion_models",
                "filename": "krea-licensed-test.safetensors",
                "url": "https://example.com/mirror/krea-licensed-test.safetensors",
                "acceptance": {
                    "hfPage": "https://huggingface.co/krea/Krea-2-Turbo",
                    "checkRepo": "krea/Krea-2-Turbo",
                    "checkRevision": "0123456789abcdef0123456789abcdef01234567",
                    "checkFile": "model_index.json",
                },
            }],
        });
        fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    }

    #[test]
    fn only_official_blueprints_carry_a_license_and_a_license_to_accept() {
        let root = temp_root("bp-list-license");
        let (user, official) = (root.join("user"), root.join("official"));
        add_licensed(&official, "krea-official");
        add_licensed(&user, "krea-copy");
        let installed = InstalledModels::empty(&root.join("models"));

        let rows: Vec<Blueprint> = list_entries(scan_root(&official), scan_root(&user))
            .into_iter()
            .map(|entry| read_blueprint(entry, &installed, false))
            .collect();
        let row = |id: &str| rows.iter().find(|b| b.id == id).unwrap();

        // Official: the license shows, and the open mirror still needs a token.
        let official_row = row("krea-official");
        assert_eq!(
            official_row.license.as_ref().map(|l| l.name.as_str()),
            Some("Krea 2 Community License")
        );
        assert!(official_row.requires_hf_token);
        // A user Blueprint that copies the fields behaves exactly as without them.
        let mine = row("krea-copy");
        assert!(mine.license.is_none());
        assert!(!mine.requires_hf_token);

        let found =
            super::super::crud::locate_in(Some(&user), Some(&official), "krea-copy").unwrap();
        assert!(found.manifest.license.is_none());
        assert!(found.manifest.models.iter().all(|m| m.acceptance.is_none()));
        let found =
            super::super::crud::locate_in(Some(&user), Some(&official), "krea-official").unwrap();
        assert!(found.manifest.license.is_some());
        assert!(found.manifest.models[0].acceptance.is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_shipped_flux_1_blueprint_asks_for_a_token_then_the_makers_license() {
        // Flux.1 Dev downloads from Black Forest Labs' own gated repo (HTTP 401 without a
        // token), so the app must ask for a token and send the user to accept on BFL's page.
        let official = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("content")
            .join("blueprints");
        let root = temp_root("bp-list-flux1-gate");
        let installed = InstalledModels::empty(&root.join("models"));
        let rows: Vec<Blueprint> = list_entries(scan_root(&official), Vec::new())
            .into_iter()
            .map(|entry| read_blueprint(entry, &installed, false))
            .collect();

        let (id, repo) = ("flux-dev", "black-forest-labs/FLUX.1-dev");
        let row = rows.iter().find(|b| b.id == id).unwrap();
        assert!(row.requires_hf_token, "{id}: the token is asked for first");

        let found = super::super::crud::locate_in(None, Some(&official), id).unwrap();
        let pending = super::super::install::pending_acceptances(&found.manifest, &installed);
        assert_eq!(pending.len(), 1, "{id}: one license to accept");
        let gate = pending[0].gate();
        assert_eq!(gate.repo, repo);
        assert_eq!(gate.page_url, format!("https://huggingface.co/{repo}"));
        // The check asks the repo, at the commit, the unet downloads from.
        let unet = found
            .manifest
            .models
            .iter()
            .find(|m| m.role == "unet")
            .unwrap();
        let check_dir = gate.check_url.rsplit_once('/').unwrap().0;
        assert!(
            unet.url.starts_with(&format!("{check_dir}/")),
            "{id}: {} is checked at {}",
            unet.url,
            gate.check_url
        );

        // No token, then not accepted, then accepted.
        let verdict = |answer| super::super::install::check_acceptances(&pending, |_| answer);
        let no_token = verdict(providers::HfAccess::NoToken).unwrap_err();
        assert!(no_token.contains("token"), "{id}: {no_token}");
        let not_accepted = verdict(providers::HfAccess::TermsNotAccepted).unwrap_err();
        assert!(
            not_accepted.contains(&gate.page_url),
            "{id}: {not_accepted}"
        );
        assert_eq!(verdict(providers::HfAccess::Granted), Ok(()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_license_to_accept_on_an_open_mirror_still_lets_its_size_be_read() {
        let mut mirror = model(
            "https://huggingface.co/Comfy-Org/Krea-2/resolve/abc/m.safetensors",
            false,
        );
        mirror.acceptance = Some(super::super::types::LicenseAcceptance {
            hf_page: "https://huggingface.co/krea/Krea-2-Turbo".into(),
            check_repo: "krea/Krea-2-Turbo".into(),
            check_revision: "0123456789abcdef0123456789abcdef01234567".into(),
            check_file: "model_index.json".into(),
        });
        assert!(mirror.is_gated(), "a token is needed");
        assert!(!mirror.url_is_gated(), "but the file itself is open");

        let mut direct = mirror.clone();
        direct.url = "https://huggingface.co/krea/Krea-2-Turbo/resolve/abc/m.safetensors".into();
        assert!(direct.url_is_gated());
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
            .map(|e| (e.id.clone(), e.source.as_str(), e.manifest.name.clone()))
            .collect();
        rows.sort();
        assert_eq!(
            rows,
            vec![
                ("flux-dev".into(), "mine", "Flux Dev (Mine)".into()),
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
        // The broken ones are reported (not the template), so Storage won't treat their
        // models as unused.
        let mut failed: Vec<String> = scan_root_with_failures(&user)
            .1
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        failed.sort();
        assert_eq!(failed, ["broken", "no-arch", "renamed", "shared"]);
        assert!(scan_root_with_failures(&official).1.is_empty());

        for id in ["renamed", "old-name", "no-arch", "broken", "_example"] {
            assert!(
                super::super::crud::locate_in(Some(&user), Some(&official), id).is_err(),
                "{id} should not load"
            );
        }
        let shared = super::super::crud::locate_in(Some(&user), Some(&official), "shared").unwrap();
        assert_eq!(shared.source, CatalogOrigin::Official);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_row_carries_the_manifest_flow_type() {
        let root = temp_root("bp-list-flow-type");
        let user = root.join("user");
        let edit_dir = user.join("qwen-edit");
        fs::create_dir_all(&edit_dir).unwrap();
        let manifest = serde_json::json!({
            "id": "qwen-edit",
            "name": "Qwen Edit",
            "category": "image",
            "runtime": "comfyui",
            "arch": "qwen-image",
            "flowType": "edit",
        });
        fs::write(edit_dir.join("manifest.json"), manifest.to_string()).unwrap();
        add_recipe(&user, "plain", "plain", "Plain");
        let installed = InstalledModels::empty(&root.join("models"));

        let rows: Vec<Blueprint> = list_entries(Vec::new(), scan_root(&user))
            .into_iter()
            .map(|entry| read_blueprint(entry, &installed, false))
            .collect();
        let row = |id: &str| rows.iter().find(|b| b.id == id).unwrap();

        // The Studio needs it to tell a Qwen-Image-Edit Blueprint from a plain Qwen one.
        assert_eq!(row("qwen-edit").flow_type, "edit");
        assert_eq!(row("plain").flow_type, "");
        let _ = fs::remove_dir_all(&root);
    }
}
