//! The install ledger: which model files are installed.
//!
//! A file counts as installed only when a download of it passed its checks and was renamed
//! into place ([`record_download`]), and the file is still on disk at the size recorded
//! then. Every catalog (Blueprints, LoRAs, upscalers, Prompt Tools) asks
//! [`InstalledModels::file_ready`], so "installed" means the same thing everywhere and never
//! depends on a remote size probe.
//!
//! Rows live in the library's `model_assets` table (see `db::ModelAsset`), keyed by the
//! file's path under the models folder.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::db::{self, Db, ModelAsset, BACKFILL_SETTING};
use crate::{blueprints, comfy, download, loras, prompt_tools, providers, upscale};

/// A model file a catalog downloads: where it goes under the models folder, and from where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KnownFile {
    /// Path under the models folder (already checked with `safe_path`).
    pub(crate) rel: PathBuf,
    /// Download URL; empty for a file the user places by hand.
    pub(crate) url: String,
}

/// What the ledger says is installed in one models folder. Load it once per listing and
/// ask [`Self::file_ready`] for each file.
#[derive(Debug, Clone)]
pub(crate) struct InstalledModels {
    root: PathBuf,
    /// The recorded download per file, by [`file_identity`].
    recorded: HashMap<String, Recorded>,
}

/// The ledger's record of one file on disk.
#[derive(Debug, Clone)]
struct Recorded {
    /// Size of the newest recorded download.
    size: u64,
    /// When that download finished, to pick the newest of rows that name the same file.
    completed_at: i64,
    /// Every ledger key that names this file (more than one only when keys differ in case
    /// on a file system that ignores case).
    keys: Vec<String>,
}

impl InstalledModels {
    /// The ledger of the open library, for its models folder.
    ///
    /// # Errors
    /// When the models folder or the library can't be read.
    pub(crate) fn load(app: &AppHandle) -> Result<Self, String> {
        let root = comfy::models_dir(app)?;
        let rows = {
            let state = app.state::<AppState>();
            let db = state.db.lock().map_err(|e| e.to_string())?;
            db.list_model_assets()?
        };
        Ok(Self::new(root, rows))
    }

    /// A ledger made of `rows` for the models folder `root`.
    pub(crate) fn new(root: PathBuf, rows: impl IntoIterator<Item = ModelAsset>) -> Self {
        let mut recorded: HashMap<String, Recorded> = HashMap::new();
        for row in rows {
            let Some(id) = file_identity(Path::new(&row.rel_path)) else {
                continue;
            };
            let entry = recorded.entry(id).or_insert(Recorded {
                size: row.size,
                completed_at: row.completed_at,
                keys: Vec::new(),
            });
            if row.completed_at > entry.completed_at {
                entry.size = row.size;
                entry.completed_at = row.completed_at;
            }
            entry.keys.push(row.rel_path);
        }
        Self { root, recorded }
    }

    /// An empty ledger for `root` (nothing downloaded yet).
    #[cfg(test)]
    pub(crate) fn empty(root: &Path) -> Self {
        Self::new(root.to_path_buf(), [])
    }

    /// The models folder this ledger describes.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// The one readiness check for a model file at `rel` (under the models folder) that
    /// downloads from `url`.
    ///
    /// A downloadable file is ready when the ledger recorded its download and the file on
    /// disk still has the recorded size: a DB lookup plus one `stat`, no network and no
    /// remote-size cache. A file with no URL is placed by the user, so nothing was
    /// downloaded or recorded; it is ready when a non-empty file is there.
    pub(crate) fn file_ready(&self, rel: &Path, url: &str) -> bool {
        let dest = self.root.join(rel);
        let Ok(meta) = fs::metadata(&dest) else {
            return false;
        };
        if !meta.is_file() {
            return false;
        }
        if url.trim().is_empty() {
            return meta.len() > 0;
        }
        self.recorded_at_size(rel, meta.len()).is_some()
    }

    /// The ledger keys of the file at `rel` when it is the very download the ledger
    /// recorded: on disk, a file, and still the recorded size. `None` for a file the user
    /// placed, or replaced since, which is never the app's to delete.
    pub(crate) fn recorded_download(&self, rel: &Path) -> Option<&[String]> {
        let meta = fs::metadata(self.root.join(rel)).ok()?;
        if !meta.is_file() {
            return None;
        }
        self.recorded_at_size(rel, meta.len())
    }

    /// Every file the ledger recorded, as a path under the models folder (one per file,
    /// whatever the case of its keys).
    pub(crate) fn recorded_files(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self
            .recorded
            .values()
            .filter_map(|r| r.keys.first())
            .map(|key| key.split('/').collect())
            .collect();
        out.sort();
        out
    }

