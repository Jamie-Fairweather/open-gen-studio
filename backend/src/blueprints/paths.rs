use std::fs;
use std::path::{Path, PathBuf};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};

/// Resolve the Official blueprints directory (bundled resources, with repo fallback in dev).
pub fn official_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    // In dev, prefer the live repo folder so newly added files (e.g. thumbnail.png)
    // show up without waiting for Tauri to re-copy bundled resources into target/.
    #[cfg(debug_assertions)]
    {
        candidates.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("content")
                .join("blueprints"),
        );
    }

    for rel in ["blueprints", "_up_/blueprints"] {
        if let Ok(p) = app.path().resolve(rel, BaseDirectory::Resource) {
            candidates.push(p);
        }
    }
    if let Ok(resource) = app.path().resource_dir() {
        candidates.push(resource.join("_up_").join("blueprints"));
        candidates.push(resource.join("blueprints"));
    }

    // Intentionally no release fallback to CARGO_MANIFEST_DIR — that path only
    // exists on the build machine and masked empty Store packages in certification.

    for path in candidates {
        if path.is_dir() {
            return Ok(path);
        }
    }
    Err("Official blueprints directory not found".into())
}

/// User-created blueprints live under app data - never under Official.
pub fn user_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::app_paths::app_data_dir(app)?
        .join("blueprints")
        .join("user");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub(crate) fn validate_blueprint_id(blueprint_id: &str) -> Result<(), String> {
    if blueprint_id.is_empty()
        || blueprint_id.contains("..")
        || blueprint_id.contains('/')
        || blueprint_id.contains('\\')
        || !blueprint_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(
            "invalid blueprint id (use lowercase letters, numbers, hyphen, underscore)".into(),
        );
    }
    Ok(())
}

// A Mine Blueprint keeps the plain id and a shadowed Official copy is `official@<id>`.
// LoRA packs use the same references, so the helpers live with the shared pack rules.
pub(crate) use crate::user_packs::{official_ref, split_ref};

pub fn open_user_blueprints_dir(app: &AppHandle) -> Result<String, String> {
    let dir = user_dir(app)?;
    open_dir_in_os(&dir)?;
    Ok(path_for_asset_protocol(dir))
}

pub(crate) fn open_dir_in_os(dir: &Path) -> Result<(), String> {
    open_path_in_os(dir)
}

/// Open a directory, or reveal a file in the OS file manager.
pub(crate) fn open_path_in_os(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        crate::process_cmd::new("explorer")
            .arg(explorer_arg(path, path.is_file()))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        if path.is_file() {
            crate::process_cmd::new("open")
                .args(["-R", &path.display().to_string()])
                .spawn()
                .map_err(|e| e.to_string())?;
        } else {
            crate::process_cmd::new("open")
                .arg(path)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    #[cfg(target_os = "linux")]
    {
        let target = if path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        crate::process_cmd::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The `explorer.exe` argument that opens `path`: `/select,<file>` highlights a
/// file in its folder, a folder opens as is.
///
/// Explorer does not understand `\\?\` paths (what `canonicalize` returns, e.g. for
/// gallery images) and opens a default folder instead, so the prefix is dropped.
#[cfg(any(windows, test))]
fn explorer_arg(path: &Path, is_file: bool) -> std::ffi::OsString {
    let plain = match path.to_str() {
        Some(s) => crate::app_paths::strip_verbatim_prefix(s).into(),
        None => path.as_os_str().to_os_string(),
    };
    if is_file {
        // One argument; the path must not be quoted separately from `/select,`.
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(plain);
        arg
    } else {
        plain
    }
}

/// Normalize paths for `convertFileSrc` (strip Windows `\\?\` canonicalize prefix).
pub(crate) fn path_for_asset_protocol(path: PathBuf) -> String {
    let path = path.canonicalize().unwrap_or(path);
    crate::app_paths::strip_verbatim_prefix(&path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_gets_plain_paths_without_the_verbatim_prefix() {
        let file = Path::new(r"\\?\C:\Users\me\Open Gen Studio\gallery\2026-12-04\a b.png");
        assert_eq!(
            explorer_arg(file, true),
            r"/select,C:\Users\me\Open Gen Studio\gallery\2026-12-04\a b.png"
        );
        assert_eq!(
            explorer_arg(Path::new(r"\\?\D:\library\gallery"), false),
            r"D:\library\gallery"
        );
        assert_eq!(
            explorer_arg(Path::new(r"\\?\UNC\nas\share\gallery\x.png"), true),
            r"/select,\\nas\share\gallery\x.png"
        );
        // Paths that never had the prefix pass through.
        assert_eq!(
            explorer_arg(Path::new(r"C:\logs\comfyui.log"), true),
            r"/select,C:\logs\comfyui.log"
        );
        assert_eq!(explorer_arg(Path::new(r"C:\logs"), false), r"C:\logs");
    }
}
