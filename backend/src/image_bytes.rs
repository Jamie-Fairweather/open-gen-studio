//! Checks for image bytes the webview hands over (Prompt Tools uploads and pastes, pack
//! thumbnails). The type always comes from the bytes, never from a file name, so a
//! `photo.jfif` or a file named without a dot is judged by what it really is.

use image::ImageFormat;

/// Largest image the app takes from the webview, in bytes (50 MiB). Kept in step with
/// `MAX_IMAGE_BYTES` in `frontend/lib/host/raw-image.ts`, which refuses bigger files before
/// they are sent.
pub(crate) const MAX_IMAGE_BYTES: usize = 50 * 1024 * 1024;

/// Said when bytes are not an image type the app keeps.
pub(crate) const UNSUPPORTED_IMAGE: &str =
    "That file isn't a PNG, JPEG or WebP image. Use one of those.";

/// File extension for an image of `format`, or `None` for a type the app doesn't keep.
pub(crate) fn format_extension(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Png => Some("png"),
        ImageFormat::Jpeg => Some("jpg"),
        ImageFormat::WebP => Some("webp"),
        _ => None,
    }
}

/// The extension (`png`, `jpg` or `webp`) to save `bytes` under, judged by the bytes.
///
/// # Errors
/// When `bytes` is empty, larger than [`MAX_IMAGE_BYTES`], or not a PNG, JPEG or WebP image.
pub(crate) fn image_extension(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.is_empty() {
        return Err("empty image data".into());
    }
    check_size(bytes.len())?;
    image::guess_format(bytes)
        .ok()
        .and_then(format_extension)
        .ok_or_else(|| UNSUPPORTED_IMAGE.to_string())
}

/// Errors when an image of `len` bytes is over [`MAX_IMAGE_BYTES`].
///
/// # Errors
/// When `len` is over the cap.
pub(crate) fn check_size(len: usize) -> Result<(), String> {
    if len > MAX_IMAGE_BYTES {
        return Err(format!(
            "That image is {} MB. Use one under {} MB.",
            len.div_ceil(1024 * 1024),
            MAX_IMAGE_BYTES / (1024 * 1024)
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    /// A small image of `format`, encoded.
    pub(crate) fn encoded(format: ImageFormat, w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(w, h)
            .write_to(&mut out, format)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn the_type_comes_from_the_bytes() {
        assert_eq!(image_extension(&encoded(ImageFormat::Png, 2, 2)), Ok("png"));
        assert_eq!(
            image_extension(&encoded(ImageFormat::Jpeg, 2, 2)),
            Ok("jpg")
        );
        assert_eq!(
            image_extension(&encoded(ImageFormat::WebP, 2, 2)),
            Ok("webp")
        );
        // A BMP (and HEIC, AVIF, GIF…) is refused with the plain message.
        assert_eq!(
            image_extension(b"BM\x1e\0\0\0\0\0\0\0\x1a\0\0\0"),
            Err(UNSUPPORTED_IMAGE.to_string())
        );
        assert!(image_extension(b"").is_err());
        assert!(image_extension(b"<svg/>").is_err());
    }

    #[test]
    fn images_over_the_cap_are_refused() {
        assert!(check_size(MAX_IMAGE_BYTES).is_ok());
        let err = check_size(MAX_IMAGE_BYTES + 1).unwrap_err();
        assert!(err.contains("under 50 MB"), "{err}");
    }
}
