//! The pictures a gallery image was made from (its start image and inpaint mask, its control
//! image, its style reference), found again for Reuse all settings.

use crate::ipc::{ReuseImage, ReuseImages};
use serde_json::Value;

/// The text field `key` of the record `value`, when it is not blank.
fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

/// The pictures `values` (a gallery image's stored values) name that are still there.
///
/// `gallery_file` gives a gallery row's file when the row is still in the gallery and its
/// file is on disk; `readable` says whether a file is on disk and one a generate may read (a
/// gallery image or an upload). A start image is found by its gallery row first, then by its
/// stored path; its mask only along with it. Anything gone, or never there, is `None`.
pub fn find_reuse_images(
    values: &Value,
    gallery_file: impl Fn(&str) -> Option<String>,
    readable: impl Fn(&str) -> bool,
) -> ReuseImages {
    let by_path = |record: &Value| {
        text(record, "path")
            .filter(|path| readable(path))
            .map(|path| ReuseImage {
                path: path.to_string(),
                source_id: None,
            })
    };
    let img2img = values.get("img2img").filter(|v| v.is_object());
    let start_image = img2img.and_then(|record| {
        text(record, "sourceId")
            .and_then(|id| {
                gallery_file(id).map(|path| ReuseImage {
                    path,
                    source_id: Some(id.to_string()),
                })
            })
            .or_else(|| by_path(record))
    });
    let mask_path = img2img
        .filter(|_| start_image.is_some())
        .and_then(|record| text(record, "maskPath"))
        .filter(|path| readable(path))
        .map(str::to_string);
    ReuseImages {
        start_image,
        mask_path,
        control_image: values.get("controlnet").and_then(by_path),
        style_image: values.get("styleReference").and_then(by_path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Gallery row `g1` is still there, at `gallery/g1.png`; no other row is.
    fn gallery_file(id: &str) -> Option<String> {
        (id == "g1").then(|| "gallery/g1.png".to_string())
    }

    /// Only these files are on disk.
    fn readable(path: &str) -> bool {
        [
            "gallery/g1.png",
            "upload.png",
            "mask.png",
            "control.png",
            "style.png",
        ]
        .contains(&path)
    }

    fn find(values: Value) -> ReuseImages {
        find_reuse_images(&values, gallery_file, readable)
    }

    fn image(path: &str, source_id: Option<&str>) -> Option<ReuseImage> {
        Some(ReuseImage {
            path: path.into(),
            source_id: source_id.map(Into::into),
        })
    }

    #[test]
    fn a_start_image_is_found_by_its_gallery_row_first() {
        // The row's file, even when the stored path moved or is gone.
        let found = find(json!({ "img2img": { "path": "old/g1.png", "sourceId": "g1" } }));
        assert_eq!(found.start_image, image("gallery/g1.png", Some("g1")));
    }

    #[test]
    fn a_start_image_whose_row_is_gone_is_found_by_its_path() {
        let found = find(json!({ "img2img": { "path": "upload.png", "sourceId": "gone" } }));
        assert_eq!(found.start_image, image("upload.png", None));
        let found = find(json!({ "img2img": { "path": "upload.png", "sourceId": " " } }));
        assert_eq!(found.start_image, image("upload.png", None));
        let found = find(json!({ "img2img": { "path": "upload.png" } }));
        assert_eq!(found.start_image, image("upload.png", None));
    }

    #[test]
    fn a_start_image_gone_by_row_and_path_is_none_and_so_is_its_mask() {
        let found = find(json!({
            "img2img": { "path": "deleted.png", "sourceId": "gone", "maskPath": "mask.png" }
        }));
        assert_eq!(found, ReuseImages::default());
    }

    #[test]
    fn a_mask_is_found_with_its_start_image_unless_it_is_gone() {
        let found = find(json!({
            "img2img": { "path": "upload.png", "maskPath": "mask.png", "denoise": 1.0 }
        }));
        assert_eq!(found.mask_path.as_deref(), Some("mask.png"));
        let found = find(json!({
            "img2img": { "path": "upload.png", "maskPath": "swept.png" }
        }));
        assert_eq!(found.start_image, image("upload.png", None));
        assert_eq!(found.mask_path, None);
    }

    #[test]
    fn the_control_image_and_style_reference_are_found_by_path() {
        let found = find(json!({
            "controlnet": { "path": "control.png", "controlType": "depth", "model": "d.safetensors" },
            "styleReference": { "path": "style.png", "strength": 0.5 },
        }));
        assert_eq!(found.control_image, image("control.png", None));
        assert_eq!(found.style_image, image("style.png", None));
        let found = find(json!({
            "controlnet": { "path": "gone.png" },
            "styleReference": { "path": "" },
        }));
        assert_eq!((found.control_image, found.style_image), (None, None));
    }

    #[test]
    fn an_image_made_from_noise_names_nothing() {
        assert_eq!(find(json!({ "seed": 1 })), ReuseImages::default());
        assert_eq!(find(json!({ "img2img": null })), ReuseImages::default());
        assert_eq!(find(json!({ "img2img": "junk" })), ReuseImages::default());
        assert_eq!(find(Value::Null), ReuseImages::default());
    }
}
