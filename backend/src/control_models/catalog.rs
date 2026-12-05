//! The pinned catalog of ControlNet models, style reference models and the Select by name
//! model, installed with one click like the upscalers. Each file downloads from a link that
//! names a commit and must match its SHA-256 (`bun scripts/pin-hashes.mjs <url>` prints both).
//!
//! A ControlNet entry is one file in the models folder its family's [`ControlNetMethod`]
//! reads (the shared `controlnet` folder, or `model_patches` for Z-Image's Fun ControlNets);
//! once it is there the Studio's model picker lists it like any file the user put there. A
//! style reference entry is every file one [`StyleReference`] loads (an adapter or LoRA, and
//! the image encoder it reads the picture with, if any). The Select by name entry is the
//! WeVisOne-VL file ComfyUI's `WeVisOneDetect` node finds things with (Select by name in the
//! mask editor, and Remove background).
//!
//! Every row states its model's license (`license`), and a file whose maker gates it on
//! Hugging Face says where its license is accepted (`acceptance`), the same config an
//! Official Blueprint manifest carries. Such a file downloads from the maker's own repo
//! when the maker publishes the very file ComfyUI loads (Redux, the SD 3.5 ControlNets),
//! and its install checks the acceptance before anything downloads.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;

use crate::blueprints::{AcceptanceGate, CommercialUse, LicenseAcceptance, ModelLicense};
use crate::catalog_license::{
    CatalogAcceptance, CatalogLicense, APACHE_2_0, FLUX_1_DEV_NON_COMMERCIAL, KREA_2_COMMUNITY,
};
use crate::comfy;
use crate::model_assets::{InstalledModels, KnownFile};
use crate::model_uninstall::{PackFiles, PackRef};
use crate::recipe::{ControlNetMethod, ControlType, RecipeArch, StyleReference, MODEL_PATCHES_DIR};

/// ComfyUI models folder IP-Adapter files live in (`ComfyUI_IPAdapter_plus` adds it).
pub const IPADAPTER_MODELS_DIR: &str = "ipadapter";
/// ComfyUI models folder Flux Redux lives in (core `StyleModelLoader`).
pub const STYLE_MODELS_DIR: &str = "style_models";
/// ComfyUI models folder image encoders live in (core `CLIPVisionLoader`).
pub const CLIP_VISION_MODELS_DIR: &str = "clip_vision";
/// ComfyUI models folder LoRAs live in (core `LoraLoaderModelOnly`): USO's and Krea 2's
/// style reference LoRAs.
pub const LORAS_DIR: &str = "loras";
/// ComfyUI models folder text encoders live in (core `CLIPLoader`), WeVisOne-VL among them.
pub const TEXT_ENCODERS_DIR: &str = "text_encoders";
/// Catalog id of the model Select by name and Remove background run.
pub const SEGMENTATION_ENTRY_ID: &str = "wevisone-vl-4b";

/// A model file downloaded from a fixed link, its bytes pinned by SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ModelFile {
    /// ComfyUI models folder it goes in.
    pub(crate) folder: &'static str,
    /// Its name there (what the graph's loader names).
    pub(crate) filename: &'static str,
    /// Download link, naming the commit `sha256` was read from.
    pub(crate) url: &'static str,
    /// SHA-256 the download must match.
    pub(crate) sha256: &'static str,
    /// Where the license must be accepted on Hugging Face before this file downloads: the
    /// maker's gated repo. Install asks for a token and the acceptance first (like a gated
    /// Blueprint), and the download job checks it again before any file downloads.
    pub(crate) acceptance: Option<CatalogAcceptance>,
}

impl ModelFile {
    /// The file relative to the models folder.
    pub(crate) fn rel_path(&self) -> PathBuf {
        Path::new(self.folder).join(self.filename)
    }
}

/// What a catalog entry is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ControlModelUse {
    /// A ControlNet for `family`'s Blueprints that reads `types` of control image. A union
    /// model is told which one it gets (`SetUnionControlNetType`).
    ControlNet {
        family: RecipeArch,
        types: &'static [ControlType],
        union: bool,
    },
    /// The files a style reference loads.
    StyleReference(StyleReference),
    /// The model that finds what a phrase names and masks it: Select by name in the mask
    /// editor, and Remove background.
    Segmentation,
}

/// One installable catalog row.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CatalogEntry {
    /// Catalog id (`DownloadSpec::ControlModel`).
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    pub(crate) description: &'static str,
    pub(crate) uses: ControlModelUse,
    /// Every file it downloads. A ControlNet has one; a style reference one per models
    /// folder it reads (see [`style_files`]).
    pub(crate) files: &'static [ModelFile],
    /// The license of the model the row is for (the adapter, not the image encoder it
    /// reads with), from its card.
    pub(crate) license: CatalogLicense,
}

/// One ControlNet file for a family whose graph runs it `method`'s way, in that method's
/// models folder.
const fn controlnet_for(
    method: ControlNetMethod,
    filename: &'static str,
    url: &'static str,
    sha256: &'static str,
) -> ModelFile {
    ModelFile {
        folder: method.models_dir(),
        filename,
        url,
        sha256,
        acceptance: None,
    }
}

/// One ControlNet file in the shared `controlnet` folder (`ControlNetApplyAdvanced`).
const fn controlnet(filename: &'static str, url: &'static str, sha256: &'static str) -> ModelFile {
    controlnet_for(ControlNetMethod::ApplyAdvanced, filename, url, sha256)
}

/// Stability's gated SD 3.5 ControlNets repo, at the commit the files are pinned to. Its
/// license is accepted there (`config.json` is gated; its README and LICENSE are not).
const SD35_CONTROLNETS_ACCEPTANCE: CatalogAcceptance = CatalogAcceptance {
    check_repo: "stabilityai/stable-diffusion-3.5-controlnets",
    check_revision: "0ef9181e00e9577948d37b23b43f443015a8fc44",
    check_file: "config.json",
};

/// One of Stability's SD 3.5 Large ControlNets, from their own gated repo at
/// [`SD35_CONTROLNETS_ACCEPTANCE`]'s commit (the same bytes as Comfy-Org's ungated copy).
macro_rules! sd35_controlnet {
    ($file:literal, $sha256:literal) => {
        ModelFile {
            acceptance: Some(SD35_CONTROLNETS_ACCEPTANCE),
            ..controlnet(
                $file,
                concat!(
                    "https://huggingface.co/stabilityai/stable-diffusion-3.5-controlnets/resolve/0ef9181e00e9577948d37b23b43f443015a8fc44/",
                    $file
                ),
                $sha256,
            )
        }
    };
}