    /// The ledger keys for `rel` when its recorded size is `len`.
    fn recorded_at_size(&self, rel: &Path, len: u64) -> Option<&[String]> {
        let recorded = self.recorded.get(&file_identity(rel)?)?;
        (recorded.size == len).then_some(recorded.keys.as_slice())
    }
}

/// The ledger key for `rel`, or `None` when it is not a safe path under the models folder.
fn rel_key(rel: &Path) -> Option<String> {
    db::asset_key(rel.to_str()?).ok()
}

/// Which file on disk `rel` (under the models folder) names: its ledger key, in lower case
/// where file names ignore case (Windows, macOS), so `VAE/ae.safetensors` and
/// `vae/ae.safetensors` count as the one file they are. `None` when `rel` is not a safe
/// path under the models folder.
pub(crate) fn file_identity(rel: &Path) -> Option<String> {
    let key = rel_key(rel)?;
    Some(if cfg!(any(windows, target_os = "macos")) {
        key.to_lowercase()
    } else {
        key
    })
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The ledger row for `dest` downloaded from `url`, or `None` when `dest` is not inside the
/// models folder `root` (a ComfyUI archive, `get-pip.py`, …): only model files are tracked.
fn asset_for(
    root: &Path,
    url: &str,
    dest: &Path,
    verified_sha256: Option<&str>,
    completed_at: i64,
) -> Result<Option<ModelAsset>, String> {
    let Ok(rel) = dest.strip_prefix(root) else {
        return Ok(None);
    };
    let rel = rel
        .to_str()
        .ok_or_else(|| format!("model path is not UTF-8: {}", dest.display()))?;
    let meta = fs::metadata(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", dest.display()));
    }
    Ok(Some(ModelAsset {
        rel_path: db::asset_key(rel)?,
        url: providers::sanitize_url_for_storage(url),
        size: meta.len(),
        sha256: verified_sha256.map(|s| s.trim().to_ascii_lowercase()),
        completed_at,
    }))
}

/// Record that `dest` now holds a verified download of `url`. Call it only after the file
/// passed its checks and sits under its final name: after a `.part` rename, or after a
/// fresh probe showed an existing file is already the finished download.
///
/// `verified_sha256` is the hash the file was checked against, if any. A file outside the
/// models folder is not tracked and is ignored.
///
/// # Errors
/// When the file can't be read or the library can't be written. The caller should fail
/// its step: an unrecorded download would never count as installed.
pub(crate) fn record_download(
    app: &AppHandle,
    url: &str,
    dest: &Path,
    verified_sha256: Option<&str>,
) -> Result<(), String> {
    let root = comfy::models_dir(app)?;
    let Some(asset) = asset_for(&root, url, dest, verified_sha256, now_secs())? else {
        return Ok(());
    };
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.record_model_asset(&asset)
        .map_err(|e| format!("could not record {} as installed: {e}", asset.rel_path))
}

/// Drop the ledger rows `keys` (from [`InstalledModels::recorded_download`]) after their
/// files were deleted.
pub(crate) fn forget(app: &AppHandle, keys: &[String]) {
    if keys.is_empty() {
        return;
    }
    let state = app.state::<AppState>();
    let result = state
        .db
        .lock()
        .map_err(|e| e.to_string())
        .and_then(|db| db.delete_model_assets(keys));
    if let Err(e) = result {
        log::warn!("install ledger: could not forget removed files: {e}");
    }
}

/// Fill the ledger with files installed before it existed, once per library: the v7
/// migration leaves a `pending` marker and this clears it. Run at launch before anything
/// lists the catalog, and after a library is reopened.
pub(crate) fn backfill_once(app: &AppHandle) {
    if let Err(e) = try_backfill(app) {
        log::warn!("install ledger back-fill: {e}");
    }
}

fn try_backfill(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let pending = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        backfill_pending(&db)?
    };
    if !pending {
        return Ok(());
    }
    let root = comfy::models_dir(app)?;
    // Only Blueprint readiness compared files with saved remote sizes; LoRAs, upscalers
    // and Prompt Tools counted any complete file. Keep each catalog's old rule.
    let mut others = loras::download_files(app);
    others.extend(upscale::download_files());
    // SUPIR weights where older versions put them: recorded there, then moved by
    // `upscale::move_old_supir_weights` right after.
    others.extend(upscale::old_supir_files());
    others.extend(prompt_tools::download_files());
    // Reads file headers: done before taking the library lock.
    let mut assets = backfill_assets(
        &root,
        &blueprints::download_files(app),
        blueprints::cached_remote_size,
    );
    assets.extend(backfill_assets(&root, &others, |_| None));
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let added = finish_backfill(&db, &assets)?;
    log::info!("install ledger: back-filled {added} model file(s)");
    Ok(())
}

