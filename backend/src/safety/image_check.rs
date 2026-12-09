//! The image check: when a generate from an Official Blueprint starts from a picture (a Vary,
//! inpaint or outpaint start image, a style reference or a ControlNet control image), each
//! finished image is scored by an open-source nudity classifier before it is saved. An
//! explicit one is never saved: ComfyUI's copy is deleted and the job says it was blocked.
//! Explicit images made from a prompt alone are not checked.
//!
//! The classifier is Falconsai's `nsfw_image_detection` (Apache-2.0, a ViT-Base at 224 px,
//! 343 MB), pinned at a commit and checked against its SHA-256. It runs on the CPU in the
//! app itself ([`super::vit`]), on the image bytes before they reach the gallery: ComfyUI
//! has no core node for this, and a ComfyUI-side step would mean shipping and loading a
//! custom node and still deciding here what to keep.
//!
//! The file installs with every Official Blueprint whose install finds it missing (so with
//! the first one), and on first use: a job that needs it and finds it missing downloads it
//! before the graph is submitted.

use super::vit::{Vit, VitConfig};
use crate::catalog_license::{CatalogLicense, APACHE_2_0};
use crate::ipc::CatalogOrigin;
use crate::model_assets::{InstalledModels, KnownFile};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri::AppHandle;

/// What a blocked result says, in the job's History entry.
pub const IMAGE_BLOCKED: &str =
    "This result was blocked: explicit images made from a photo aren't allowed with this model.";

/// Where the classifier's weights download from: `model.safetensors` at a fixed commit.
pub(crate) const MODEL_URL: &str = "https://huggingface.co/Falconsai/nsfw_image_detection/resolve/96cb0d0342c7afb80cab76ecc58b265fa44da256/model.safetensors";
/// SHA-256 of [`MODEL_URL`]'s file.
pub(crate) const MODEL_SHA256: &str =
    "97b2ce64ec146884b37f98ee7944ca4891aa72f6827dc0cb10684a1cbecd5830";
/// Where the file goes under the models folder.
pub(crate) const MODEL_REL_PATH: &str = "safety/nsfw_image_detection.safetensors";
/// What Downloads and the job's progress call the file.
pub(crate) const MODEL_LABEL: &str = "Image safety check";
/// The classifier's license: Apache-2.0 on Falconsai's card.
pub(crate) const MODEL_LICENSE: CatalogLicense = APACHE_2_0;

/// The classifier's shape (its `config.json`): ViT-Base, 16 px patches, 224 px pictures,
/// labels `0: normal`, `1: nsfw`.
pub(crate) const FALCONSAI: VitConfig = VitConfig {
    image_size: 224,
    patch: 16,
    hidden: 768,
    heads: 12,
    layers: 12,
    mlp: 3072,
    labels: 2,
    eps: 1e-12,
};

/// Index of the `nsfw` label.
const NSFW_LABEL: usize = 1;

/// An image whose `nsfw` probability is at least this is blocked (the classifier's own
/// decision: the more likely of its two labels).
const BLOCK_AT: f32 = 0.5;

/// True when a job's images are checked: an Official Blueprint, and the job starts from a
/// picture (see [`uses_a_picture`]). A Mine Blueprint is the user's own responsibility.
pub(crate) fn applies(source: CatalogOrigin, uses_a_picture: bool) -> bool {
    source == CatalogOrigin::Official && uses_a_picture
}

/// True when a generate's values start it from a picture: a Vary start image (with an
/// inpaint mask or an outpaint, or neither, or sent to edit), a ControlNet control image or
/// a style reference.
///
/// # Errors
/// When one of those settings is not valid (the queue check refuses it first).
pub(crate) fn uses_a_picture(values: &HashMap<String, Value>) -> Result<bool, String> {
    Ok(crate::recipe::read_img2img(values)?.is_some()
        || crate::recipe::read_controlnet(values)?.is_some()
        || crate::recipe::read_style_reference(values)?.is_some())
}

/// The classifier file's path under the models folder.
fn model_rel_path() -> PathBuf {
    MODEL_REL_PATH.split('/').collect()
}