/// SD 1.5 ControlNet 1.1's license (lllyasviel's card; comfyanonymous' fp16 copies are
/// the same models).
const CONTROLNET_V11_OPENRAIL: CatalogLicense = CatalogLicense {
    name: "CreativeML OpenRAIL-M",
    url: "https://huggingface.co/lllyasviel/ControlNet-v1-1",
    commercial_use: CommercialUse::Yes,
    terms: "Commercial use allowed, within the license's use restrictions.",
};

/// The Stability AI Community License the SD 3.5 ControlNets come under.
const STABILITY_COMMUNITY: CatalogLicense = CatalogLicense {
    name: "Stability AI Community License",
    url: "https://huggingface.co/stabilityai/stable-diffusion-3.5-controlnets/blob/main/LICENSE.md",
    commercial_use: CommercialUse::RevenueCap,
    terms: "Free commercial use only while your company makes under US$1M a year (register with Stability AI first). Above that you need an enterprise license.",
};

/// Flux Redux's license: the FLUX.1 [dev] Non-Commercial License, linked from Redux's own
/// repo, where it is accepted.
const FLUX_REDUX_LICENSE: CatalogLicense = CatalogLicense {
    url: "https://huggingface.co/black-forest-labs/FLUX.1-Redux-dev/blob/main/LICENSE.md",
    ..FLUX_1_DEV_NON_COMMERCIAL
};

/// USO's license (ByteDance's card). It runs on Flux.1 Dev, whose own license is not.
const USO_LICENSE: CatalogLicense = CatalogLicense {
    terms: "Free for any use, including commercial. It runs on Flux.1 Dev, whose own license is non-commercial.",
    ..APACHE_2_0
};

/// The ViT-H image encoder both IP-Adapter Plus models read (one file on disk for both).
const CLIP_VISION_VIT_H: ModelFile = ModelFile {
    folder: CLIP_VISION_MODELS_DIR,
    filename: "CLIP-ViT-H-14-laion2B-s32B-b79K.safetensors",
    url: "https://huggingface.co/h94/IP-Adapter/resolve/018e402774aeeddd60609b4ecdb7e298259dc729/models/image_encoder/model.safetensors",
    sha256: "6ca9667da1ca9e0b0f75e46bb030f7e011f44f86cbfb8d5a36590fcd7507b030",
    acceptance: None,
};

/// IP-Adapter Plus for SD 1.5.
const IPADAPTER_PLUS_SD15: ModelFile = ModelFile {
    folder: IPADAPTER_MODELS_DIR,
    filename: "ip-adapter-plus_sd15.safetensors",
    url: "https://huggingface.co/h94/IP-Adapter/resolve/018e402774aeeddd60609b4ecdb7e298259dc729/models/ip-adapter-plus_sd15.safetensors",
    sha256: "a1c250be40455cc61a43da1201ec3f1edaea71214865fb47f57927e06cbe4996",
    acceptance: None,
};

/// IP-Adapter Plus for SDXL (the ViT-H one, so it shares the SD 1.5 encoder).
const IPADAPTER_PLUS_SDXL: ModelFile = ModelFile {
    folder: IPADAPTER_MODELS_DIR,
    filename: "ip-adapter-plus_sdxl_vit-h.safetensors",
    url: "https://huggingface.co/h94/IP-Adapter/resolve/018e402774aeeddd60609b4ecdb7e298259dc729/sdxl_models/ip-adapter-plus_sdxl_vit-h.safetensors",
    sha256: "3f5062b8400c94b7159665b21ba5c62acdcd7682262743d7f2aefedef00e6581",
    acceptance: None,
};

/// Flux Redux, from Black Forest Labs' own gated `FLUX.1-Redux-dev` repo (the FLUX.1 [dev]
/// non-commercial license is accepted there). Comfy-Org's ungated copy has the same bytes,
/// but the maker publishes the very file ComfyUI loads, so it comes from the maker.
const FLUX_REDUX: ModelFile = ModelFile {
    folder: STYLE_MODELS_DIR,
    filename: "flux1-redux-dev.safetensors",
    url: "https://huggingface.co/black-forest-labs/FLUX.1-Redux-dev/resolve/11deb8ffd0f117b9901605b34e2afaf33deb431f/flux1-redux-dev.safetensors",
    sha256: "a1b3bdcb4bdc58ce04874b9ca776d61fc3e914bb6beab41efb63e4e2694dca45",
    acceptance: Some(CatalogAcceptance {
        check_repo: "black-forest-labs/FLUX.1-Redux-dev",
        check_revision: "11deb8ffd0f117b9901605b34e2afaf33deb431f",
        check_file: "model_index.json",
    }),
};

/// The SigLIP image encoder Flux Redux and USO read (one file on disk for both).
const SIGCLIP_VISION: ModelFile = ModelFile {
    folder: CLIP_VISION_MODELS_DIR,
    filename: "sigclip_vision_patch14_384.safetensors",
    url: "https://huggingface.co/Comfy-Org/sigclip_vision_384/resolve/5421dab31229df19801c8e3af446b5a8bc71a3bc/sigclip_vision_patch14_384.safetensors",
    sha256: "1fee501deabac72f0ed17610307d7131e3e9d1e838d0363aa3c2b97a6e03fb33",
    acceptance: None,
};

/// A file in Comfy-Org's repackage of ByteDance's USO 1.0 (Apache-2.0, not gated), at the
/// commit its files are pinned to. The repo was `USO_1.0_Repackaged`, which now redirects.
macro_rules! uso_file {
    ($path:literal) => {
        concat!(
            "https://huggingface.co/Comfy-Org/USO-1.0/resolve/5665f4249983d8a7ebae0de7afe2070887b0397c/split_files/",
            $path
        )
    };
}

/// USO's projector, which turns the SigLIP encoding of the picture into tokens Flux.1 reads
/// (core `ModelPatchLoader` + `USOStyleReference`).
const USO_PROJECTOR: ModelFile = ModelFile {
    folder: MODEL_PATCHES_DIR,
    filename: "uso-flux1-projector-v1.safetensors",
    url: uso_file!("model_patches/uso-flux1-projector-v1.safetensors"),
    sha256: "9a0dfcd6644e3acaf6995625562ab0af1f9cf048bf739c7e5822ee106fb44311",
    acceptance: None,
};

/// USO's DiT LoRA, which teaches Flux.1 to follow those tokens.
const USO_LORA: ModelFile = ModelFile {
    folder: LORAS_DIR,
    filename: "uso-flux1-dit-lora-v1.safetensors",
    url: uso_file!("loras/uso-flux1-dit-lora-v1.safetensors"),
    sha256: "a03fa8430997f1c371c2471b133bdc03433a50564e0a29c096217077b0309e41",
    acceptance: None,
};

