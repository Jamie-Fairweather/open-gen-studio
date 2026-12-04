//! One check for every untrusted relative path (manifest model paths and filenames,
//! LoRA variants, archive entry names, IPC arguments) before it is joined under a root
//! folder.
//!
//! Checking only for `..` and `is_absolute()` is not enough on Windows: joining a
//! root-relative (`\Users\x`), drive-relative (`C:x`) or UNC (`\\server\share`) path
//! replaces the root instead of nesting under it, and `a:b` names an NTFS alternate
//! data stream. So a path is accepted only when every part is an ordinary name.

use std::path::{Component, Path, PathBuf};

/// Parse `rel` as a plain relative path: one or more ordinary names separated by `/` or
/// `\` (both count on every platform, so a check made on one OS holds on another).
///
/// Rejects an empty path, empty segments (so any leading separator, which covers
/// root-relative and UNC paths), `.` and `..`, any `:` (drive prefixes and alternate
/// data streams), NUL, and names ending in a dot or space (Windows drops those, so
/// `.. ` would act as `..`).
///
/// # Errors
/// When `rel` breaks any of the rules above.
pub(crate) fn safe_relative_path(rel: &str) -> Result<PathBuf, String> {
    let unsafe_path = || format!("unsafe path: {rel:?}");
    if rel.is_empty() || rel.contains([':', '\0']) {
        return Err(unsafe_path());
    }
    let mut out = PathBuf::new();
    for segment in rel.split(['/', '\\']) {
        if segment.is_empty() || segment == "." || segment == ".." || segment.ends_with(['.', ' '])
        {
            return Err(unsafe_path());
        }
        out.push(segment);
    }
    // The platform's own parser must agree that only ordinary names are left.
    if !only_normal_components(&out) {
        return Err(unsafe_path());
    }
    Ok(out)
}

/// One file or folder name: [`safe_relative_path`] with no separators.
///
/// # Errors
/// When `name` is not a safe relative path or has more than one part.
pub(crate) fn safe_file_name(name: &str) -> Result<&str, String> {
    let path = safe_relative_path(name)?;
    if path.components().count() != 1 {
        return Err(format!("unsafe file name: {name:?}"));
    }
    Ok(name)
}

/// Where a model file lives relative to the models folder: the `dir` it belongs in
/// (trailing separators allowed, e.g. `loras/`) plus a single-name `filename`.
///
/// # Errors
/// When either part could land outside the models folder.
pub(crate) fn model_file(dir: &str, filename: &str) -> Result<PathBuf, String> {
    let dir = safe_relative_path(dir.trim_end_matches(['/', '\\']))?;
    Ok(dir.join(safe_file_name(filename)?))
}

/// Join `rel` (from [`safe_relative_path`] or [`model_file`]) under `root` and check on
/// disk that it still lands inside `root`: the deepest existing folder above the target
/// is resolved through links (symlinks, junctions) and must sit inside the resolved
/// root. Use this before writing or deleting.
///
/// While `root` does not exist yet nothing on disk can redirect the join, so the plain
/// join is returned.
///
/// # Errors
/// When `rel` is not a plain relative path, or a link inside `root` points outside it.
pub(crate) fn contained_join(root: &Path, rel: &Path) -> Result<PathBuf, String> {
    if rel.as_os_str().is_empty() || !only_normal_components(rel) {
        return Err(format!("unsafe path: {}", rel.display()));
    }
    let joined = root.join(rel);
    let Ok(canonical_root) = root.canonicalize() else {
        return Ok(joined);
    };
    let mut dir = joined.parent();
    while let Some(d) = dir {
        if let Ok(canonical) = d.canonicalize() {
            if canonical.starts_with(&canonical_root) {
                return Ok(joined);
            }
            return Err(format!(
                "{} leads outside {} (through a link)",
                rel.display(),
                root.display()
            ));
        }
        dir = d.parent();
    }
    Ok(joined)
}