/// True while the one-time back-fill has not run for this library.
///
/// # Errors
/// On a DB error.
pub(crate) fn backfill_pending(db: &Db) -> Result<bool, String> {
    Ok(db.get_setting(BACKFILL_SETTING)?.as_deref() == Some("pending"))
}

/// Ledger rows for the files in `known` that were installed before the ledger existed,
/// judged by the rule readiness used then: complete on disk and, when an earlier probe
/// knows the remote size (`remote_size`), exactly that size. So nothing that looked
/// installed before the upgrade looks missing after it, and nothing more is trusted.
pub(crate) fn backfill_assets(
    root: &Path,
    known: &[KnownFile],
    remote_size: impl Fn(&str) -> Option<u64>,
) -> Vec<ModelAsset> {
    let mut out: Vec<ModelAsset> = Vec::new();
    for file in known {
        if file.url.trim().is_empty() {
            continue;
        }
        let Some(key) = rel_key(&file.rel) else {
            continue;
        };
        if out.iter().any(|a| a.rel_path == key) {
            continue;
        }
        let dest = root.join(&file.rel);
        if !download::local_file_complete(&dest) {
            continue;
        }
        let Ok(meta) = fs::metadata(&dest) else {
            continue;
        };
        if remote_size(&file.url).is_some_and(|remote| remote != meta.len()) {
            continue;
        }
        let completed_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or_else(now_secs, |d| d.as_secs() as i64);
        out.push(ModelAsset {
            rel_path: key,
            url: providers::sanitize_url_for_storage(&file.url),
            size: meta.len(),
            sha256: None,
            completed_at,
        });
    }
    out
}

