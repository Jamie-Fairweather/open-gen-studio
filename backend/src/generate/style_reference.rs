//! The picture and models a style reference generate uses. The Studio sends the picture in
//! `values.styleReference` ([`crate::recipe::StyleReferenceRequest`]); only a gallery image
//! or an image the user dropped or picked (an upload) is read. The models are the catalog's
//! files for the way the Blueprint's arch runs it (`control_models::style_files`).

use super::img2img::input_image_file;
use crate::blueprints::ManifestFile;
use crate::prompt_tools::StagedInput;
use crate::recipe::StyleReference;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Error for a picture that is neither a gallery image nor an upload.
const NOT_ALLOWED: &str =
    "A style reference can only use a gallery image or an image you dropped, pasted or picked.";

/// The picture's file (see [`input_image_file`]).
fn style_image_file(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    input_image_file(
        app,
        path,
        "The style reference picture is gone. Pick it again.",
        NOT_ALLOWED,
    )
}

/// Check every file `style` loads is in the models folder `models`.
///
/// # Errors
/// When one is missing, naming the catalog row that installs them.
fn check_models_in(models: &Path, style: StyleReference) -> Result<(), String> {
    if crate::control_models::style_files(style)
        .iter()
        .all(|f| models.join(f.rel_path()).is_file())
    {
        return Ok(());
    }
    let name = crate::control_models::catalog_entry(crate::control_models::style_entry_id(style))
        .map_or("its models", |e| e.name);
    Err(format!(
        "The style reference needs {name}. Download it in the Style reference panel, then Generate again."
    ))
}

/// Refuse a style reference generate whose settings are not valid, whose Blueprint's arch
/// takes none, or whose picture or models can't be read, so it fails when it is queued
/// instead of when its turn comes. A generate with no style reference passes.
///
/// # Errors
/// What is wrong, in plain words.
pub(super) fn check_style_image(
    app: &AppHandle,
    manifest: &ManifestFile,
    values: &HashMap<String, serde_json::Value>,
) -> Result<(), String> {
    let Some((request, style)) = crate::recipe::style_reference_request(manifest, values)? else {
        return Ok(());
    };
    style_image_file(app, &request.path)?;
    check_models_in(&crate::comfy::models_dir(app)?, style)
}

/// Copy the job's style reference picture (if any) into ComfyUI's input folder and name the
/// copy in `values.styleReference`, ready for [`crate::recipe::compile`]. Checks the models
/// are still installed. The copy is deleted when the returned [`StagedInput`] drops, so keep
/// it until the run ends.
///
/// # Errors
/// When the settings are not valid, a model is gone, or the picture can't be read or copied.
pub(super) fn stage_style_image(
    app: &AppHandle,
    manifest: &ManifestFile,
    values: &mut HashMap<String, serde_json::Value>,
) -> Result<Option<StagedInput>, String> {
    let Some((request, style)) = crate::recipe::style_reference_request(manifest, values)? else {
        return Ok(None);
    };
    check_models_in(&crate::comfy::models_dir(app)?, style)?;
    let file = style_image_file(app, &request.path)?;
    let staged = crate::prompt_tools::stage_style_input(app, &file)?;
    crate::recipe::set_style_reference_image(values, &staged.filename())?;
    Ok(Some(staged))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_packs::tests::temp_root;
    use std::fs;

    #[test]
    fn every_model_a_style_reference_loads_must_be_installed() {
        for style in [
            StyleReference::IpAdapterSd15,
            StyleReference::IpAdapterSdxl,
            StyleReference::FluxRedux,
            StyleReference::FluxUso,
            StyleReference::Krea2StyleLora,
        ] {
            // Both IP-Adapters share their encoder, as Redux and USO do: a folder each.
            let models = temp_root("style-models");
            let err = check_models_in(&models, style).unwrap_err();
            assert!(
                err.contains("Download it in the Style reference panel"),
                "{err}"
            );
            let files = crate::control_models::style_files(style);
            // Each file alone is not enough: an adapter reads the picture through its
            // encoder, and USO's projector needs its LoRA.
            for (i, file) in files.iter().enumerate() {
                let path = models.join(file.rel_path());
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, b"w").unwrap();
                assert_eq!(
                    check_models_in(&models, style).is_ok(),
                    i == files.len() - 1,
                    "{style:?}"
                );
            }
            let _ = fs::remove_dir_all(&models);
        }
    }
}