/// Krea 2's style reference LoRA, from Comfy-Org's Krea 2 repo at the commit both Krea 2
/// Blueprints pin (the Krea 2 Community License, like the model). Krea's own repos don't
/// publish it, and it only runs on a Krea 2 Blueprint, whose install already had the
/// license accepted on Krea's page, so it has no acceptance of its own.
const KREA2_STYLE_LORA: ModelFile = ModelFile {
    folder: LORAS_DIR,
    filename: "krea2_style_reference.safetensors",
    url: "https://huggingface.co/Comfy-Org/Krea-2/resolve/588feaf955b08b9ac4723eeb751752ab045dba71/loras/krea2_style_reference.safetensors",
    sha256: "f50df5a9e62e4be8aa926a63dd5bb1a64770c4004f763c1208007ae13daa82b8",
    acceptance: None,
};

/// WeVisOne-VL 4B (int8) from Comfy-Org's repackage of `tencent/WeVisOne-VL-4B` (Apache-2.0,
/// not gated). Tencent publishes only the Transformers layout; this is the one file
/// ComfyUI's `CLIPLoader` loads, with the mask decoder inside. The int8 file is the smaller
/// of the 4B's two (5.3 GB; bf16 is 9.7 GB), and the 4B finds things better than the 2B.
const WEVISONE_VL_4B: ModelFile = ModelFile {
    folder: TEXT_ENCODERS_DIR,
    filename: "wevisone_vl_4b_int8_convrot.safetensors",
    url: "https://huggingface.co/Comfy-Org/WeVisOne-VL/resolve/135355350443103e34089dd39264fe0651691929/text_encoders/wevisone_vl_4b_int8_convrot.safetensors",
    sha256: "4acfe262119243f5cf1bf56e8f3035b2acd6857aef7c00053cc8c5146e8721d9",
    acceptance: None,
};

/// Every control type: what a union ControlNet reads.
const ALL_TYPES: &[ControlType] = ControlType::ALL;

