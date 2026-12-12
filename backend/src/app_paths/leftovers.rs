//! Old copies a library move couldn't delete (a file held open by another program, a
//! permissions problem). The move itself succeeded, so they are only wasted space: they are
//! recorded next to the pointer and Settings > Storage offers to delete them.
//!
//! A recorded path is only ever deleted while it is still safe to: a top-level library entry
//! ([`MIGRATE_NAMES`]) that is neither the open library nor holds it.

use super::{holds_kept_folder, is_inside, read_json, write_file_atomic, MIGRATE_NAMES};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// File under the locator listing the old copies.
pub(super) const LEFTOVERS_FILE: &str = "move-leftovers.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct LeftoverList {
    /// Absolute paths of old library entries, as the move reported them.
    paths: Vec<String>,
}

fn read_list(locator: &Path) -> LeftoverList {
    read_json(&locator.join(LEFTOVERS_FILE)).unwrap_or_default()
}

fn write_list(locator: &Path, list: &LeftoverList) -> Result<(), String> {
    if list.paths.is_empty() {
        let _ = std::fs::remove_file(locator.join(LEFTOVERS_FILE));
        return Ok(());
    }
    let json = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    write_file_atomic(locator, LEFTOVERS_FILE, json.as_bytes())
}

/// Add `paths` (old copies a move left behind) to the list Settings > Storage shows.
///
/// # Errors
/// When the list can't be written.
pub(super) fn record_move_leftovers(locator: &Path, paths: &[String]) -> Result<(), String> {
    let mut list = read_list(locator);
    for path in paths {
        if !list.paths.contains(path) {
            list.paths.push(path.clone());
        }
    }
    write_list(locator, &list)
}

/// True when `path` may be deleted as an old copy while `library` is the open library: an
/// absolute path to a top-level library entry, not inside the library, not holding it, and not
/// holding one of the user's own folders or the app's ([`super::kept_folders`]).
fn safe_to_delete(path: &Path, library: &Path) -> bool {
    let named_like_library_entry = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| MIGRATE_NAMES.contains(&name));
    path.is_absolute()
        && named_like_library_entry
        && path.parent().is_some_and(|p| p.parent().is_some())
        && !is_inside(path, library)
        && !is_inside(library, path)
        && !holds_kept_folder(path)
}

/// Recorded old copies that are still on disk and safe to delete while `library` is open.
pub(crate) fn move_leftovers(locator: &Path, library: &Path) -> Vec<PathBuf> {
    read_list(locator)
        .paths
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.symlink_metadata().is_ok() && safe_to_delete(p, library))
        .collect()
}

/// Drop recorded old copies that are gone, or no longer safe to delete (the library moved
/// back over them). Call after deleting some.
pub(crate) fn forget_move_leftovers(locator: &Path, library: &Path) {
    let keep = move_leftovers(locator, library);
    let list = LeftoverList {
        paths: keep
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    };
    if let Err(e) = write_list(locator, &list) {
        log::warn!("couldn't update the list of old library copies: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "oga-leftovers-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn recorded_copies_are_listed_until_gone() {
        let base = tmp("list");
        let (locator, old, new) = (base.join("loc"), base.join("old"), base.join("new"));
        fs::create_dir_all(old.join("models")).unwrap();
        fs::write(old.join("open-gen-studio.db"), b"db").unwrap();
        fs::create_dir_all(&new).unwrap();
        let recorded = [
            old.join("models").display().to_string(),
            old.join("open-gen-studio.db").display().to_string(),
        ];
        record_move_leftovers(&locator, &recorded).unwrap();
        // Recording the same path twice keeps one entry.
        record_move_leftovers(&locator, &recorded[..1]).unwrap();
        assert_eq!(
            move_leftovers(&locator, &new),
            vec![old.join("models"), old.join("open-gen-studio.db")]
        );

        fs::remove_dir_all(old.join("models")).unwrap();
        forget_move_leftovers(&locator, &new);
        assert_eq!(
            move_leftovers(&locator, &new),
            vec![old.join("open-gen-studio.db")]
        );
        fs::remove_file(old.join("open-gen-studio.db")).unwrap();
        forget_move_leftovers(&locator, &new);
        assert!(!locator.join(LEFTOVERS_FILE).exists(), "empty list removed");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn never_offers_the_open_library_or_unknown_paths() {
        let base = tmp("safety");
        let library = base.join("lib");
        fs::create_dir_all(library.join("models")).unwrap();
        fs::create_dir_all(base.join("Documents")).unwrap();
        let locator = base.join("loc");
        record_move_leftovers(
            &locator,
            &[
                // The library moved back over its old copy: that is live data now.
                library.join("models").display().to_string(),
                // Not a library entry.
                base.join("Documents").display().to_string(),
                // Holds the open library.
                base.display().to_string(),
                "relative/models".into(),
            ],
        )
        .unwrap();
        assert!(move_leftovers(&locator, &library).is_empty());
        assert!(!safe_to_delete(&base.join("models"), &base));
        let _ = fs::remove_dir_all(&base);
    }
}
