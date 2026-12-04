//! Pinned ComfyUI portable + managed custom-node versions, and the SHA-256 of every file
//! the app fetches from a fixed URL.
//!
//! Bump these only with an app release, then smoke Official recipes against the set.
//! No tip-of-tree /releases/latest downloads for managed deps. A pinned URL is only half a
//! pin: each one carries the SHA-256 its bytes must have, checked before the file is used.
//! `bun scripts/pin-hashes.mjs <url>` prints the hash for a new URL.

use serde::{Deserialize, Serialize};
use specta::Type;

/// A file downloaded from a fixed URL whose bytes are pinned by SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinnedFile {
    /// Where to download it.
    pub url: &'static str,
    /// Lowercase hex SHA-256 the download must match before it is used.
    pub sha256: &'static str,
}

/// The ComfyUI release tag, written once. `concat!` takes literals, not `const`s, so the
/// version lives in this macro, and both [`COMFY_PINNED_VERSION`] and every portable URL
/// expand it. A bump changes this line and each portable's `sha256`.
macro_rules! comfy_version {
    () => {
        "v0.28.0"
    };
}

/// Download URL of the ComfyUI Windows portable `asset` in the pinned GitHub release.
macro_rules! comfy_portable_url {
    ($asset:literal) => {
        concat!(
            "https://github.com/comfyanonymous/ComfyUI/releases/download/",
            comfy_version!(),
            "/",
            $asset
        )
    };
}

/// ComfyUI Windows portable pin (release tag).
pub const COMFY_PINNED_VERSION: &str = comfy_version!();

/// ComfyUI portable for current NVIDIA cards. Hashes are the GitHub release's asset digests.
pub const COMFY_NVIDIA_PORTABLE: PinnedFile = PinnedFile {
    url: comfy_portable_url!("ComfyUI_windows_portable_nvidia.7z"),
    sha256: "797183fe6165b96a1800793cdc2110e4c62c45e8775647a7166fe8c6290e2fd9",
};

/// ComfyUI portable for older NVIDIA cards and drivers (CUDA 12.6).
pub const COMFY_NVIDIA_CU126_PORTABLE: PinnedFile = PinnedFile {
    url: comfy_portable_url!("ComfyUI_windows_portable_nvidia_cu126.7z"),
    sha256: "6af1b60b6a1fad780b07871e4ff356ac04a1807755ee13c6050e3ec3a4157cc0",
};

/// ComfyUI portable for AMD cards.
pub const COMFY_AMD_PORTABLE: PinnedFile = PinnedFile {
    url: comfy_portable_url!("ComfyUI_windows_portable_amd.7z"),
    sha256: "824f70126a8733ce25cc5713d20dba91ddd9f27efd6ac04a6d4a57dbf09ecd3c",
};

/// ComfyUI portable for Intel cards.
pub const COMFY_INTEL_PORTABLE: PinnedFile = PinnedFile {
    url: comfy_portable_url!("ComfyUI_windows_portable_intel.7z"),
    sha256: "cc662b0d71c06419e92511ba40d7bef681c2b3cdb1be9f725f8da197bb68ce94",
};

/// Microsoft VC++ Redistributable (x64) — needed on clean PCs for portable Python.
///
/// A versioned download, not the `aka.ms/vs/17/release` link: that one always serves the
/// newest build, so no hash could pin it. Microsoft puts the file's SHA-256 in the path.
/// Besides matching the hash, the installer must carry a valid Authenticode signature from
/// [`VC_REDIST_PUBLISHER`] before it runs.
pub const VC_REDIST_X64: PinnedFile = PinnedFile {
    url: concat!(
        "https://download.visualstudio.microsoft.com/download/pr/",
        "e9604e21-4b79-4096-a4b3-1b63d4b55b4d/",
        "CC0FF0EB1DC3F5188AE6300FAEF32BF5BEEBA4BDD6E8E445A9184072096B713B/",
        "VC_redist.x64.exe"
    ),
    sha256: "cc0ff0eb1dc3f5188ae6300faef32bf5beeba4bdd6e8e445a9184072096b713b",
};

/// Organization (`O=`) the VC++ installer's signing certificate must name.
pub const VC_REDIST_PUBLISHER: &str = "Microsoft Corporation";

