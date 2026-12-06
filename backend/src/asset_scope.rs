//! What the webview may read through the asset protocol (`convertFileSrc` URLs).
//!
//! Only the folders the UI shows pictures from are opened, never the whole data
//! folder: the library database, models, runtimes and downloads stay unreadable
//! even when the data folder is a drive root left over from an older version.

use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

/// Data-folder subfolders the UI loads images from: generated images, their
/// thumbnails, live previews, image-to-prompt uploads, chat threads' copied inputs and
/// masks, and Mine pack thumbnails.
const IMAGE_FOLDERS: &[&str] = &[
    "gallery",
    "previews",
    "tmp",
    "prompt-tools",
    "chat",
    "blueprints/user",
    "loras/user",
];

/// Library database files. Forbidden outright, so no later allow can expose them.
const DB_FILES: &[&str] = &[
    "open-gen-studio.db",
    "open-gen-studio.db-wal",
    "open-gen-studio.db-shm",
];

/// Folders under `data_dir` the asset protocol may read (recursively).
fn image_dirs(data_dir: &Path) -> Vec<PathBuf> {
    IMAGE_FOLDERS
        .iter()
        .map(|rel| {
            rel.split('/')
                .fold(data_dir.to_path_buf(), |p, c| p.join(c))
        })
        .collect()
}

/// Database files under `data_dir` the asset protocol must never read.
fn db_files(data_dir: &Path) -> Vec<PathBuf> {
    DB_FILES.iter().map(|name| data_dir.join(name)).collect()
}

/// Open the asset protocol for the image folders under `data_dir` and the
/// Official Blueprint / LoRA folders (their thumbnails), and forbid the database.
///
/// `tauri.conf.json` grants no static scope, so this is everything the webview
/// can read from disk.
pub(crate) fn allow_app_assets(app: &AppHandle, data_dir: &Path) {
    let scope = app.asset_protocol_scope();
    for file in db_files(data_dir) {
        if let Err(e) = scope.forbid_file(&file) {
            log::warn!("asset scope: forbid {}: {e}", file.display());
        }
    }
    let official = [
        crate::blueprints::official_dir(app),
        crate::loras::official_dir(app),
    ];
    let dirs = image_dirs(data_dir)
        .into_iter()
        .chain(official.into_iter().filter_map(Result::ok));
    for dir in dirs {
        // Tauri canonicalizes the pattern (or its nearest existing parent) itself,
        // so a folder that is made later (e.g. `gallery/` on first run) still matches.
        if let Err(e) = scope.allow_directory(&dir, true) {
            log::warn!("asset scope: allow {}: {e}", dir.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_dirs_are_strict_subfolders_of_the_data_dir() {
        let root = Path::new("library-root");
        let dirs = image_dirs(root);
        assert_eq!(dirs.len(), IMAGE_FOLDERS.len());
        for dir in &dirs {
            assert!(dir.starts_with(root), "{} escapes the root", dir.display());
            assert_ne!(
                dir.as_path(),
                root,
                "the whole data folder must not be opened"
            );
        }
        assert!(dirs.contains(&root.join("blueprints").join("user")));
    }

    #[test]
    fn database_and_heavy_folders_stay_closed() {
        let root = Path::new("library-root");
        let dirs = image_dirs(root);
        for file in db_files(root) {
            assert!(
                !dirs.iter().any(|d| file.starts_with(d)),
                "{} is readable",
                file.display()
            );
        }
        for closed in [
            "models",
            "runtimes",
            "downloads",
            "remote-size-cache.json",
            "hf-gated-cache.json",
        ] {
            let path = root.join(closed);
            assert!(
                !dirs.iter().any(|d| path.starts_with(d)),
                "{closed} is readable"
            );
        }
    }

    fn tauri_conf() -> serde_json::Value {
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap()
    }

    /// Sources of one CSP directive in `tauri.conf.json`.
    fn csp_sources(conf: &serde_json::Value, directive: &str) -> Vec<String> {
        conf["app"]["security"]["csp"][directive]
            .as_array()
            .unwrap_or_else(|| panic!("CSP has no {directive}"))
            .iter()
            .map(|s| s.as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn webview_has_a_strict_csp() {
        let conf = tauri_conf();
        assert_eq!(csp_sources(&conf, "default-src"), ["'self'"]);
        // Inline scripts in the static export are allowed by the hashes Tauri adds
        // at build time, never by 'unsafe-inline' or eval.
        assert_eq!(csp_sources(&conf, "script-src"), ["'self'"]);
        assert_eq!(csp_sources(&conf, "object-src"), ["'none'"]);
        let connect = csp_sources(&conf, "connect-src");
        assert!(connect.iter().all(|s| !s.starts_with("https:") && s != "*"));
        assert!(connect.contains(&"ipc:".to_string()));
        let img = csp_sources(&conf, "img-src");
        assert!(img.contains(&"asset:".to_string()));
        assert!(img.contains(&"http://asset.localhost".to_string()));
        // Tauri must not add nonces to style-src: a nonce switches off
        // 'unsafe-inline', which the exported HTML's style="" attributes need.
        assert_eq!(
            conf["app"]["security"]["dangerousDisableAssetCspModification"],
            serde_json::json!(["style-src"])
        );
    }

    #[test]
    fn no_static_asset_scope() {
        // Everything readable is added at startup by `allow_app_assets`.
        assert_eq!(
            tauri_conf()["app"]["security"]["assetProtocol"]["scope"],
            serde_json::json!([])
        );
    }

    #[test]
    fn capability_cannot_open_new_webviews() {
        let cap: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        assert_eq!(cap["windows"], serde_json::json!(["main"]));
        for permission in cap["permissions"].as_array().unwrap() {
            let id = permission.as_str().unwrap_or_default();
            assert!(!id.contains("webview"), "capability grants {id}");
        }
    }
}
