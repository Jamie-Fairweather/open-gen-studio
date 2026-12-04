//! The image a Vary (img2img) generate starts from. The Studio sends its path in
//! `values.img2img` ([`crate::recipe::Img2ImgRequest`]); only a gallery image or an image the
//! user dropped, pasted or picked (an upload) is read, never any other file on disk.

use super::gallery::ensure_under_gallery;
use crate::prompt_tools::StagedInput;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Error for a start image that is neither a gallery image nor an upload.
const NOT_ALLOWED: &str =
    "Vary can only start from a gallery image or an image you dropped, pasted or picked.";

/// An image a generate reads (a Vary's start image, a ControlNet's control image): `path`
/// when it exists and is a gallery image or an upload. `gone` and `not_allowed` are the
/// errors for a missing file and for any other file on disk.
///
/// # Errors
/// When the file is gone, or is some other file on disk.
pub(super) fn input_image_file(
    app: &AppHandle,
    path: &str,
    gone: &str,
    not_allowed: &str,
) -> Result<PathBuf, String> {
    let file = Path::new(path);
    if !file.is_file() {
        return Err(gone.into());
    }
    if let Ok(resolved) = ensure_under_gallery(app, file) {
        return Ok(resolved);
    }
    if crate::prompt_tools::is_saved_upload(app, file)? {
        return Ok(file.to_path_buf());
    }
    Err(not_allowed.into())
}

/// The start image's file (see [`input_image_file`]).
fn start_image_file(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    input_image_file(
        app,
        path,
        "The image to start from is gone. Pick it again.",
        NOT_ALLOWED,
    )
}

/// The inpaint mask's file (see [`input_image_file`]): the Studio saves a painted mask as an
/// upload.
fn mask_file(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    input_image_file(
        app,
        path,
        "The inpaint mask is gone. Paint it again.",
        "Inpaint can only use a mask painted in the app.",
    )
}

/// Refuse a Vary whose settings are not valid or whose start image (or inpaint mask) can't be
/// read, so it fails when it is queued instead of when its turn comes. A generate with no
/// start image passes.
///
/// # Errors
/// What is wrong, in plain words.
pub(super) fn check_start_image(
    app: &AppHandle,
    values: &HashMap<String, serde_json::Value>,
) -> Result<(), String> {
    if let Some(request) = crate::recipe::read_img2img(values)? {
        start_image_file(app, &request.path)?;
        if let Some(mask) = request.mask() {
            mask_file(app, mask)?;
        }
    }
    Ok(())
}

/// Copy the job's start image (if any) and its inpaint mask (if any) into ComfyUI's input
/// folder and name the copies in `values.img2img`, ready for [`crate::recipe::compile`]. The
/// mask is written at the start image's size, so the graph can lay it over the image pixel
/// for pixel. The copies are deleted when the returned [`StagedInput`]s drop, so keep them
/// until the run ends.
///
/// # Errors
/// When the Vary settings are not valid, or the start image or mask can't be read or copied.
pub(super) fn stage_start_image(
    app: &AppHandle,
    values: &mut HashMap<String, serde_json::Value>,
) -> Result<Vec<StagedInput>, String> {
    let Some(request) = crate::recipe::read_img2img(values)? else {
        return Ok(Vec::new());
    };
    let file = start_image_file(app, &request.path)?;
    let image = crate::prompt_tools::stage_img2img_input(app, &file)?;
    crate::recipe::set_img2img_image(values, &image.filename())?;
    let mut staged = vec![image];
    if let Some(mask) = request.mask() {
        let mask = mask_file(app, mask)?;
        let size = crate::prompt_tools::displayed_size(&file)?;
        let mask = crate::prompt_tools::stage_mask_input(app, &mask, size)?;
        crate::recipe::set_img2img_mask(values, &mask.filename())?;
        staged.push(mask);
    }
    Ok(staged)
}

/// The gallery row a Vary started from, for the new image's record.
pub(super) fn start_image_source_id(values: &HashMap<String, serde_json::Value>) -> Option<String> {
    crate::recipe::read_img2img(values)
        .ok()
        .flatten()?
        .source_id
        .filter(|id| !id.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_vary_records_the_gallery_image_it_started_from() {
        let values = |img2img| HashMap::from([("img2img".to_string(), img2img)]);
        assert_eq!(
            start_image_source_id(&values(
                json!({ "path": "a.png", "denoise": 0.5, "sourceId": "g1" })
            )),
            Some("g1".into())
        );
        // A dropped image has no gallery row; nor does a generate from noise.
        assert_eq!(
            start_image_source_id(&values(json!({ "path": "a.png" }))),
            None
        );
        assert_eq!(
            start_image_source_id(&values(json!({ "path": "a.png", "sourceId": " " }))),
            None
        );
        assert_eq!(start_image_source_id(&HashMap::new()), None);
    }
}