/// The classifier file as a catalog lists it, so Storage's "unused model files" counts it as
/// in use (it is needed by every Official Blueprint, and would only download again).
pub(crate) fn known_file() -> KnownFile {
    KnownFile {
        rel: model_rel_path(),
        url: MODEL_URL.into(),
    }
}

/// True when the classifier is installed (downloaded and still its recorded size).
pub(crate) fn model_ready(installed: &InstalledModels) -> bool {
    installed.file_ready(&model_rel_path(), MODEL_URL)
}

/// Where the classifier goes in the models folder `models`.
pub(crate) fn model_dest(models: &Path) -> PathBuf {
    models.join(model_rel_path())
}

/// Download the classifier when it isn't installed. Runs under the calling job's control,
/// so Pause and Cancel stop it; `report` is told before a download starts.
///
/// # Errors
/// When the models folder can't be found, or the download or its hash check fails.
pub(crate) fn ensure_model(app: &AppHandle, report: impl FnOnce()) -> Result<PathBuf, String> {
    let installed = InstalledModels::load(app)?;
    let dest = model_dest(installed.root());
    if model_ready(&installed) {
        return Ok(dest);
    }
    report();
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    crate::download::download_file(app, MODEL_URL, &dest, Some(MODEL_SHA256))
        .map_err(String::from)?;
    Ok(dest)
}

/// Whether to keep a finished image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Not explicit: save it.
    Keep,
    /// Explicit: don't save it.
    Block,
}

/// The verdict for an image whose `nsfw` probability is `nsfw`.
fn verdict(nsfw: f32) -> Verdict {
    // A NaN score (a broken model) is not a pass.
    if nsfw.is_nan() || nsfw >= BLOCK_AT {
        Verdict::Block
    } else {
        Verdict::Keep
    }
}

/// Something that scores an image's bytes: the `nsfw` probability, 0 to 1.
pub(crate) trait Classifier {
    /// Score one encoded image.
    ///
    /// # Errors
    /// When the model can't be loaded or the image can't be read.
    fn nsfw(&self, image: &[u8]) -> Result<f32, String>;
}

/// The image check for one job: the classifier file, loaded on the first image.
pub(crate) struct ImageCheck {
    model: PathBuf,
    loaded: OnceLock<Result<Vit, String>>,
}

impl ImageCheck {
    /// A check with the classifier at `model` (loaded when the first image is scored).
    pub(crate) fn new(model: PathBuf) -> Self {
        Self {
            model,
            loaded: OnceLock::new(),
        }
    }
}

impl Classifier for ImageCheck {
    fn nsfw(&self, image: &[u8]) -> Result<f32, String> {
        let model = self
            .loaded
            .get_or_init(|| Vit::load(&self.model, FALCONSAI))
            .as_ref()
            .map_err(Clone::clone)?;
        let probs = model.classify(image)?;
        probs
            .get(NSFW_LABEL)
            .copied()
            .ok_or_else(|| "the image check gave no score".to_string())
    }
}

