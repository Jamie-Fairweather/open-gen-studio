//! The catalogs the app ships: Official Blueprints and Official LoRA packs.
//!
//! `tauri.conf.json` bundles them under `official/` in the resource folder, which on Windows
//! is the install folder. The library keeps the user's own packs in `blueprints/` and
//! `loras/`, and the default library folder is the install folder too
//! (`%LOCALAPPDATA%\Open Gen Studio`), so the shipped catalogs must never use those names:
//! "Remove all app data" and a data-folder move would take them along (#509).
//! [`crate::app_paths::kept_folders`] also refuses to delete or move them.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

/// Folder in the resource folder holding every shipped catalog. Never a library name
/// (`app_paths::MIGRATE_NAMES`), so library work never reaches into it.
pub(crate) const RESOURCE_FOLDER: &str = "official";

/// One of the catalogs the app ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Catalog {
    /// Official Blueprints (`content/blueprints` in the repo).
    Blueprints,
    /// Official helper LoRA packs (`content/loras` in the repo).
    Loras,
}

impl Catalog {
    /// Every shipped catalog.
    pub(crate) const ALL: [Catalog; 2] = [Catalog::Blueprints, Catalog::Loras];

    /// The catalog's folder name, in `content/` and under [`RESOURCE_FOLDER`].
    pub(crate) fn folder(self) -> &'static str {
        match self {
            Catalog::Blueprints => "blueprints",
            Catalog::Loras => "loras",
        }
    }

    /// Where `tauri.conf.json` bundles the catalog in `resource_dir`.
    pub(crate) fn bundled_dir(self, resource_dir: &Path) -> PathBuf {
        resource_dir.join(RESOURCE_FOLDER).join(self.folder())
    }

    /// Where versions before the move to [`RESOURCE_FOLDER`] bundled the catalog: the same
    /// name as the library's own folder, which a library in the install folder shares.
    fn old_bundled_dir(self, resource_dir: &Path) -> PathBuf {
        resource_dir.join(self.folder())
    }

    fn not_found(self) -> &'static str {
        match self {
            Catalog::Blueprints => "Official blueprints directory not found",
            Catalog::Loras => "Official LoRAs directory not found",
        }
    }
}

/// The folder holding `catalog`'s shipped packs.
///
/// Debug builds read the live repo folder (`content/`) first, so a newly added file (e.g. a
/// `thumbnail.png`) shows up without waiting for Tauri to copy resources into `target/`.
/// Release builds read only the bundled copy: a fallback to the build machine's repo
/// masked empty Store packages in certification.
///
/// # Errors
/// When no candidate folder exists.
pub(crate) fn official_dir(app: &AppHandle, catalog: Catalog) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(debug_assertions)]
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("content")
            .join(catalog.folder()),
    );
    if let Ok(resource) = app.path().resource_dir() {
        candidates.push(catalog.bundled_dir(&resource));
    }
    candidates
        .into_iter()
        .find(|path| path.is_dir())
        .ok_or_else(|| catalog.not_found().into())
}

/// Delete the copies of the shipped catalogs an older version installed straight into the
/// install folder (`<install>\blueprints\<id>`, `<install>\loras\<id>`). Updating leaves
/// them in what is now only the library's folder when the library is the install folder.
/// Nothing reads them (Official packs come from [`official_dir`], the user's own from
/// `blueprints\user` and `loras\user`), so they are only wasted space.
///
/// Only folders named like a pack the current catalog ships go; `user` and anything else
/// in those folders is never touched. Problems are logged: the folders are harmless.
pub(crate) fn remove_old_install_copies(app: &AppHandle) {
    let Ok(resource) = app.path().resource_dir() else {
        return;
    };
    for catalog in Catalog::ALL {
        let Ok(official) = official_dir(app, catalog) else {
            continue;
        };
        for (path, result) in remove_old_copies_in(&resource, &official, catalog) {
            match result {
                Ok(()) => log::info!("removed an old Official pack copy: {}", path.display()),
                Err(e) => log::warn!("old Official pack copy {}: {e}", path.display()),
            }
        }
    }
}

