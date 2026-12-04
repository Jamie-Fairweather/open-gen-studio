//! ControlNet preprocessors: `comfyui_controlnet_aux` turns an ordinary picture into the
//! depth map, pose skeleton or line art a ControlNet reads (`recipe::ControlNetRequest`'s
//! `preprocess`).
//!
//! Installed on first use, by the first generate whose graph has a preprocessor node
//! (`generate::run`): the node at its pin, the Python packages its depth, pose and line-art
//! preprocessors import, and their weights. The weights are pinned by SHA-256 and go where
//! the node looks before it would download anything itself (`ckpts/<repo>/<file>` in its own
//! folder), so a generate never fetches an unpinned file.

use std::fs;
use std::path::{Path, PathBuf};

use tauri::AppHandle;

use crate::comfy;
use crate::download;
use crate::pins::{self, CONTROLNET_AUX_NODE_ID};
use crate::upscale;

/// Marker for the preprocessors' pip step (in the portable root); holds the constraints
/// hash it ran under, like SUPIR's.
const DEPS_MARKER: &str = ".oga_controlnet_aux_deps";

/// Python packages the depth, pose and line-art preprocessors import that ComfyUI's
/// portable may lack. Not the pack's whole `requirements.txt`: that also pulls in mediapipe,
/// onnxruntime-gpu and trimesh for preprocessors the app never runs, which have no wheels
/// for every Python the portable ships. torch, torchvision and numpy stay the portable's
/// (the pip constraints file pins them).
const REQUIREMENTS: &[&str] = &[
    "opencv-python",
    "scikit-image",
    "matplotlib",
    "scipy",
    "einops",
    "huggingface_hub",
    "pyyaml",
    "Pillow",
];

/// The Depth Anything V2 weights the depth preprocessor loads (its `ckpt_name`): Small, the
/// only size under Apache-2.0 rather than a non-commercial licence.
pub const DEPTH_PREPROCESSOR_CKPT: &str = "depth_anything_v2_vits.pth";

/// One preprocessor weight file, where the node looks for it: `ckpts/<repo>/<filename>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AnnotatorFile {
    /// Hugging Face repo the node would download it from (its folder under `ckpts`).
    pub(crate) repo: &'static str,
    pub(crate) filename: &'static str,
    /// The same file at a fixed commit.
    pub(crate) url: &'static str,
    pub(crate) sha256: &'static str,
}

/// Every weight file the three preprocessors load: Depth Anything V2 Small
/// ([`DEPTH_PREPROCESSOR_CKPT`]), OpenPose (body, hand and face; it loads all three) and line
/// art (fine and coarse; it loads both).
pub(crate) const ANNOTATORS: &[AnnotatorFile] = &[
    AnnotatorFile {
        repo: "depth-anything/Depth-Anything-V2-Small",
        filename: DEPTH_PREPROCESSOR_CKPT,
        url: "https://huggingface.co/depth-anything/Depth-Anything-V2-Small/resolve/03876f8651c73a60fe4c2c48294e09fcb6838fcf/depth_anything_v2_vits.pth",
        sha256: "715fade13be8f229f8a70cc02066f656f2423a59effd0579197bbf57860e1378",
    },
    AnnotatorFile {
        repo: "lllyasviel/Annotators",
        filename: "body_pose_model.pth",
        url: "https://huggingface.co/lllyasviel/Annotators/resolve/982e7edaec38759d914a963c48c4726685de7d96/body_pose_model.pth",
        sha256: "25a948c16078b0f08e236bda51a385d855ef4c153598947c28c0d47ed94bb746",
    },
    AnnotatorFile {
        repo: "lllyasviel/Annotators",
        filename: "hand_pose_model.pth",
        url: "https://huggingface.co/lllyasviel/Annotators/resolve/982e7edaec38759d914a963c48c4726685de7d96/hand_pose_model.pth",
        sha256: "b76b00d1750901abd07b9f9d8c98cc3385b8fe834a26d4b4f0aad439e75fc600",
    },
    AnnotatorFile {
        repo: "lllyasviel/Annotators",
        filename: "facenet.pth",
        url: "https://huggingface.co/lllyasviel/Annotators/resolve/982e7edaec38759d914a963c48c4726685de7d96/facenet.pth",
        sha256: "8beb52e548624ffcc4aed12af7aee7dcbfaeea420c75609fee999fe7add79d43",
    },
    AnnotatorFile {
        repo: "lllyasviel/Annotators",
        filename: "sk_model.pth",
        url: "https://huggingface.co/lllyasviel/Annotators/resolve/982e7edaec38759d914a963c48c4726685de7d96/sk_model.pth",
        sha256: "c686ced2a666b4850b4bb6ccf0748031c3eda9f822de73a34b8979970d90f0c6",
    },
    AnnotatorFile {
        repo: "lllyasviel/Annotators",
        filename: "sk_model2.pth",
        url: "https://huggingface.co/lllyasviel/Annotators/resolve/982e7edaec38759d914a963c48c4726685de7d96/sk_model2.pth",
        sha256: "30a534781061f34e83bb9406b4335da4ff2616c95d22a585c1245aa8363e74e0",
    },
];