/// The catalog, in the order the Studio lists it.
pub(crate) const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        id: "sd15-canny",
        name: "SD 1.5 Canny",
        description: "Follows the edges of a picture",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Sd15,
            types: &[ControlType::Canny],
            union: false,
        },
        files: &[controlnet(
            "control_v11p_sd15_canny_fp16.safetensors",
            "https://huggingface.co/comfyanonymous/ControlNet-v1-1_fp16_safetensors/resolve/ab830a51c5c573a5b85bfdbaa3ae0ab7e1baf5f7/control_v11p_sd15_canny_fp16.safetensors",
            "8932b66e15aae835b3490dbf989f56c253104cee08a88bf21283762f557c9f10",
        )],
        license: CONTROLNET_V11_OPENRAIL,
    },
    CatalogEntry {
        id: "sd15-depth",
        name: "SD 1.5 Depth",
        description: "Follows a depth map",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Sd15,
            types: &[ControlType::Depth],
            union: false,
        },
        files: &[controlnet(
            "control_v11f1p_sd15_depth_fp16.safetensors",
            "https://huggingface.co/comfyanonymous/ControlNet-v1-1_fp16_safetensors/resolve/ab830a51c5c573a5b85bfdbaa3ae0ab7e1baf5f7/control_v11f1p_sd15_depth_fp16.safetensors",
            "1c4a79aa52fb63f607cb9ff479ea5aa1923b6ceb21267bd14b69bd05d7b617be",
        )],
        license: CONTROLNET_V11_OPENRAIL,
    },
    CatalogEntry {
        id: "sd15-openpose",
        name: "SD 1.5 OpenPose",
        description: "Follows a pose skeleton",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Sd15,
            types: &[ControlType::Pose],
            union: false,
        },
        files: &[controlnet(
            "control_v11p_sd15_openpose_fp16.safetensors",
            "https://huggingface.co/comfyanonymous/ControlNet-v1-1_fp16_safetensors/resolve/ab830a51c5c573a5b85bfdbaa3ae0ab7e1baf5f7/control_v11p_sd15_openpose_fp16.safetensors",
            "4003c1da17b0e4ba444e02140e1c0d83bb24b79e4dcfd613c3a554d38f0f89c7",
        )],
        license: CONTROLNET_V11_OPENRAIL,
    },
    CatalogEntry {
        id: "sd15-lineart",
        name: "SD 1.5 Line art",
        description: "Follows line art or a sketch",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Sd15,
            types: &[ControlType::Lineart],
            union: false,
        },
        files: &[controlnet(
            "control_v11p_sd15_lineart_fp16.safetensors",
            "https://huggingface.co/comfyanonymous/ControlNet-v1-1_fp16_safetensors/resolve/ab830a51c5c573a5b85bfdbaa3ae0ab7e1baf5f7/control_v11p_sd15_lineart_fp16.safetensors",
            "10559106d1bb8196298b7a81565ede9279295d2b2df15165b9dbe189994def56",
        )],
        license: CONTROLNET_V11_OPENRAIL,
    },
    CatalogEntry {
        id: "sd15-tile",
        name: "SD 1.5 Tile",
        description: "Keeps a picture's layout and colours",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Sd15,
            types: &[ControlType::Tile],
            union: false,
        },
        files: &[controlnet(
            "control_v11f1e_sd15_tile_fp16.safetensors",
            "https://huggingface.co/comfyanonymous/ControlNet-v1-1_fp16_safetensors/resolve/ab830a51c5c573a5b85bfdbaa3ae0ab7e1baf5f7/control_v11f1e_sd15_tile_fp16.safetensors",
            "2f31868eedb243a77932e3c63907a6ba0a2058b6d65b5c27b89ee1b7f618ea33",
        )],
        license: CONTROLNET_V11_OPENRAIL,
    },
    CatalogEntry {
        id: "sdxl-union-promax",
        name: "SDXL Union ProMax",
        description: "One model for edges, depth, pose, line art and tile (xinsir)",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Sdxl,
            types: ALL_TYPES,
            union: true,
        },
        files: &[controlnet(
            "xinsir-controlnet-union-sdxl-promax.safetensors",
            "https://huggingface.co/xinsir/controlnet-union-sdxl-1.0/resolve/801a4a3fa3d4c936f4feea95b98607bc6726f80c/diffusion_pytorch_model_promax.safetensors",
            "9fae2e50cb431bfcbe05822b59ec2228df545ef27f711dea8949e9f4ed9f7cdc",
        )],
        license: APACHE_2_0,
    },
    CatalogEntry {
        id: "sd35-large-canny",
        name: "SD 3.5 Large Canny",
        description: "Follows the edges of a picture; needs a Hugging Face token",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Sd35,
            types: &[ControlType::Canny],
            union: false,
        },
        files: &[sd35_controlnet!(
            "sd3.5_large_controlnet_canny.safetensors",
            "4bc5cf949f6501a4bd125c6c1190e8fba0f1471f5ce36e9ebd1114867abedd4c"
        )],
        license: STABILITY_COMMUNITY,
    },
    CatalogEntry {
        id: "sd35-large-depth",
        name: "SD 3.5 Large Depth",
        description: "Follows a depth map; needs a Hugging Face token",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Sd35,
            types: &[ControlType::Depth],
            union: false,
        },
        files: &[sd35_controlnet!(
            "sd3.5_large_controlnet_depth.safetensors",
            "d6ded6aa4f60eda74ae48a8fdc1a9fa11b36f05488975916f1ecd4834fddffd0"
        )],
        license: STABILITY_COMMUNITY,
    },
    CatalogEntry {
        id: "sd35-large-blur",
        name: "SD 3.5 Large Blur",
        description: "Keeps a picture's layout and colours; needs a Hugging Face token",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Sd35,
            types: &[ControlType::Tile],
            union: false,
        },
        files: &[sd35_controlnet!(
            "sd3.5_large_controlnet_blur.safetensors",
            "43d71c6f570d93e04a2d00711c530c74dcd7eef5d322efaab967c2d8296854dc"
        )],
        license: STABILITY_COMMUNITY,
    },
    CatalogEntry {
        id: "flux-canny",
        name: "Flux.1 Canny",
        description: "Follows the edges of a picture (InstantX)",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Flux,
            types: &[ControlType::Canny],
            union: false,
        },
        files: &[controlnet(
            "instantx-flux1-dev-controlnet-canny.safetensors",
            "https://huggingface.co/InstantX/FLUX.1-dev-Controlnet-Canny/resolve/e7cee4b2afa335bf8f913f2b044764b1a1b01881/diffusion_pytorch_model.safetensors",
            "55b8b2c5f8aeca6d833e70af24585b44e26a6cd25d3076471272b61dbbef6e83",
        )],
        license: FLUX_1_DEV_NON_COMMERCIAL,
    },
    CatalogEntry {
        id: "flux-depth",
        name: "Flux.1 Depth",
        description: "Follows a depth map (Shakker Labs)",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::Flux,
            types: &[ControlType::Depth],
            union: false,
        },
        files: &[controlnet(
            "shakker-flux1-dev-controlnet-depth.safetensors",
            "https://huggingface.co/Shakker-Labs/FLUX.1-dev-ControlNet-Depth/resolve/2fdfbcf28432e544b41151b1064a1666fd0d5b47/diffusion_pytorch_model.safetensors",
            "a4ba307773cb1f51c815f5b8ddf76b199465f3e89a05676f9a0bcab9d5a23d2b",
        )],
        license: FLUX_1_DEV_NON_COMMERCIAL,
    },
    CatalogEntry {
        id: "qwen-image-union",
        name: "Qwen Image Union",
        description: "One model for edges, depth, pose and line art (InstantX)",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::QwenImage,
            types: &[
                ControlType::Canny,
                ControlType::Depth,
                ControlType::Pose,
                ControlType::Lineart,
            ],
            // It works out the type itself: it has no type input to set.
            union: false,
        },
        files: &[controlnet(
            "Qwen-Image-InstantX-ControlNet-Union.safetensors",
            "https://huggingface.co/Comfy-Org/Qwen-Image-InstantX-ControlNets/resolve/90cf72c3b0e4b11f9a0037727459dbdd03ae029b/split_files/controlnet/Qwen-Image-InstantX-ControlNet-Union.safetensors",
            "d51dca0073366a675108d5b83c3b7ef941cf2214c9a1c95c23f1e9a228ddbdb0",
        )],
        license: APACHE_2_0,
    },
    CatalogEntry {
        id: "z-image-turbo-fun-union-lite",
        name: "Z-Image Turbo Fun Union (lite)",
        description: "One model for edges, depth, pose and line art, made for Z-Image Turbo (Alibaba PAI)",
        uses: ControlModelUse::ControlNet {
            family: RecipeArch::ZImage,
            types: &[
                ControlType::Canny,
                ControlType::Depth,
                ControlType::Pose,
                ControlType::Lineart,
            ],
            // It works out the type itself: `ZImageFunControlnet` has no type input.
            union: false,
        },
        // The 2602 lite file (2.0 GB; the full one is 6.7 GB): control on fewer layers, so
        // it takes a strong strength more naturally and suits smaller cards.
        files: &[controlnet_for(
            ControlNetMethod::FunModelPatch,
            "Z-Image-Turbo-Fun-Controlnet-Union-2.1-lite-2602-8steps.safetensors",
            "https://huggingface.co/alibaba-pai/Z-Image-Turbo-Fun-Controlnet-Union-2.1/resolve/5155fc56d17821007d6f62ac192c09e0f0e72016/Z-Image-Turbo-Fun-Controlnet-Union-2.1-lite-2602-8steps.safetensors",
            "3ea098db9bd145be525c7e2366920b6d76c5ffd46b3d7aa8169bbc943fdaee35",
        )],
        license: APACHE_2_0,
    },
    CatalogEntry {
        id: "style-ipadapter-sd15",
        name: "IP-Adapter Plus (SD 1.5)",
        description: "Style reference for SD 1.5: the adapter and its image encoder",
        uses: ControlModelUse::StyleReference(StyleReference::IpAdapterSd15),
        files: &[IPADAPTER_PLUS_SD15, CLIP_VISION_VIT_H],
        license: APACHE_2_0,
    },
    CatalogEntry {
        id: "style-ipadapter-sdxl",
        name: "IP-Adapter Plus (SDXL)",
        description: "Style reference for SDXL, Pony and Illustrious: the adapter and its image encoder",
        uses: ControlModelUse::StyleReference(StyleReference::IpAdapterSdxl),
        files: &[IPADAPTER_PLUS_SDXL, CLIP_VISION_VIT_H],
        license: APACHE_2_0,
    },
    CatalogEntry {
        id: "style-flux-redux",
        name: "Flux Redux",
        description: "Style reference for Flux.1: Redux and its image encoder; needs a Hugging Face token",
        uses: ControlModelUse::StyleReference(StyleReference::FluxRedux),
        files: &[FLUX_REDUX, SIGCLIP_VISION],
        license: FLUX_REDUX_LICENSE,
    },
    CatalogEntry {
        id: "style-flux-uso",
        name: "USO",
        description: "Style reference for Flux.1 (ByteDance): its projector, its LoRA and Redux's image encoder",
        uses: ControlModelUse::StyleReference(StyleReference::FluxUso),
        files: &[USO_PROJECTOR, USO_LORA, SIGCLIP_VISION],
        license: USO_LICENSE,
    },
    CatalogEntry {
        id: "style-krea2",
        name: "Krea 2 Style Reference",
        description: "Style reference for Krea 2: its style reference LoRA",
        uses: ControlModelUse::StyleReference(StyleReference::Krea2StyleLora),
        files: &[KREA2_STYLE_LORA],
        license: KREA_2_COMMUNITY,
    },
    CatalogEntry {
        id: SEGMENTATION_ENTRY_ID,
        name: "WeVisOne-VL 4B",
        description: "Finds what you name: Select by name in the mask editor, and Remove background",
        uses: ControlModelUse::Segmentation,
        files: &[WEVISONE_VL_4B],
        license: APACHE_2_0,
    },
];

