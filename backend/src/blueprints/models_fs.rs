use std::fs;
use std::path::Path;
use tauri::AppHandle;

use crate::comfy;

use super::paths::{open_dir_in_os, path_for_asset_protocol};
use super::types::ModelFileEntry;

pub fn open_models_dir(app: &AppHandle) -> Result<String, String> {
    let dir = comfy::models_dir(app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_dir_in_os(&dir)?;
    Ok(path_for_asset_protocol(dir))
}

/// List files under the shared models library (relative path + size).
pub fn list_model_files(app: &AppHandle) -> Result<Vec<ModelFileEntry>, String> {
    let root = comfy::models_dir(app)?;
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    list_files_under(&root)
}

/// Every file under `root`, sorted by relative path. Linked folders (symlinks,
/// junctions) are not followed, so a link loop can't hang the listing; a linked file is
/// listed with its target's size. Only an unreadable `root` is an error: an unreadable
/// folder or entry below it is skipped.
fn list_files_under(root: &Path) -> Result<Vec<ModelFileEntry>, String> {
    let entries = fs::read_dir(root).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    collect_model_files(root, entries, &mut out);
    out.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(out)
}

fn collect_model_files(root: &Path, entries: fs::ReadDir, out: &mut Vec<ModelFileEntry>) {
    for entry in entries.flatten() {
        let path = entry.path();
        // `DirEntry::file_type` does not follow links.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let bytes = if kind.is_dir() {
            match fs::read_dir(&path) {
                Ok(sub) => collect_model_files(root, sub, out),
                Err(e) => log::warn!("models list: skipping {}: {e}", path.display()),
            }
            continue;
        } else if kind.is_file() {
            entry.metadata().map(|m| m.len()).unwrap_or(0)
        } else {
            // A link: list it only when it points at a file; never walk into a folder.
            match fs::metadata(&path) {
                Ok(target) if target.is_file() => target.len(),
                _ => continue,
            }
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push(ModelFileEntry {
            relative_path: rel,
            bytes,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_packs::tests::temp_root;

    fn names(list: &[ModelFileEntry]) -> Vec<&str> {
        list.iter().map(|e| e.relative_path.as_str()).collect()
    }

    #[test]
    fn lists_nested_files_with_sizes() {
        let root = temp_root("models-list");
        fs::create_dir_all(root.join("vae")).unwrap();
        fs::create_dir_all(root.join("loras").join("flux")).unwrap();
        fs::write(root.join("vae").join("ae.safetensors"), b"abc").unwrap();
        fs::write(
            root.join("loras").join("flux").join("x.safetensors"),
            b"12345",
        )
        .unwrap();

        let list = list_files_under(&root).unwrap();
        assert_eq!(
            names(&list),
            ["loras/flux/x.safetensors", "vae/ae.safetensors"]
        );
        assert_eq!(list[0].bytes, 5);
        assert_eq!(list[1].bytes, 3);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn does_not_follow_a_junction_loop() {
        let root = temp_root("models-list-junction");
        fs::create_dir_all(root.join("vae")).unwrap();
        fs::write(root.join("vae").join("ae.safetensors"), b"abc").unwrap();
        // `vae/loop` points back at the models folder.
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(root.join("vae").join("loop"))
            .arg(&root)
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "mklink /J failed");

        let list = list_files_under(&root).unwrap();
        assert_eq!(names(&list), ["vae/ae.safetensors"]);
        let _ = fs::remove_dir(root.join("vae").join("loop"));
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_a_symlink_loop_but_lists_linked_files() {
        let root = temp_root("models-list-symlink");
        fs::create_dir_all(root.join("vae")).unwrap();
        fs::write(root.join("vae").join("ae.safetensors"), b"abc").unwrap();
        std::os::unix::fs::symlink(&root, root.join("vae").join("loop")).unwrap();
        std::os::unix::fs::symlink(
            root.join("vae").join("ae.safetensors"),
            root.join("vae").join("alias.safetensors"),
        )
        .unwrap();

        let list = list_files_under(&root).unwrap();
        assert_eq!(
            names(&list),
            ["vae/ae.safetensors", "vae/alias.safetensors"]
        );
        assert_eq!(list[1].bytes, 3);
        let _ = fs::remove_dir_all(&root);
    }
}