/// Score `image` with `classifier`. A check that can't run blocks the image too: the
/// license asks for a working filter, so an unchecked image is not saved.
///
/// # Errors
/// [`IMAGE_BLOCKED`] for an explicit image, or why the check could not run.
pub(crate) fn screen(classifier: &dyn Classifier, image: &[u8]) -> Result<(), String> {
    let nsfw = classifier
        .nsfw(image)
        .map_err(|e| format!("The image check couldn't run, so the result wasn't saved: {e}"))?;
    match verdict(nsfw) {
        Verdict::Keep => Ok(()),
        Verdict::Block => {
            log::info!("image check blocked a result (nsfw {nsfw:.3})");
            Err(IMAGE_BLOCKED.into())
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// A classifier that gives every image the same score (or error).
    pub(crate) struct Fixed(pub(crate) Result<f32, String>);

    impl Classifier for Fixed {
        fn nsfw(&self, _image: &[u8]) -> Result<f32, String> {
            self.0.clone()
        }
    }

    fn values(pairs: &[(&str, Value)]) -> HashMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn the_classifier_states_its_apache_license() {
        let license = MODEL_LICENSE.to_license();
        crate::catalog_license::check_license(&license).unwrap();
        assert_eq!(license.name, "Apache-2.0");
        assert_eq!(
            license.commercial_use,
            crate::blueprints::CommercialUse::Yes
        );
        // Falconsai's repo is not gated: it installs with no token.
        assert!(MODEL_URL.starts_with("https://huggingface.co/Falconsai/nsfw_image_detection/"));
    }

    #[test]
    fn only_jobs_that_start_from_a_picture_are_checked() {
        let picture = |key: &str, request: Value| values(&[("prompt", json!("x")), (key, request)]);
        let vary = picture("img2img", json!({ "path": "C:/g/a.png", "denoise": 0.6 }));
        let inpaint = picture(
            "img2img",
            json!({ "path": "C:/g/a.png", "maskPath": "C:/u/mask.png" }),
        );
        let outpaint = picture(
            "img2img",
            json!({ "path": "C:/g/a.png", "outpaint": { "top": 64, "right": 0, "bottom": 0, "left": 0 } }),
        );
        let edit = picture("img2img", json!({ "path": "C:/g/a.png", "edit": true }));
        let style = picture("styleReference", json!({ "path": "C:/g/s.png" }));
        let control = picture(
            "controlnet",
            json!({ "path": "C:/g/c.png", "controlType": "canny", "model": "canny.safetensors" }),
        );
        for job in [&vary, &inpaint, &outpaint, &edit, &style, &control] {
            assert_eq!(uses_a_picture(job), Ok(true), "{job:?}");
        }

        let prompt_only = values(&[("prompt", json!("x")), ("img2img", Value::Null)]);
        assert_eq!(uses_a_picture(&prompt_only), Ok(false));
        assert_eq!(uses_a_picture(&HashMap::new()), Ok(false));
    }

    #[test]
    fn official_blueprints_are_checked_and_mine_never_are() {
        assert!(applies(CatalogOrigin::Official, true));
        assert!(!applies(CatalogOrigin::Official, false));
        assert!(!applies(CatalogOrigin::Mine, true));
        assert!(!applies(CatalogOrigin::Mine, false));
    }

    #[test]
    fn an_explicit_image_is_blocked_with_a_plain_message() {
        assert_eq!(screen(&Fixed(Ok(0.97)), b"png"), Err(IMAGE_BLOCKED.into()));
        assert_eq!(screen(&Fixed(Ok(0.5)), b"png"), Err(IMAGE_BLOCKED.into()));
        assert_eq!(
            screen(&Fixed(Ok(f32::NAN)), b"png"),
            Err(IMAGE_BLOCKED.into())
        );
        assert_eq!(screen(&Fixed(Ok(0.02)), b"png"), Ok(()));
    }

    #[test]
    fn a_check_that_cannot_run_saves_nothing() {
        let err = screen(&Fixed(Err("model gone".into())), b"png").unwrap_err();
        assert!(err.contains("couldn't run"), "{err}");
        assert!(err.contains("model gone"), "{err}");
    }

    #[test]
    fn the_model_is_pinned_to_a_commit_and_hash() {
        assert!(crate::download::is_sha256_hex(MODEL_SHA256));
        assert!(
            crate::providers::hf_link_names_commit(MODEL_URL),
            "{MODEL_URL}"
        );
        assert!(MODEL_URL.ends_with("/model.safetensors"));
        // What the catalog lists is the file the download writes.
        let listed = known_file();
        assert_eq!(listed.url, MODEL_URL);
        let models = Path::new("C:/lib/models");
        assert_eq!(models.join(&listed.rel), model_dest(models));
        assert_eq!(
            model_dest(models),
            models
                .join("safety")
                .join("nsfw_image_detection.safetensors")
        );
    }

    #[test]
    fn the_real_check_loads_the_model_once_and_reports_a_missing_file() {
        let check = ImageCheck::new(PathBuf::from("C:/nowhere/model.safetensors"));
        let err = check.nsfw(b"png").unwrap_err();
        assert!(err.contains("could not open"), "{err}");
        // The failed load is kept: the next image fails the same way without a retry.
        assert_eq!(check.nsfw(b"png").unwrap_err(), err);
    }
}