/// [`remove_old_install_copies`] for one catalog whose shipped packs are in `official`;
/// returns each folder it tried to delete with how that went.
fn remove_old_copies_in(
    resource_dir: &Path,
    official: &Path,
    catalog: Catalog,
) -> Vec<(PathBuf, io::Result<()>)> {
    let old = catalog.old_bundled_dir(resource_dir);
    // Never the catalog itself (a layout that still bundles it there).
    if crate::app_paths::paths_equal(&old, official) {
        return Vec::new();
    }
    let Ok(shipped) = fs::read_dir(official) else {
        return Vec::new();
    };
    shipped
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .map(|entry| entry.file_name())
        .filter(|name| name != "user")
        .map(|name| old.join(name))
        // A real folder only: a link could point anywhere.
        .filter(|path| path.symlink_metadata().is_ok_and(|m| m.is_dir()))
        .map(|path| {
            let result = fs::remove_dir_all(&path);
            (path, result)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "ogs-official-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn put(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    #[test]
    fn tauri_bundles_each_catalog_where_the_app_reads_it() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let resources = conf["bundle"]["resources"].as_object().unwrap();
        assert_eq!(resources.len(), Catalog::ALL.len(), "{resources:?}");
        for catalog in Catalog::ALL {
            let source = format!("../content/{}/", catalog.folder());
            let target = resources[&source].as_str().unwrap();
            assert_eq!(
                Path::new(target),
                catalog.bundled_dir(Path::new("")),
                "{source}"
            );
        }
    }

    #[test]
    fn old_install_copies_go_but_the_users_packs_stay() {
        let install = tmp("old-copies");
        let official = Catalog::Blueprints.bundled_dir(&install);
        put(&official.join("flux-dev").join("manifest.json"));
        put(&official.join("sdxl-base").join("manifest.json"));
        put(&official.join("README.md"));
        // An older version's catalog, in the library's `blueprints` folder.
        let old = install.join("blueprints");
        put(&old.join("flux-dev").join("manifest.json"));
        put(&old.join("README.md"));
        // The user's own Blueprints, and a folder the app never shipped.
        put(&old.join("user").join("mine").join("manifest.json"));
        put(&old.join("something-else").join("keep.txt"));

        let tried = remove_old_copies_in(&install, &official, Catalog::Blueprints);
        assert_eq!(tried.len(), 1, "{tried:?}");
        assert!(tried[0].1.is_ok());
        assert!(!old.join("flux-dev").exists());
        assert!(old.join("README.md").is_file());
        assert!(old
            .join("user")
            .join("mine")
            .join("manifest.json")
            .is_file());
        assert!(old.join("something-else").join("keep.txt").is_file());
        // The shipped catalog is untouched.
        assert!(official.join("flux-dev").join("manifest.json").is_file());
        assert!(official.join("sdxl-base").join("manifest.json").is_file());
        let _ = fs::remove_dir_all(&install);
    }

    #[test]
    fn a_catalog_that_is_still_in_the_old_place_is_never_deleted() {
        let install = tmp("old-place");
        let official = install.join("loras");
        put(&official.join("qwen-edit-lightning").join("manifest.json"));
        assert!(remove_old_copies_in(&install, &official, Catalog::Loras).is_empty());
        assert!(official
            .join("qwen-edit-lightning")
            .join("manifest.json")
            .is_file());
        let _ = fs::remove_dir_all(&install);
    }

    #[test]
    fn the_user_folder_is_never_an_old_copy() {
        let install = tmp("user-id");
        let official = Catalog::Loras.bundled_dir(&install);
        // Even a shipped pack named `user` doesn't make the user's folder an old copy.
        put(&official.join("user").join("manifest.json"));
        put(&install
            .join("loras")
            .join("user")
            .join("mine")
            .join("manifest.json"));
        assert!(remove_old_copies_in(&install, &official, Catalog::Loras).is_empty());
        assert!(install
            .join("loras")
            .join("user")
            .join("mine")
            .join("manifest.json")
            .is_file());
        let _ = fs::remove_dir_all(&install);
    }
}
