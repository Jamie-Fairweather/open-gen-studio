//! Shared pack thumbnails (`thumbnail.png` / `.jpg` / `.webp` in a pack directory).

use std::fs;
use std::path::{Path, PathBuf};

const CANDIDATES: &[&str] = &[
    "thumbnail.png",
    "thumbnail.jpg",
    "thumbnail.jpeg",
    "thumbnail.webp",
];

pub fn find_in_dir(dir: &Path) -> Option<PathBuf> {
    CANDIDATES
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
}

fn normalize_ext(ext: &str) -> Result<&'static str, String> {
    match ext
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => Ok("png"),
        "jpg" | "jpeg" => Ok("jpg"),
        "webp" => Ok("webp"),
        other => Err(format!(
            "unsupported thumbnail type '{other}' - use png, jpg, or webp"
        )),
    }
}

/// Write `thumbnail.<ext>` into `dir`, then remove any other thumbnail variants.
///
/// The image goes to a temporary file first and is only moved over the old one once it
/// is fully written, so a failed write leaves the previous thumbnail in place.
pub fn write_in_dir(dir: &Path, bytes: &[u8], ext: &str) -> Result<PathBuf, String> {
    if bytes.is_empty() {
        return Err("empty image data".into());
    }
    if !dir.is_dir() {
        return Err("pack directory does not exist".into());
    }
    let safe_ext = normalize_ext(ext)?;
    let dest = dir.join(format!("thumbnail.{safe_ext}"));
    let tmp = dir.join(format!("thumbnail.{safe_ext}.part"));
    if let Err(e) = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, &dest)) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("could not save thumbnail: {e}"));
    }
    remove_variants(dir, Some(&dest))?;
    Ok(dest)
}

/// Remove every thumbnail variant from `dir`.
pub fn clear_in_dir(dir: &Path) -> Result<(), String> {
    remove_variants(dir, None)
}

fn remove_variants(dir: &Path, keep: Option<&Path>) -> Result<(), String> {
    for name in CANDIDATES {
        let path = dir.join(name);
        if Some(path.as_path()) != keep && path.is_file() {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_packs::tests::temp_root;

    #[test]
    fn replace_writes_new_file_then_drops_other_variants() {
        let dir = temp_root("thumb-replace");
        fs::write(dir.join("thumbnail.png"), b"old-png").unwrap();
        fs::write(dir.join("thumbnail.jpeg"), b"old-jpeg").unwrap();

        let dest = write_in_dir(&dir, b"new-webp", "WEBP").unwrap();
        assert_eq!(dest, dir.join("thumbnail.webp"));
        assert_eq!(find_in_dir(&dir), Some(dest.clone()));
        assert_eq!(fs::read(&dest).unwrap(), b"new-webp");
        assert!(!dir.join("thumbnail.png").exists());
        assert!(!dir.join("thumbnail.jpeg").exists());

        // Same type: replaced in place.
        write_in_dir(&dir, b"newer-webp", "webp").unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"newer-webp");
        assert!(!dir.join("thumbnail.webp.part").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_replace_keeps_the_old_thumbnail() {
        let dir = temp_root("thumb-replace-fail");
        fs::write(dir.join("thumbnail.jpg"), b"old").unwrap();
        // Something in the way of the new file: the move into place fails.
        fs::create_dir_all(dir.join("thumbnail.png")).unwrap();

        assert!(write_in_dir(&dir, b"new", "png").is_err());
        assert_eq!(find_in_dir(&dir), Some(dir.join("thumbnail.jpg")));
        assert_eq!(fs::read(dir.join("thumbnail.jpg")).unwrap(), b"old");
        assert!(!dir.join("thumbnail.png.part").exists());

        // Bad input never touches the old file either.
        assert!(write_in_dir(&dir, b"", "png").is_err());
        assert!(write_in_dir(&dir, b"x", "gif").is_err());
        assert_eq!(fs::read(dir.join("thumbnail.jpg")).unwrap(), b"old");
        let _ = fs::remove_dir_all(&dir);
    }
}
