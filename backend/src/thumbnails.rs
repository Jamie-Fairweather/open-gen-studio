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

/// Write `thumbnail.<ext>` into `dir`, then remove any other thumbnail variants. The type
/// (and so `ext`) comes from the bytes, so a `.jfif` or a file named without a dot works.
///
/// The image goes to a temporary file first and is only moved over the old one once it
/// is fully written, so a failed write leaves the previous thumbnail in place.
pub fn write_in_dir(dir: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let safe_ext = crate::image_bytes::image_extension(bytes)?;
    if !dir.is_dir() {
        return Err("pack directory does not exist".into());
    }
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
    use crate::image_bytes::tests::encoded;
    use crate::user_packs::tests::temp_root;
    use image::ImageFormat;

    #[test]
    fn replace_writes_new_file_then_drops_other_variants() {
        let dir = temp_root("thumb-replace");
        fs::write(dir.join("thumbnail.png"), b"old-png").unwrap();
        fs::write(dir.join("thumbnail.jpeg"), b"old-jpeg").unwrap();

        let webp = encoded(ImageFormat::WebP, 2, 2);
        let dest = write_in_dir(&dir, &webp).unwrap();
        assert_eq!(dest, dir.join("thumbnail.webp"));
        assert_eq!(find_in_dir(&dir), Some(dest.clone()));
        assert_eq!(fs::read(&dest).unwrap(), webp);
        assert!(!dir.join("thumbnail.png").exists());
        assert!(!dir.join("thumbnail.jpeg").exists());

        // Same type: replaced in place.
        let newer = encoded(ImageFormat::WebP, 3, 3);
        write_in_dir(&dir, &newer).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), newer);
        assert!(!dir.join("thumbnail.webp.part").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_type_comes_from_the_bytes_not_the_name() {
        let dir = temp_root("thumb-sniff");
        // A JPEG picked as `photo.jfif` (or `photo`) is saved as a `.jpg`.
        let dest = write_in_dir(&dir, &encoded(ImageFormat::Jpeg, 2, 2)).unwrap();
        assert_eq!(dest, dir.join("thumbnail.jpg"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_replace_keeps_the_old_thumbnail() {
        let dir = temp_root("thumb-replace-fail");
        fs::write(dir.join("thumbnail.jpg"), b"old").unwrap();
        // Something in the way of the new file: the move into place fails.
        fs::create_dir_all(dir.join("thumbnail.png")).unwrap();

        assert!(write_in_dir(&dir, &encoded(ImageFormat::Png, 2, 2)).is_err());
        assert_eq!(find_in_dir(&dir), Some(dir.join("thumbnail.jpg")));
        assert_eq!(fs::read(dir.join("thumbnail.jpg")).unwrap(), b"old");
        assert!(!dir.join("thumbnail.png.part").exists());

        // Bad input never touches the old file either: empty, or not PNG, JPEG or WebP
        // (whatever the file was called).
        assert!(write_in_dir(&dir, b"").is_err());
        assert!(write_in_dir(&dir, b"GIF89a\x01\0\x01\0").is_err());
        assert_eq!(fs::read(dir.join("thumbnail.jpg")).unwrap(), b"old");
        let _ = fs::remove_dir_all(&dir);
    }
}