/// pip's bootstrap script, used when the portable's `ensurepip` fails.
///
/// From the get-pip repository at a fixed commit rather than `bootstrap.pypa.io/get-pip.py`,
/// which changes with every pip release (this commit is what that link served when pinned).
pub const GET_PIP: PinnedFile = PinnedFile {
    url: concat!(
        "https://raw.githubusercontent.com/pypa/get-pip/",
        "8c427468071b5d15717839ffd76c53a96df8b703",
        "/public/get-pip.py"
    ),
    sha256: "356e0d0de21cdc348c3394084d90939b85e4246c4d14c76aee6ca4f46646ea98",
};

/// Marker file written into the portable root after a successful pin install.
pub const COMFY_PIN_MARKER: &str = ".oga_comfy_pin";

/// Packages the ComfyUI portable ships as one GPU-matched set (CUDA / ROCm / XPU torch).
/// Third-party requirements must never replace these: PyPI only has CPU torch for
/// Windows, so a custom node's bare `torch` line can swap out the GPU build.
pub const PORTABLE_OWNED_PACKAGES: &[&str] = &["torch", "torchvision", "torchaudio", "numpy"];

/// pip constraints file (inside `python_embeded`) pinning [`PORTABLE_OWNED_PACKAGES`] to the
/// versions this ComfyUI pin's portable shipped with. Written from the fresh extract, so a
/// pin bump (which re-extracts) produces a new file — and a new hash in the deps markers.
pub const PIP_CONSTRAINTS_FILE: &str = ".oga_pip_constraints.txt";

/// Written into each managed custom-node folder after a successful zip/git pin install.
pub const NODE_PIN_MARKER: &str = ".oga_node_pin";