/// The catalog row `id`.
///
/// # Errors
/// When no row has that id.
pub(crate) fn catalog_entry(id: &str) -> Result<&'static CatalogEntry, String> {
    CATALOG
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("Unknown ControlNet or style model: {id}"))
}

/// The catalog row holding `style`'s files.
fn style_entry(style: StyleReference) -> &'static CatalogEntry {
    CATALOG
        .iter()
        .find(|e| e.uses == ControlModelUse::StyleReference(style))
        .expect("every style reference has a catalog row")
}

/// Every file `style` loads, one per models folder: the IP-Adapter (`ipadapter`), Redux
/// (`style_models`), USO's projector (`model_patches`) or a style LoRA (`loras`, USO and
/// Krea 2), and the image encoder it reads the picture with (`clip_vision`), if any.
pub(crate) fn style_files(style: StyleReference) -> &'static [ModelFile] {
    style_entry(style).files
}

/// The Select by name row: what Select by name and Remove background need installed.
pub(crate) fn segmentation_entry() -> &'static CatalogEntry {
    CATALOG
        .iter()
        .find(|e| e.uses == ControlModelUse::Segmentation)
        .expect("the Select by name model has a catalog row")
}

/// The WeVisOne-VL file Select by name and Remove background load (`CLIPLoader`'s
/// `clip_name` is its file name).
pub(crate) fn segmentation_file() -> ModelFile {
    segmentation_entry().files[0]
}

/// The catalog id that installs `style`'s files, for the Studio's Download button.
pub fn style_entry_id(style: StyleReference) -> &'static str {
    style_entry(style).id
}

/// True when the ControlNet file `filename` (in the `controlnet` folder) is a catalog union
/// model, which must be told the control type. A file the user added is left in auto mode:
/// `SetUnionControlNetType` means nothing to a ControlNet that reads one type.
pub(crate) fn is_union_controlnet(filename: &str) -> bool {
    CATALOG.iter().any(|e| {
        matches!(e.uses, ControlModelUse::ControlNet { union: true, .. })
            && e.files.iter().any(|f| f.filename == filename)
    })
}

/// Whether every file of `entry` is installed ([`InstalledModels::file_ready`]).
pub(crate) fn entry_ready(installed: &InstalledModels, entry: &CatalogEntry) -> bool {
    entry
        .files
        .iter()
        .all(|f| installed.file_ready(&f.rel_path(), f.url))
}

/// The rows Settings > Storage lists: each installed row, and each partial one with a file
/// on disk as the very download the ledger recorded, so it can be freed. A file another
/// installed row also lists (the shared ViT-H encoder) does not make a row partial: its
/// Uninstall would keep that file, so the row could never leave the list.
pub(crate) fn installed_entries(installed: &InstalledModels) -> Vec<&'static CatalogEntry> {
    let ready: Vec<&CatalogEntry> = CATALOG
        .iter()
        .filter(|e| entry_ready(installed, e))
        .collect();
    CATALOG
        .iter()
        .filter(|e| {
            ready.iter().any(|r| r.id == e.id)
                || e.files.iter().any(|f| {
                    installed.recorded_download(&f.rel_path()).is_some()
                        && !ready.iter().any(|r| r.files.contains(f))
                })
        })
        .collect()
}

/// What kind of catalog row a [`ControlModelInfo`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ControlModelKind {
    /// A ControlNet model.
    Controlnet,
    /// The files a style reference loads.
    StyleReference,
    /// The Select by name model (also what Remove background runs).
    Segmentation,
}

/// One catalog row as the Studio shows it.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ControlModelInfo {
    /// Catalog id, for `ensure_download` and Uninstall.
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: ControlModelKind,
    /// ControlNet only: the family whose Blueprints run it (`sdxl` for Pony and Illustrious
    /// too, see `ArchProfile::controlnet`).
    pub family: Option<RecipeArch>,
    /// ControlNet only: the control images it reads.
    pub control_types: Vec<ControlType>,
    /// Style reference only: what it runs (one of `ArchProfile::style_references`).
    pub style_reference: Option<StyleReference>,
    /// ControlNet only: its file in its family's ControlNet folder (`controlnet`, or
    /// `model_patches` for Z-Image), as the model picker names it.
    pub filename: Option<String>,
    /// The Hugging Face licenses its files need accepted first, one per maker repo. Install
    /// asks for a token and the acceptance first when there are any.
    pub acceptance: Vec<AcceptanceGate>,
    /// Its model's license, as the panels show it (every catalog row has one).
    pub license: ModelLicense,
    /// Every file is installed.
    pub ready: bool,
}

/// The license gates of `files`, one per check link, in file order.
fn acceptances<'a>(files: impl IntoIterator<Item = &'a ModelFile>) -> Vec<LicenseAcceptance> {
    let mut gates: Vec<LicenseAcceptance> = Vec::new();
    for gate in files.into_iter().filter_map(|f| f.acceptance) {
        let gate = gate.to_acceptance();
        if !gates.iter().any(|g| g.check_url() == gate.check_url()) {
            gates.push(gate);
        }
    }
    gates
}

/// The license gates of row `entry`'s files that are not installed yet, which its install
/// checks before anything downloads (see [`crate::blueprints::check_acceptances`]).
pub(crate) fn pending_acceptances(
    installed: &InstalledModels,
    entry: &CatalogEntry,
) -> Vec<LicenseAcceptance> {
    acceptances(
        entry
            .files
            .iter()
            .filter(|f| !installed.file_ready(&f.rel_path(), f.url)),
    )
}