/// Write the back-filled rows (never over a real download's row) and clear the marker.
/// Returns how many rows were added.
///
/// # Errors
/// On a DB error; the marker then stays `pending` and the next launch tries again.
pub(crate) fn finish_backfill(db: &Db, assets: &[ModelAsset]) -> Result<usize, String> {
    let mut added = 0;
    for asset in assets {
        if db.add_model_asset_if_missing(asset)? {
            added += 1;
        }
    }
    db.set_setting(BACKFILL_SETTING, "done")?;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::temp_db;
    use crate::user_packs::tests::temp_root;

    fn safetensors() -> Vec<u8> {
        let header = br#"{"a":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#;
        let mut out = (header.len() as u64).to_le_bytes().to_vec();
        out.extend_from_slice(header);
        out.extend_from_slice(&[0u8; 4]);
        out
    }

    fn put(root: &Path, rel: &str, bytes: &[u8]) -> PathBuf {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn known(rel: &str, url: &str) -> KnownFile {
        KnownFile {
            rel: db::asset_key(rel).unwrap().into(),
            url: url.into(),
        }
    }

    fn row(rel: &str, size: u64) -> ModelAsset {
        ModelAsset {
            rel_path: rel.into(),
            url: "https://example.com/x".into(),
            size,
            sha256: None,
            completed_at: 0,
        }
    }

    #[test]
    fn a_downloadable_file_is_ready_only_when_recorded_at_its_size() {
        let root = temp_root("ledger-ready");
        let bytes = safetensors();
        put(&root, "vae/ae.safetensors", &bytes);
        let rel = Path::new("vae").join("ae.safetensors");
        let url = "https://example.com/ae.safetensors";

        // On disk and complete, but never recorded: not installed.
        assert!(!InstalledModels::empty(&root).file_ready(&rel, url));

        let len = bytes.len() as u64;
        let ledger = InstalledModels::new(root.clone(), [row("vae/ae.safetensors", len)]);
        assert!(ledger.file_ready(&rel, url));

        // Replaced by a different file (or truncated): the recorded size no longer matches.
        put(&root, "vae/ae.safetensors", &bytes[..bytes.len() - 1]);
        assert!(!ledger.file_ready(&rel, url));

        // Deleted: a stale row never counts.
        fs::remove_file(root.join(&rel)).unwrap();
        assert!(!ledger.file_ready(&rel, url));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn readiness_ignores_any_remote_size() {
        // BP-2: the file was re-uploaded upstream with a new size. The ledger recorded the
        // copy that was downloaded, so the pack stays installed whatever a probe says.
        let root = temp_root("ledger-reupload");
        put(&root, "unet/m.safetensors", &safetensors());
        let len = safetensors().len() as u64;
        let ledger = InstalledModels::new(root.clone(), [row("unet/m.safetensors", len)]);
        crate::blueprints::remember_remote_size("https://example.com/m", len + 100);
        assert!(ledger.file_ready(Path::new("unet/m.safetensors"), "https://example.com/m"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_user_placed_file_is_ready_when_present() {
        let root = temp_root("ledger-local");
        let ledger = InstalledModels::empty(&root);
        let rel = Path::new("checkpoints").join("mine.ckpt");
        assert!(!ledger.file_ready(&rel, ""));
        put(&root, "checkpoints/mine.ckpt", b"");
        assert!(!ledger.file_ready(&rel, " "), "empty file");
        put(&root, "checkpoints/mine.ckpt", b"weights");
        assert!(ledger.file_ready(&rel, ""));
        // A folder with the file's name is not the file.
        fs::create_dir_all(root.join("checkpoints").join("dir.ckpt")).unwrap();
        assert!(!ledger.file_ready(&Path::new("checkpoints").join("dir.ckpt"), ""));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_files_under_the_models_folder_are_recorded() {
        let base = temp_root("ledger-record");
        let root = base.join("models");
        let inside = put(&root, "loras/x.safetensors", &safetensors());
        let outside = put(&base, "ComfyUI.7z", b"archive");

        let asset = asset_for(
            &root,
            "https://civitai.com/api/download/models/1?token=s3cret",
            &inside,
            Some(" ABC "),
            7,
        )
        .unwrap()
        .unwrap();
        assert_eq!(asset.rel_path, "loras/x.safetensors");
        assert_eq!(asset.size, safetensors().len() as u64);
        assert_eq!(asset.sha256.as_deref(), Some("abc"));
        assert_eq!(asset.completed_at, 7);
        assert!(!asset.url.contains("s3cret"), "{}", asset.url);

        assert_eq!(asset_for(&root, "u", &outside, None, 0).unwrap(), None);
        // A missing file is an error, never a row.
        assert!(asset_for(&root, "u", &root.join("loras/gone.pth"), None, 0).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn backfill_keeps_what_looked_installed_and_nothing_more() {
        let root = temp_root("ledger-backfill");
        let good = safetensors();
        put(&root, "vae/ae.safetensors", &good);
        put(&root, "unet/cut.safetensors", &good[..good.len() - 2]);
        put(&root, "upscale_models/stale.pth", b"weights-v1");
        put(&root, "upscale_models/plain.pth", b"weights");
        put(
            &root,
            "loras/page.safetensors",
            b"<!doctype html><html></html>",
        );
        put(&root, "checkpoints/mine.ckpt", b"user placed");
        let files = vec![
            known("vae/ae.safetensors", "https://example.com/ae"),
            // Same file listed by a second Blueprint.
            known("vae/ae.safetensors", "https://mirror.example.com/ae"),
            known("unet/cut.safetensors", "https://example.com/cut"),
            known("upscale_models/stale.pth", "https://example.com/stale"),
            known("upscale_models/plain.pth", "https://example.com/plain"),
            known("loras/page.safetensors", "https://example.com/page"),
            known(
                "checkpoints/missing.safetensors",
                "https://example.com/missing",
            ),
            known("checkpoints/mine.ckpt", ""),
        ];
        let remote = |url: &str| match url {
            "https://example.com/stale" => Some(999),
            "https://example.com/ae" => Some(good.len() as u64),
            _ => None,
        };

        let assets = backfill_assets(&root, &files, remote);
        let keys: Vec<&str> = assets.iter().map(|a| a.rel_path.as_str()).collect();
        assert_eq!(keys, ["vae/ae.safetensors", "upscale_models/plain.pth"]);
        assert_eq!(assets[0].url, "https://example.com/ae");
        assert_eq!(assets[0].size, good.len() as u64);
        assert_eq!(assets[0].sha256, None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migration_schedules_one_backfill_that_never_overwrites_real_downloads() {
        let t = temp_db();
        // A library upgraded to v7 (or a fresh one) starts with the back-fill pending.
        assert!(backfill_pending(&t.db).unwrap());

        t.db.record_model_asset(&row("vae/ae.safetensors", 42))
            .unwrap();
        let added = finish_backfill(
            &t.db,
            &[row("vae/ae.safetensors", 1), row("unet/b.safetensors", 2)],
        )
        .unwrap();
        assert_eq!(added, 1);
        assert!(!backfill_pending(&t.db).unwrap(), "runs once");
        let rows = t.db.list_model_assets().unwrap();
        let sizes: Vec<(&str, u64)> = rows.iter().map(|r| (r.rel_path.as_str(), r.size)).collect();
        assert_eq!(
            sizes,
            [("unet/b.safetensors", 2), ("vae/ae.safetensors", 42)]
        );
    }
}