/// Nested git submodule a managed node needs before Comfy can import it.
/// GitHub commit zips omit submodule contents — we fetch these separately.
#[derive(Debug, Clone, Copy)]
pub struct NodeSubmodule {
    pub path: &'static str,
    pub repo: &'static str,
    pub commit: &'static str,
    /// SHA-256 of GitHub's zip of `commit` (see [`NodePin::zip_sha256`]).
    pub zip_sha256: &'static str,
    /// File that must exist under `path` after install (Comfy import needs it).
    pub ready_file: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct NodePin {
    pub id: &'static str,
    /// What the screens and messages call it, e.g. `SUPIR`.
    pub label: &'static str,
    pub folder: &'static str,
    pub repo: &'static str,
    /// Full git commit SHA.
    pub commit: &'static str,
    /// SHA-256 of GitHub's zip of `commit` (`codeload.github.com/…/zip/<commit>`), checked
    /// before it is unpacked. A zip that doesn't match falls back to a git clone, which git
    /// checks against the commit itself.
    pub zip_sha256: &'static str,
    pub submodules: &'static [NodeSubmodule],
}

impl NodePin {
    /// True when every pinned submodule payload is on disk.
    pub fn submodules_ready(&self, dest: &std::path::Path) -> bool {
        self.submodules
            .iter()
            .all(|sub| dest.join(sub.path).join(sub.ready_file).is_file())
    }
}

/// App-managed custom nodes. Checkout these SHAs only - never default-branch tip.
pub const MANAGED_NODES: &[NodePin] = &[
    NodePin {
        id: "usdu",
        label: "Ultimate SD Upscale",
        folder: "ComfyUI_UltimateSDUpscale",
        repo: "https://github.com/ssitu/ComfyUI_UltimateSDUpscale.git",
        // Includes UltimateSDUpscaleGuider (2026-06-22).
        commit: "a5547db9e1d07d3318bb21e9e9c474f4c1e9c8df",
        zip_sha256: "47ef9d567d20a2ef8b96ff9a3e1bbed8f764ffb04988d0d4b32d020281fc73d1",
        submodules: &[NodeSubmodule {
            path: "repositories/ultimate_sd_upscale",
            repo: "https://github.com/Coyote-A/ultimate-upscale-for-automatic1111.git",
            // gitlink at the USDU pin above.
            commit: "2322caa480535b1011a1f9c18126d85ea444f146",
            zip_sha256: "0797d41bad17b4bd9c41fae0ff4ea110cc364c1d2a06e13b27ca78fd0d4c57d7",
            ready_file: "scripts/ultimate-upscale.py",
        }],
    },
    NodePin {
        id: "supir",
        label: "SUPIR",
        folder: "ComfyUI-SUPIR",
        repo: "https://github.com/kijai/ComfyUI-SUPIR.git",
        commit: "99d49e912c905ce1aaf7d15898f550b40fb3e6cc",
        zip_sha256: "86ac7d51d3994ab52d287019226e758904e2c4485b449a5031d06953b345a243",
        submodules: &[],
    },
    NodePin {
        id: "qwenvl",
        label: "Prompt Tools",
        folder: "ComfyUI-QwenVL",
        repo: "https://github.com/1038lab/ComfyUI-QwenVL.git",
        // Qwen3-VL GGUF + Prompt Enhancer nodes (2026-07).
        commit: "c522c43b15618a4d5c92b2500105ee2a65527f95",
        zip_sha256: "d3c694bf6d915d3071de09ade31557dc58b5317f34638c1ae8d63b4972b39cd6",
        submodules: &[],
    },
    NodePin {
        id: CONTROLNET_AUX_NODE_ID,
        label: "ControlNet preprocessors",
        folder: "comfyui_controlnet_aux",
        repo: "https://github.com/Fannovel16/comfyui_controlnet_aux.git",
        // huggingface_hub 1.x downloads (2026-11).
        commit: "c2655d2970d810d8a3d71deed204cdf416b66132",
        zip_sha256: "1afd3b708bce982edca19a4a142289eea2e325af45f3839645541afdca1fb2df",
        submodules: &[],
    },
    NodePin {
        id: IPADAPTER_NODE_ID,
        label: "IP-Adapter",
        folder: "ComfyUI_IPAdapter_plus",
        repo: "https://github.com/cubiq/ComfyUI_IPAdapter_plus.git",
        // Last commit before the repo went into maintenance mode (2025-04).
        commit: "a0f451a5113cf9becb0847b92884cb10cbdec0ef",
        zip_sha256: "c6c49c82aa65cb96b93bdf9f9b547f9c95310a2668a7a9aaa0285cccf4590347",
        submodules: &[],
    },
];

/// Pin id of `comfyui_controlnet_aux`, which turns a photo into a depth map, a pose or line
/// art for ControlNet (`control_models::preprocessors`).
pub const CONTROLNET_AUX_NODE_ID: &str = "controlnet_aux";

/// Pin id of `ComfyUI_IPAdapter_plus`, which runs an SD 1.5 or SDXL style reference.
pub const IPADAPTER_NODE_ID: &str = "ipadapter";

/// Workflow `class_type` → managed pin id. Every custom class we emit must be here.
pub const MANAGED_NODE_CLASSES: &[(&str, &str)] = &[
    ("UltimateSDUpscale", "usdu"),
    ("UltimateSDUpscaleGuider", "usdu"),
    ("SUPIR_Upscale", "supir"),
    ("AILab_QwenVL", "qwenvl"),
    ("AILab_QwenVL_PromptEnhancer", "qwenvl"),
    ("DepthAnythingV2Preprocessor", CONTROLNET_AUX_NODE_ID),
    ("OpenposePreprocessor", CONTROLNET_AUX_NODE_ID),
    ("LineArtPreprocessor", CONTROLNET_AUX_NODE_ID),
    ("IPAdapterModelLoader", IPADAPTER_NODE_ID),
    ("IPAdapterAdvanced", IPADAPTER_NODE_ID),
];

pub fn node_pin(id: &str) -> Option<&'static NodePin> {
    MANAGED_NODES.iter().find(|p| p.id == id)
}

pub fn pin_id_for_class(class_type: &str) -> Option<&'static str> {
    MANAGED_NODE_CLASSES
        .iter()
        .find(|(class, _)| *class == class_type)
        .map(|(_, id)| *id)
}

pub fn short_sha(sha: &str) -> &str {
    if sha.len() >= 7 {
        &sha[..7]
    } else {
        sha
    }
}

/// Expected vs installed pin of ComfyUI or one app-managed extension, for Settings.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PinStatus {
    pub id: String,
    /// What Settings calls it, e.g. `Ultimate SD Upscale` (never the internal id).
    pub label: String,
    pub expected: String,
    pub installed: Option<String>,
    pub matches: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RuntimePinsStatus {
    pub comfy: PinStatus,
    pub nodes: Vec<PinStatus>,
    /// GPU build the next ComfyUI install uses (saved choice, override, or detection);
    /// empty until a GPU vendor can be chosen.
    pub comfy_build_expected: Option<crate::gpu::PortableKind>,
    /// GPU build of the installed ComfyUI, read from its pin marker; empty when not installed.
    pub comfy_build_installed: Option<crate::gpu::PortableKind>,
}