fn only_normal_components(path: &Path) -> bool {
    path.components().all(|c| matches!(c, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_packs::tests::temp_root;
    use std::fs;

    #[test]
    fn plain_relative_paths_are_accepted() {
        for (input, parts) in [
            ("vae", vec!["vae"]),
            ("loras/flux", vec!["loras", "flux"]),
            ("loras\\flux", vec!["loras", "flux"]),
            ("model v2.safetensors", vec!["model v2.safetensors"]),
            (".hidden", vec![".hidden"]),
            ("a..b.safetensors", vec!["a..b.safetensors"]),
        ] {
            let want: PathBuf = parts.iter().collect();
            assert_eq!(safe_relative_path(input).unwrap(), want, "{input:?}");
        }
    }

    #[test]
    fn escaping_paths_are_rejected() {
        for bad in [
            "",
            "..",
            ".",
            "../x",
            "a/../b",
            "a/./b",
            // Windows root-relative, drive-relative, absolute and UNC.
            "\\x",
            "\\Users\\me\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup",
            "/etc/passwd",
            "C:x",
            "C:\\x",
            "c:/x",
            "\\\\server\\share\\x",
            "//server/share/x",
            "\\\\?\\C:\\x",
            // Alternate data streams and other colons.
            "a:b",
            "model.safetensors:evil",
            // Names Windows would silently shorten into `..` or `.`.
            "...",
            ".. ",
            "a/.. /b",
            "x.",
            // Empty segments and stray bytes.
            "a//b",
            "a/",
            "a\0b",
        ] {
            assert!(
                safe_relative_path(bad).is_err(),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn file_names_have_exactly_one_part() {
        assert_eq!(safe_file_name("ae.safetensors").unwrap(), "ae.safetensors");
        for bad in ["a/b", "a\\b", "\\x", "C:x", "a:b", "..", ""] {
            assert!(safe_file_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn model_file_joins_dir_and_name() {
        let want: PathBuf = ["loras", "x.safetensors"].iter().collect();
        assert_eq!(model_file("loras", "x.safetensors").unwrap(), want);
        assert_eq!(model_file("loras/", "x.safetensors").unwrap(), want);
        let nested: PathBuf = ["loras", "flux", "x.safetensors"].iter().collect();
        assert_eq!(model_file("loras\\flux", "x.safetensors").unwrap(), nested);
        for (dir, name) in [
            ("", "x.safetensors"),
            ("/", "x.safetensors"),
            ("\\Users\\me", "x.safetensors"),
            ("C:vae", "x.safetensors"),
            ("vae", "C:x"),
            ("vae", "a:b"),
            ("vae", "sub/x"),
            ("vae", "\\x"),
            ("..", "x"),
            ("vae", ".."),
            ("\\\\server\\share", "x"),
        ] {
            assert!(model_file(dir, name).is_err(), "{dir:?} + {name:?}");
        }
    }

    #[test]
    fn contained_join_allows_new_and_existing_folders() {
        let root = temp_root("safe-path-join");
        let rel = model_file("vae", "ae.safetensors").unwrap();
        // Parent not created yet.
        assert_eq!(contained_join(&root, &rel).unwrap(), root.join(&rel));
        fs::create_dir_all(root.join("vae")).unwrap();
        assert_eq!(contained_join(&root, &rel).unwrap(), root.join(&rel));
        // Root not created yet.
        let missing = root.join("missing-root");
        assert_eq!(contained_join(&missing, &rel).unwrap(), missing.join(&rel));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn contained_join_rejects_unchecked_relative_paths() {
        let root = temp_root("safe-path-raw");
        for bad in ["", "..", "../x", "/x"] {
            assert!(contained_join(&root, Path::new(bad)).is_err(), "{bad:?}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn contained_join_rejects_a_junction_that_leads_outside() {
        let base = temp_root("safe-path-junction");
        let (root, outside) = (base.join("models"), base.join("outside"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        // Junctions need no admin rights, unlike symlinks.
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(root.join("vae"))
            .arg(&outside)
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "mklink /J failed");

        let rel = model_file("vae", "ae.safetensors").unwrap();
        let err = contained_join(&root, &rel).unwrap_err();
        assert!(err.contains("outside"), "{err}");
        let deeper = model_file("vae/sub", "ae.safetensors").unwrap();
        assert!(contained_join(&root, &deeper).is_err());
        // A plain folder next to it is still fine.
        let ok = model_file("unet", "a.safetensors").unwrap();
        assert!(contained_join(&root, &ok).is_ok());

        let _ = fs::remove_dir(root.join("vae"));
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn contained_join_rejects_a_symlink_that_leads_outside() {
        let base = temp_root("safe-path-symlink");
        let (root, outside) = (base.join("models"), base.join("outside"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("vae")).unwrap();
        let rel = model_file("vae", "ae.safetensors").unwrap();
        assert!(contained_join(&root, &rel).is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
