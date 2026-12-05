//! The control image and model a ControlNet generate uses. The Studio sends them in
//! `values.controlnet` ([`crate::recipe::ControlNetRequest`]); only a gallery image or an
//! image the user dropped, pasted or picked (an upload) is read, and the model must be a file
//! in the models folder the Blueprint's arch reads ControlNets from (the shared `controlnet`
//! folder, or `model_patches` for Z-Image's Fun ControlNets).

use super::img2img::input_image_file;
use crate::blueprints::ManifestFile;
use crate::prompt_tools::StagedInput;
use crate::recipe::{ArchControlNet, ControlNetRequest};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Error for a control image that is neither a gallery image nor an upload.
const NOT_ALLOWED: &str =
    "ControlNet can only use a gallery image or an image you dropped, pasted or picked.";

/// The control image's file (see [`input_image_file`]).
fn control_image_file(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    input_image_file(
        app,
        path,
        "The control image is gone. Pick it again.",
        NOT_ALLOWED,
    )
}

/// Where `request`'s model file sits under the models folder `models`, in `dir`.
///
/// # Errors
/// When the model name is not a plain file name.
fn model_path(models: &Path, dir: &str, request: &ControlNetRequest) -> Result<PathBuf, String> {
    Ok(models.join(crate::safe_path::model_file(dir, &request.model)?))
}

/// Check `request`'s model is a file in the models folder `models`, in the folder `support`'s
/// method reads.
///
/// # Errors
/// When it isn't there, in plain words.
fn check_model_in(
    models: &Path,
    request: &ControlNetRequest,
    support: ArchControlNet,
) -> Result<(), String> {
    let dir = support.method.models_dir();
    if model_path(models, dir, request)?.is_file() {
        return Ok(());
    }
    Err(format!(
        "The ControlNet model '{}' isn't in the {dir} models folder. Pick another, or add it there.",
        request.model
    ))
}

/// Refuse a ControlNet generate whose settings are not valid, whose Blueprint's arch takes no
/// ControlNet, or whose control image or model can't be read, so it fails when it is queued
/// instead of when its turn comes. A generate with no control image passes.
///
/// # Errors
/// What is wrong, in plain words.
pub(super) fn check_control_image(
    app: &AppHandle,
    manifest: &ManifestFile,
    values: &HashMap<String, serde_json::Value>,
) -> Result<(), String> {
    let Some((request, support)) = crate::recipe::controlnet_request(manifest, values)? else {
        return Ok(());
    };
    control_image_file(app, &request.path)?;
    check_model_in(&crate::comfy::models_dir(app)?, &request, support)
}

/// Copy the job's control image (if any) into ComfyUI's input folder and name the copy in
/// `values.controlnet`, ready for [`crate::recipe::compile`]. Checks the model is still
/// installed. The copy is deleted when the returned [`StagedInput`] drops, so keep it until
/// the run ends.
///
/// # Errors
/// When the ControlNet settings are not valid, the model is gone, or the control image can't
/// be read or copied.
pub(super) fn stage_control_image(
    app: &AppHandle,
    manifest: &ManifestFile,
    values: &mut HashMap<String, serde_json::Value>,
) -> Result<Option<StagedInput>, String> {
    let Some((request, support)) = crate::recipe::controlnet_request(manifest, values)? else {
        return Ok(None);
    };
    check_model_in(&crate::comfy::models_dir(app)?, &request, support)?;
    let file = control_image_file(app, &request.path)?;
    let staged = crate::prompt_tools::stage_controlnet_input(app, &file)?;
    crate::recipe::set_controlnet_image(values, &staged.filename())?;
    Ok(Some(staged))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{
        ControlNetMethod, ControlType, RecipeArch, CONTROLNET_MODELS_DIR, MODEL_PATCHES_DIR,
    };
    use crate::user_packs::tests::temp_root;
    use std::fs;

    fn request(model: &str) -> ControlNetRequest {
        ControlNetRequest {
            path: "C:/gallery/a.png".into(),
            control_type: ControlType::Canny,
            model: model.into(),
            strength: None,
            preprocess: false,
        }
    }

    const ADVANCED: ArchControlNet = ArchControlNet {
        family: RecipeArch::Sdxl,
        method: ControlNetMethod::ApplyAdvanced,
    };

    const FUN_PATCH: ArchControlNet = ArchControlNet {
        family: RecipeArch::ZImage,
        method: ControlNetMethod::FunModelPatch,
    };

    #[test]
    fn the_model_must_be_a_file_in_the_controlnet_folder() {
        let models = temp_root("controlnet-models");
        fs::create_dir_all(models.join(CONTROLNET_MODELS_DIR)).unwrap();
        fs::write(
            models.join(CONTROLNET_MODELS_DIR).join("canny.safetensors"),
            b"x",
        )
        .unwrap();
        fs::write(models.join("elsewhere.safetensors"), b"x").unwrap();

        assert_eq!(
            check_model_in(&models, &request("canny.safetensors"), ADVANCED),
            Ok(())
        );
        let err = check_model_in(&models, &request("depth.safetensors"), ADVANCED).unwrap_err();
        assert!(
            err.contains("isn't in the controlnet models folder"),
            "{err}"
        );
        // Never a file outside the folder.
        assert!(check_model_in(&models, &request("../elsewhere.safetensors"), ADVANCED).is_err());
        // A folder is not a model.
        fs::create_dir_all(models.join(CONTROLNET_MODELS_DIR).join("sub")).unwrap();
        assert!(check_model_in(&models, &request("sub"), ADVANCED).is_err());
        let _ = fs::remove_dir_all(&models);
    }

    #[test]
    fn a_fun_controlnet_must_be_a_file_in_the_model_patches_folder() {
        let models = temp_root("controlnet-model-patches");
        fs::create_dir_all(models.join(MODEL_PATCHES_DIR)).unwrap();
        fs::create_dir_all(models.join(CONTROLNET_MODELS_DIR)).unwrap();
        fs::write(models.join(MODEL_PATCHES_DIR).join("fun.safetensors"), b"x").unwrap();
        fs::write(
            models.join(CONTROLNET_MODELS_DIR).join("canny.safetensors"),
            b"x",
        )
        .unwrap();

        assert_eq!(
            check_model_in(&models, &request("fun.safetensors"), FUN_PATCH),
            Ok(())
        );
        // A `controlnet` file is not one Z-Image's `ModelPatchLoader` finds.
        let err = check_model_in(&models, &request("canny.safetensors"), FUN_PATCH).unwrap_err();
        assert!(
            err.contains("isn't in the model_patches models folder"),
            "{err}"
        );
        assert!(check_model_in(&models, &request("fun.safetensors"), ADVANCED).is_err());
        let _ = fs::remove_dir_all(&models);
    }
}