/// Pin ids required by a compiled Comfy graph (each managed class_type once).
pub fn managed_pin_ids_for_workflow(workflow: &serde_json::Value) -> Vec<&'static str> {
    let mut ids = Vec::new();
    let Some(obj) = workflow.as_object() else {
        return ids;
    };
    for node in obj.values() {
        let Some(class) = node.get("class_type").and_then(|v| v.as_str()) else {
            continue;
        };
        if let Some(id) = pin_id_for_class(class) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_pinned_file_has_a_sha256() {
        let files = [
            COMFY_NVIDIA_PORTABLE,
            COMFY_NVIDIA_CU126_PORTABLE,
            COMFY_AMD_PORTABLE,
            COMFY_INTEL_PORTABLE,
            VC_REDIST_X64,
            GET_PIP,
        ];
        for file in files {
            assert!(
                crate::download::is_sha256_hex(file.sha256),
                "{} has no valid sha256",
                file.url
            );
            assert!(file.url.starts_with("https://"), "{}", file.url);
        }
        for pin in MANAGED_NODES {
            assert!(crate::download::is_sha256_hex(pin.zip_sha256), "{}", pin.id);
            for sub in pin.submodules {
                assert!(
                    crate::download::is_sha256_hex(sub.zip_sha256),
                    "{}",
                    sub.path
                );
            }
        }
    }

    #[test]
    fn runtime_urls_name_the_pinned_version() {
        for file in [
            COMFY_NVIDIA_PORTABLE,
            COMFY_NVIDIA_CU126_PORTABLE,
            COMFY_AMD_PORTABLE,
            COMFY_INTEL_PORTABLE,
        ] {
            assert!(
                file.url.contains(&format!("/{COMFY_PINNED_VERSION}/")),
                "{} is not the {COMFY_PINNED_VERSION} release",
                file.url
            );
        }
        // Microsoft's versioned link carries the file's hash; a URL bump without a hash
        // bump (or the reverse) shows up here.
        assert!(VC_REDIST_X64
            .url
            .to_ascii_lowercase()
            .contains(VC_REDIST_X64.sha256));
    }

    #[test]
    fn every_managed_class_maps_to_a_pin() {
        for (class, pin_id) in MANAGED_NODE_CLASSES {
            assert!(
                node_pin(pin_id).is_some(),
                "{class} maps to unknown pin {pin_id}"
            );
        }
        for pin in MANAGED_NODES {
            assert!(
                MANAGED_NODE_CLASSES.iter().any(|(_, id)| *id == pin.id),
                "pin {} has no workflow class_type — install would skip a pack the app ships",
                pin.id
            );
        }
    }

    #[test]
    fn usdu_pin_is_incomplete_without_submodule_script() {
        let pin = node_pin("usdu").expect("usdu pin");
        let tmp = std::env::temp_dir().join(format!(
            "ogs-usdu-payload-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        ));
        let script_dir = tmp.join("repositories/ultimate_sd_upscale/scripts");
        std::fs::create_dir_all(&script_dir).expect("mkdir");
        assert!(
            !pin.submodules_ready(&tmp),
            "empty submodule dir must not count as ready"
        );
        std::fs::write(script_dir.join("ultimate-upscale.py"), b"# fixture\n").expect("write");
        assert!(pin.submodules_ready(&tmp));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ultimatesdupscale_graph_requires_usdu_pin() {
        let g = json!({ "201": { "class_type": "UltimateSDUpscale" } });
        assert_eq!(managed_pin_ids_for_workflow(&g), ["usdu"]);
    }

    #[test]
    fn every_managed_class_is_detected_in_a_graph() {
        for (class, pin_id) in MANAGED_NODE_CLASSES {
            let g = json!({ "n": { "class_type": class } });
            assert_eq!(
                managed_pin_ids_for_workflow(&g),
                [*pin_id],
                "{class} must require {pin_id}"
            );
        }
    }
}