/// Where `file` goes under the node's folder `node_dir`.
fn annotator_path(node_dir: &Path, file: &AnnotatorFile) -> PathBuf {
    let mut path = node_dir.join("ckpts");
    for part in file.repo.split('/') {
        path.push(part);
    }
    path.join(file.filename)
}

/// Every weight file is in the node folder `node_dir`. A file only lands under its final
/// name once its hash matched ([`download::download_file`]).
fn annotators_ready_in(node_dir: &Path) -> bool {
    ANNOTATORS
        .iter()
        .all(|f| annotator_path(node_dir, f).is_file())
}

/// True when the preprocessors can run: the node at its pin, its packages installed under
/// the current pip constraints, and every weight file in place.
pub fn preprocessors_ready(app: &AppHandle) -> bool {
    let (Ok(root), Some(dir)) = (
        comfy::live_portable_root_for_app(app),
        upscale::managed_node_dir(app, CONTROLNET_AUX_NODE_ID),
    ) else {
        return false;
    };
    upscale::managed_node_at_pin(app, CONTROLNET_AUX_NODE_ID)
        && comfy::pip_deps_current(&root, &root.join(DEPS_MARKER))
        && annotators_ready_in(&dir)
}

/// Install whatever the preprocessors still lack: the node at its pin, its Python packages,
/// then each missing weight file. Runs under the calling job's control, so Pause and Cancel
/// stop it.
///
/// # Errors
/// When there is no ComfyUI, the node or a weight file can't be downloaded (or fails its
/// hash), or pip or the GPU check after it fails.
pub fn ensure_preprocessors(app: &AppHandle) -> Result<(), String> {
    upscale::ensure_pinned_node(app, CONTROLNET_AUX_NODE_ID)?;
    install_python_deps(app)?;
    let dir = upscale::managed_node_dir(app, CONTROLNET_AUX_NODE_ID)
        .ok_or("ControlNet preprocessors: ComfyUI is not installed")?;
    for file in ANNOTATORS {
        let dest = annotator_path(&dir, file);
        if dest.is_file() {
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        download::download_file(app, file.url, &dest, Some(file.sha256)).map_err(String::from)?;
    }
    Ok(())
}

/// pip-install [`REQUIREMENTS`] into ComfyUI's Python without touching its torch, then check
/// torch still sees the GPU. Skipped when it last ran under the current constraints.
fn install_python_deps(app: &AppHandle) -> Result<(), String> {
    let root = comfy::live_portable_root_for_app(app)
        .map_err(|_| "ComfyUI portable not found - install the runtime first".to_string())?;
    let marker = root.join(DEPS_MARKER);
    let constraints = comfy::ensure_pip_constraints(app, &root)?;
    if constraints.marker_current(&marker) {
        return Ok(());
    }
    let mut args = vec!["-c", constraints.arg()?];
    args.extend_from_slice(REQUIREMENTS);
    comfy::run_pip_install(app, &root, label(), &args)?;
    comfy::verify_torch_gpu(app, &root)?;
    constraints.write_marker(&marker)?;
    comfy::mark_nodes_changed();
    Ok(())
}

/// What messages call the preprocessors.
fn label() -> &'static str {
    pins::node_pin(CONTROLNET_AUX_NODE_ID).map_or("ControlNet preprocessors", |p| p.label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_packs::tests::temp_root;

    #[test]
    fn every_weight_file_is_pinned_where_the_node_looks() {
        for file in ANNOTATORS {
            assert!(download::is_sha256_hex(file.sha256), "{}", file.filename);
            assert!(
                crate::providers::hf_link_names_commit(file.url),
                "{}",
                file.url
            );
            // The node downloads `<repo>/<filename>` from Hugging Face: the pin is that file.
            assert!(
                file.url
                    .starts_with(&format!("https://huggingface.co/{}/resolve/", file.repo)),
                "{}",
                file.url
            );
            assert!(
                file.url.ends_with(&format!("/{}", file.filename)),
                "{}",
                file.url
            );
        }
        let node = Path::new("C:/ComfyUI/custom_nodes/comfyui_controlnet_aux");
        assert_eq!(
            annotator_path(node, &ANNOTATORS[0]),
            node.join("ckpts")
                .join("depth-anything")
                .join("Depth-Anything-V2-Small")
                .join("depth_anything_v2_vits.pth")
        );
    }

    #[test]
    fn the_preprocessors_are_not_ready_until_every_weight_file_is_there() {
        let dir = temp_root("controlnet-aux-ckpts");
        assert!(!annotators_ready_in(&dir));
        for file in &ANNOTATORS[..ANNOTATORS.len() - 1] {
            let path = annotator_path(&dir, file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"w").unwrap();
        }
        assert!(!annotators_ready_in(&dir), "one file is still missing");
        let last = annotator_path(&dir, ANNOTATORS.last().unwrap());
        fs::write(&last, b"w").unwrap();
        assert!(annotators_ready_in(&dir));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_portable_owns_torch_and_numpy() {
        for owned in pins::PORTABLE_OWNED_PACKAGES {
            assert!(
                !REQUIREMENTS.iter().any(|r| r.eq_ignore_ascii_case(owned)),
                "{owned} must stay the portable's"
            );
        }
    }
}