/// `entry` as the Studio shows it.
fn info(installed: &InstalledModels, entry: &CatalogEntry) -> ControlModelInfo {
    let ready = entry_ready(installed, entry);
    let base = ControlModelInfo {
        id: entry.id.into(),
        name: entry.name.into(),
        description: entry.description.into(),
        kind: ControlModelKind::Controlnet,
        family: None,
        control_types: Vec::new(),
        style_reference: None,
        filename: None,
        acceptance: acceptances(entry.files)
            .iter()
            .map(LicenseAcceptance::gate)
            .collect(),
        license: entry.license.to_license(),
        ready,
    };
    match entry.uses {
        ControlModelUse::ControlNet { family, types, .. } => ControlModelInfo {
            family: Some(family),
            control_types: types.to_vec(),
            filename: entry.files.first().map(|f| f.filename.into()),
            ..base
        },
        ControlModelUse::StyleReference(style) => ControlModelInfo {
            kind: ControlModelKind::StyleReference,
            style_reference: Some(style),
            ..base
        },
        ControlModelUse::Segmentation => ControlModelInfo {
            kind: ControlModelKind::Segmentation,
            ..base
        },
    }
}

/// Every catalog row, with whether it is installed.
///
/// # Errors
/// When the install ledger can't be read.
pub fn list_control_models(app: &AppHandle) -> Result<Vec<ControlModelInfo>, String> {
    let installed = InstalledModels::load(app)?;
    Ok(CATALOG.iter().map(|e| info(&installed, e)).collect())
}

/// The files row `id` downloads, for its install job: `(label, url, dest, sha256)`.
///
/// # Errors
/// When `id` is not a catalog row, or the models folder can't be made.
pub fn http_files(
    app: &AppHandle,
    id: &str,
) -> Result<Vec<(String, String, PathBuf, &'static str)>, String> {
    let entry = catalog_entry(id)?;
    let models = comfy::models_dir(app)?;
    entry
        .files
        .iter()
        .map(|f| {
            let dest = models.join(f.rel_path());
            if let Some(dir) = dest.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            Ok((f.filename.to_string(), f.url.to_string(), dest, f.sha256))
        })
        .collect()
}

/// Each catalog row as a pack, for the uninstall protect set and the unused-files sweep:
/// the ViT-H encoder stays while either IP-Adapter row is installed.
pub(crate) fn pack_files() -> Vec<PackFiles> {
    CATALOG
        .iter()
        .map(|e| PackFiles {
            pack: PackRef::ControlModel(e.id),
            files: e
                .files
                .iter()
                .map(|f| KnownFile {
                    rel: f.rel_path(),
                    url: f.url.into(),
                })
                .collect(),
        })
        .collect()
}

/// The catalog ids whose files a generate loads: the row of its ControlNet model file
/// (`controlnet_model`), and every style row when it sends a style reference (`style`). A
/// generate never loads the Select by name model.
pub(crate) fn ids_used(controlnet_model: Option<&str>, style: bool) -> Vec<&'static str> {
    CATALOG
        .iter()
        .filter(|e| match e.uses {
            ControlModelUse::ControlNet { .. } => {
                controlnet_model.is_some_and(|model| e.files.iter().any(|f| f.filename == model))
            }
            ControlModelUse::StyleReference(_) => style,
            ControlModelUse::Segmentation => false,
        })
        .map(|e| e.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::arch_profile;
    use std::collections::HashSet;

    #[test]
    fn every_file_pins_a_commit_and_a_sha256() {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for entry in CATALOG {
            assert!(ids.insert(entry.id), "{} twice", entry.id);
            assert!(!entry.files.is_empty(), "{}", entry.id);
            for f in entry.files {
                assert!(crate::download::is_sha256_hex(f.sha256), "{}", f.url);
                assert!(
                    crate::providers::hf_link_names_commit(f.url),
                    "{} must name a commit",
                    f.url
                );
                crate::safe_path::model_file(f.folder, f.filename).unwrap();
                // One file name, one download: a shared encoder is the same file twice.
                if !names.insert((f.folder, f.filename)) {
                    assert!(
                        [CLIP_VISION_VIT_H, SIGCLIP_VISION].contains(f),
                        "{} is listed twice",
                        f.filename
                    );
                }
            }
        }
    }

    #[test]
    fn controlnets_are_single_files_in_their_methods_folder_for_a_family_that_takes_one() {
        for entry in CATALOG {
            if let ControlModelUse::ControlNet { family, types, .. } = entry.uses {
                assert_eq!(entry.files.len(), 1, "{}", entry.id);
                let support = arch_profile(family)
                    .controlnet
                    .unwrap_or_else(|| panic!("{}: {family} takes no ControlNet", entry.id));
                assert_eq!(support.family, family, "{}", entry.id);
                assert_eq!(
                    entry.files[0].folder,
                    support.method.models_dir(),
                    "{}",
                    entry.id
                );
                assert!(!types.is_empty(), "{}", entry.id);
            }
        }
        // Every family that takes a ControlNet has at least one to download.
        for arch in RecipeArch::ALL {
            if let Some(support) = arch_profile(*arch).controlnet {
                assert!(
                    CATALOG.iter().any(|e| matches!(
                        e.uses,
                        ControlModelUse::ControlNet { family: f, .. } if f == support.family
                    )),
                    "no ControlNet to download for {}",
                    support.family
                );
            }
        }
        // Z-Image's Fun ControlNet loads with `ModelPatchLoader`, from `model_patches`.
        let fun = catalog_entry("z-image-turbo-fun-union-lite").unwrap();
        assert_eq!(fun.files[0].folder, MODEL_PATCHES_DIR);
        assert!(!is_union_controlnet(fun.files[0].filename));
        assert_eq!(
            ids_used(Some(fun.files[0].filename), false),
            ["z-image-turbo-fun-union-lite"]
        );
    }

    #[test]
    fn every_style_reference_has_a_file_in_each_folder_it_reads() {
        let mut seen = HashSet::new();
        for arch in RecipeArch::ALL {
            for style in arch_profile(*arch).style_references {
                seen.insert(*style);
                let folders: Vec<&str> = style_files(*style).iter().map(|f| f.folder).collect();
                let want: &[&str] = match style {
                    StyleReference::IpAdapterSd15 | StyleReference::IpAdapterSdxl => {
                        &[IPADAPTER_MODELS_DIR, CLIP_VISION_MODELS_DIR]
                    }
                    StyleReference::FluxRedux => &[STYLE_MODELS_DIR, CLIP_VISION_MODELS_DIR],
                    StyleReference::FluxUso => {
                        &[MODEL_PATCHES_DIR, LORAS_DIR, CLIP_VISION_MODELS_DIR]
                    }
                    StyleReference::Krea2StyleLora => &[LORAS_DIR],
                };
                assert_eq!(folders, want, "{style:?}");
                assert_eq!(
                    catalog_entry(style_entry_id(*style)).unwrap().files,
                    style_files(*style)
                );
            }
        }
        // Every catalog style row runs on some arch.
        for entry in CATALOG {
            if let ControlModelUse::StyleReference(style) = entry.uses {
                assert!(seen.contains(&style), "{}: no arch runs it", entry.id);
            }
        }
        // USO reads the picture with the encoder Redux ships: one download for both.
        assert!(style_files(StyleReference::FluxUso).contains(&SIGCLIP_VISION));
        assert!(style_files(StyleReference::FluxRedux).contains(&SIGCLIP_VISION));
        // Krea 2's LoRA comes from the commit both Krea 2 Blueprints pin.
        assert!(KREA2_STYLE_LORA.url.starts_with(
            "https://huggingface.co/Comfy-Org/Krea-2/resolve/588feaf955b08b9ac4723eeb751752ab045dba71/"
        ));
        // USO by its new repo name, not the old one that redirects.
        for f in [USO_PROJECTOR, USO_LORA] {
            assert!(
                f.url
                    .starts_with("https://huggingface.co/Comfy-Org/USO-1.0/resolve/"),
                "{}",
                f.url
            );
        }
    }

    #[test]
    fn only_catalog_union_models_are_told_the_type() {
        assert!(is_union_controlnet(
            "xinsir-controlnet-union-sdxl-promax.safetensors"
        ));
        assert!(!is_union_controlnet(
            "control_v11p_sd15_canny_fp16.safetensors"
        ));
        // InstantX's Qwen union reads the type from the image itself.
        assert!(!is_union_controlnet(
            "Qwen-Image-InstantX-ControlNet-Union.safetensors"
        ));
        // A union model the user added keeps auto mode.
        assert!(!is_union_controlnet("my-union.safetensors"));
    }

    #[test]
    fn a_generate_uses_its_controlnet_row_and_the_style_rows() {
        let used = ids_used(Some("control_v11p_sd15_canny_fp16.safetensors"), false);
        assert_eq!(used, ["sd15-canny"]);
        assert!(ids_used(Some("mine.safetensors"), false).is_empty());
        let style = ids_used(None, true);
        assert_eq!(
            style,
            [
                "style-ipadapter-sd15",
                "style-ipadapter-sdxl",
                "style-flux-redux",
                "style-flux-uso",
                "style-krea2"
            ]
        );
    }

    #[test]
    fn every_file_has_a_ledger_key() {
        for pack in pack_files() {
            for file in &pack.files {
                let key = crate::db::asset_key(file.rel.to_str().unwrap()).unwrap();
                assert!(!key.is_empty());
            }
        }
    }

    #[test]
    fn storage_lists_installed_and_partial_rows_but_not_one_held_by_a_shared_file() {
        let root = crate::user_packs::tests::temp_root("control-models-installed");
        let download = |f: &ModelFile| {
            let path = root.join(f.rel_path());
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"w").unwrap();
            crate::db::ModelAsset {
                rel_path: crate::db::asset_key(f.rel_path().to_str().unwrap()).unwrap(),
                url: f.url.into(),
                size: 1,
                sha256: None,
                completed_at: 1,
            }
        };
        let ids = |rows: Vec<crate::db::ModelAsset>| -> Vec<&str> {
            installed_entries(&InstalledModels::new(root.clone(), rows))
                .into_iter()
                .map(|e| e.id)
                .collect()
        };
        assert!(ids(Vec::new()).is_empty());
        // SDXL's IP-Adapter is installed: the SD 1.5 row shares only its encoder.
        let sdxl = vec![download(&IPADAPTER_PLUS_SDXL), download(&CLIP_VISION_VIT_H)];
        assert_eq!(ids(sdxl.clone()), ["style-ipadapter-sdxl"]);
        // Both installed: both listed.
        let mut both = sdxl;
        both.push(download(&IPADAPTER_PLUS_SD15));
        assert_eq!(ids(both), ["style-ipadapter-sd15", "style-ipadapter-sdxl"]);
        // A partial install (Redux without its encoder) is listed, so it can be freed;
        // so is the encoder alone once no installed row holds it.
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(ids(vec![download(&FLUX_REDUX)]), ["style-flux-redux"]);
        assert_eq!(
            ids(vec![download(&CLIP_VISION_VIT_H)]),
            ["style-ipadapter-sd15", "style-ipadapter-sdxl"]
        );
        // Redux installed: USO shares only its encoder, so it isn't listed.
        let redux = vec![download(&FLUX_REDUX), download(&SIGCLIP_VISION)];
        assert_eq!(ids(redux.clone()), ["style-flux-redux"]);
        let mut both = redux;
        both.push(download(&USO_PROJECTOR));
        both.push(download(&USO_LORA));
        assert_eq!(ids(both), ["style-flux-redux", "style-flux-uso"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn every_row_states_its_license() {
        let installed = InstalledModels::empty(Path::new("C:/nowhere"));
        for entry in CATALOG {
            let row = info(&installed, entry);
            crate::catalog_license::check_license(&row.license)
                .unwrap_or_else(|e| panic!("{}: {e}", entry.id));
            assert_eq!(row.license, entry.license.to_license(), "{}", entry.id);
        }
        let commercial = |id: &str| catalog_entry(id).unwrap().license.commercial_use;
        for id in ["flux-canny", "flux-depth", "style-flux-redux"] {
            assert_eq!(commercial(id), CommercialUse::No, "{id}");
        }
        for id in [
            "sd35-large-canny",
            "sd35-large-depth",
            "sd35-large-blur",
            "style-krea2",
        ] {
            assert_eq!(commercial(id), CommercialUse::RevenueCap, "{id}");
        }
        for id in [
            "sd15-canny",
            "sdxl-union-promax",
            "qwen-image-union",
            "z-image-turbo-fun-union-lite",
            "style-ipadapter-sd15",
            "style-ipadapter-sdxl",
            "style-flux-uso",
            SEGMENTATION_ENTRY_ID,
        ] {
            assert_eq!(commercial(id), CommercialUse::Yes, "{id}");
        }
    }

    #[test]
    fn files_under_a_gated_license_come_from_the_makers_repo_and_are_checked_there() {
        let installed = InstalledModels::empty(Path::new("C:/nowhere"));
        let gated: Vec<&str> = CATALOG
            .iter()
            .filter(|e| e.files.iter().any(|f| f.acceptance.is_some()))
            .map(|e| e.id)
            .collect();
        assert_eq!(
            gated,
            [
                "sd35-large-canny",
                "sd35-large-depth",
                "sd35-large-blur",
                "style-flux-redux"
            ]
        );
        for entry in CATALOG {
            for f in entry.files {
                let Some(gate) = f.acceptance else {
                    continue;
                };
                crate::catalog_license::check_acceptance(&gate)
                    .unwrap_or_else(|e| panic!("{}: {e}", entry.id));
                // The maker publishes the very file: it downloads from the repo the
                // license is accepted in, at the commit the check asks at.
                assert!(
                    f.url.starts_with(&format!(
                        "https://huggingface.co/{}/resolve/{}/",
                        gate.check_repo, gate.check_revision
                    )),
                    "{}: {}",
                    entry.id,
                    f.url
                );
            }
            let row = info(&installed, entry);
            // The description says so exactly when Install will ask.
            assert_eq!(
                entry.description.contains("needs a Hugging Face token"),
                !row.acceptance.is_empty(),
                "{}",
                entry.id
            );
        }
        let redux = info(&installed, catalog_entry("style-flux-redux").unwrap());
        assert_eq!(redux.acceptance.len(), 1, "the SigLIP encoder is open");
        assert_eq!(
            redux.acceptance[0].repo,
            "black-forest-labs/FLUX.1-Redux-dev"
        );
        assert_eq!(
            redux.acceptance[0].page_url,
            "https://huggingface.co/black-forest-labs/FLUX.1-Redux-dev"
        );
        assert_eq!(
            redux.acceptance[0].check_url,
            "https://huggingface.co/black-forest-labs/FLUX.1-Redux-dev/resolve/11deb8ffd0f117b9901605b34e2afaf33deb431f/model_index.json"
        );
        let canny = info(&installed, catalog_entry("sd35-large-canny").unwrap());
        assert_eq!(
            canny.acceptance[0].repo,
            "stabilityai/stable-diffusion-3.5-controlnets"
        );
        // Open mirrors of Krea 2's LoRA and Apache-2.0 models need no login.
        for id in ["style-krea2", "style-flux-uso", SEGMENTATION_ENTRY_ID] {
            assert!(info(&installed, catalog_entry(id).unwrap())
                .acceptance
                .is_empty());
        }
    }

    #[test]
    fn only_files_still_to_download_are_checked() {
        let root = crate::user_packs::tests::temp_root("control-acceptance");
        let redux = catalog_entry("style-flux-redux").unwrap();
        let pending = pending_acceptances(&InstalledModels::empty(&root), redux);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].check_repo, "black-forest-labs/FLUX.1-Redux-dev");
        // Redux on disk as the very download the ledger recorded: nothing left to check,
        // even though its open image encoder is still missing.
        let dest = root.join(FLUX_REDUX.rel_path());
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(&dest, b"weights").unwrap();
        let row = crate::db::ModelAsset {
            rel_path: crate::db::asset_key(FLUX_REDUX.rel_path().to_str().unwrap()).unwrap(),
            url: FLUX_REDUX.url.into(),
            size: 7,
            sha256: None,
            completed_at: 0,
        };
        let installed = InstalledModels::new(root.clone(), [row]);
        assert!(pending_acceptances(&installed, redux).is_empty());
        // The SD 3.5 rows share one gate, but each row checks its own.
        let canny = catalog_entry("sd35-large-canny").unwrap();
        assert_eq!(pending_acceptances(&installed, canny).len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn info_says_what_each_row_is_for() {
        let installed = InstalledModels::empty(Path::new("C:/nowhere"));
        let union = info(&installed, catalog_entry("sdxl-union-promax").unwrap());
        assert_eq!(union.kind, ControlModelKind::Controlnet);
        assert_eq!(union.family, Some(RecipeArch::Sdxl));
        assert_eq!(union.control_types, ControlType::ALL);
        assert_eq!(
            union.filename.as_deref(),
            Some("xinsir-controlnet-union-sdxl-promax.safetensors")
        );
        assert!(!union.ready);
        let redux = info(&installed, catalog_entry("style-flux-redux").unwrap());
        assert_eq!(redux.kind, ControlModelKind::StyleReference);
        assert_eq!(redux.style_reference, Some(StyleReference::FluxRedux));
        assert_eq!(redux.family, None);
        assert_eq!(redux.filename, None);
        let uso = info(&installed, catalog_entry("style-flux-uso").unwrap());
        assert_eq!(uso.style_reference, Some(StyleReference::FluxUso));
        let krea2 = info(&installed, catalog_entry("style-krea2").unwrap());
        assert_eq!(krea2.style_reference, Some(StyleReference::Krea2StyleLora));
        let fun = info(
            &installed,
            catalog_entry("z-image-turbo-fun-union-lite").unwrap(),
        );
        assert_eq!(fun.kind, ControlModelKind::Controlnet);
        assert_eq!(fun.family, Some(RecipeArch::ZImage));
        assert_eq!(
            fun.filename.as_deref(),
            Some("Z-Image-Turbo-Fun-Controlnet-Union-2.1-lite-2602-8steps.safetensors")
        );
        let segment = info(&installed, catalog_entry(SEGMENTATION_ENTRY_ID).unwrap());
        assert_eq!(segment.kind, ControlModelKind::Segmentation);
        assert_eq!(segment.family, None);
        assert_eq!(segment.style_reference, None);
        assert!(segment.control_types.is_empty());
        assert!(segment.acceptance.is_empty());
    }

    #[test]
    fn select_by_name_is_one_pinned_wevisone_file_a_generate_never_loads() {
        let entry = segmentation_entry();
        assert_eq!(entry.id, SEGMENTATION_ENTRY_ID);
        let file = segmentation_file();
        assert_eq!(entry.files, [file]);
        // `CLIPLoader` lists `text_encoders`; WeVisOne-VL is recognised from its weights.
        assert_eq!(file.folder, TEXT_ENCODERS_DIR);
        assert_eq!(file.filename, "wevisone_vl_4b_int8_convrot.safetensors");
        assert!(file.url.starts_with(
            "https://huggingface.co/Comfy-Org/WeVisOne-VL/resolve/135355350443103e34089dd39264fe0651691929/"
        ));
        assert!(file
            .url
            .ends_with(&format!("/text_encoders/{}", file.filename)));
        assert!(file.acceptance.is_none(), "Apache-2.0 and not gated");
        let key = crate::db::asset_key(file.rel_path().to_str().unwrap()).unwrap();
        assert_eq!(key, format!("text_encoders/{}", file.filename));
        // Not a ControlNet, not a style reference.
        assert!(!is_union_controlnet(file.filename));
        assert!(!ids_used(Some(file.filename), true).contains(&SEGMENTATION_ENTRY_ID));
        // It is a pack of its own, so Uninstall and the unused-files sweep know its file.
        assert!(pack_files().iter().any(|p| {
            p.pack == PackRef::ControlModel(SEGMENTATION_ENTRY_ID)
                && p.files.iter().any(|f| f.rel == file.rel_path())
        }));
    }
}
