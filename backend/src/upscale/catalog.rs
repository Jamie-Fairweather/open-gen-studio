use crate::blueprints::CommercialUse;
use crate::catalog_license::{CatalogLicense, APACHE_2_0};
use crate::comfy;
use crate::model_assets::{InstalledModels, KnownFile};
use crate::model_uninstall::{PackFiles, PackRef};
use crate::upscale::types::{
    UpscaleKind, UpscaleModelInfo, DEFAULT_UPSCALE_ID, SEEDVR2_DEFAULT_ID, SEEDVR2_VAE_FILENAME,
    SEEDVR2_VAE_SHA256, SEEDVR2_VAE_URL, SUPIR_SDXL_FILENAME, SUPIR_SDXL_SHA256, SUPIR_SDXL_URL,
};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

#[derive(Debug, Clone, Copy)]
pub(crate) struct CatalogEntry {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    /// What it is for and what it needs. Its license is `license`, not part of this line.
    pub(crate) description: &'static str,
    pub(crate) filename: &'static str,
    /// Download link. A Hugging Face link names the commit `sha256` was read from, not a
    /// branch (`bun scripts/pin-hashes.mjs <url>` prints both for a `resolve/main` link).
    pub(crate) url: &'static str,
    /// SHA-256 the download must match (`bun scripts/pin-hashes.mjs <url>`).
    pub(crate) sha256: &'static str,
    pub(crate) scale: u32,
    pub(crate) kind: UpscaleKind,
    /// The model's license, from its card. SUPIR's is SUPIR's own, not the license of the
    /// SDXL checkpoint it runs on (that one is the `sdxl-base` Blueprint's).
    pub(crate) license: CatalogLicense,
}

/// A file every model of one kind runs with, downloaded with the first of them and kept
/// while any of them (or an Official Blueprint that lists it) is installed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Companion {
    /// What messages call it.
    pub(crate) label: &'static str,
    /// Folder under the models folder.
    pub(crate) subdir: &'static str,
    pub(crate) filename: &'static str,
    /// Download link, pinned to a commit.
    pub(crate) url: &'static str,
    /// SHA-256 the download must match.
    pub(crate) sha256: &'static str,
}

impl Companion {
    /// The file relative to the models folder.
    pub(crate) fn rel_path(&self) -> PathBuf {
        Path::new(self.subdir).join(self.filename)
    }

    fn known_file(&self) -> KnownFile {
        KnownFile {
            rel: self.rel_path(),
            url: self.url.into(),
        }
    }
}

/// The SDXL checkpoint SUPIR patches (shared with the `sdxl-base` Blueprint).
const SUPIR_SDXL: Companion = Companion {
    label: "SDXL checkpoint",
    subdir: "checkpoints",
    filename: SUPIR_SDXL_FILENAME,
    url: SUPIR_SDXL_URL,
    sha256: SUPIR_SDXL_SHA256,
};

/// The VAE every SeedVR2 model encodes and decodes with.
const SEEDVR2_VAE: Companion = Companion {
    label: "SeedVR2 VAE",
    subdir: "vae",
    filename: SEEDVR2_VAE_FILENAME,
    url: SEEDVR2_VAE_URL,
    sha256: SEEDVR2_VAE_SHA256,
};

/// The file models of `kind` run with, or `None` for a plain SR model.
pub(crate) fn companion(kind: UpscaleKind) -> Option<&'static Companion> {
    match kind {
        UpscaleKind::Sr => None,
        UpscaleKind::Supir => Some(&SUPIR_SDXL),
        UpscaleKind::Seedvr2 => Some(&SEEDVR2_VAE),
    }
}

/// What every SeedVR2 description ends with: the hardware its int8 weights need.
macro_rules! seedvr2_needs {
    () => {
        "Needs an NVIDIA RTX 20-series or newer card."
    };
}

/// 4x UltraSharp's license (Kim2091's card).
const CC_BY_NC_SA_4_0: CatalogLicense = CatalogLicense {
    name: "CC BY-NC-SA 4.0",
    url: "https://creativecommons.org/licenses/by-nc-sa/4.0/",
    commercial_use: CommercialUse::No,
    terms: "Non-commercial use only. Credit the author and share changes under the same license.",
};

/// The Nomos and BHI models' license (Phips' cards).
const CC_BY_4_0: CatalogLicense = CatalogLicense {
    name: "CC BY 4.0",
    url: "https://creativecommons.org/licenses/by/4.0/",
    commercial_use: CommercialUse::Yes,
    terms: "Free for any use, including commercial. Credit the author.",
};

/// Real-ESRGAN's license (its GitHub repo, where the weights are released).
const REAL_ESRGAN_BSD_3: CatalogLicense = CatalogLicense {
    name: "BSD-3-Clause",
    url: "https://github.com/xinntao/Real-ESRGAN/blob/master/LICENSE",
    commercial_use: CommercialUse::Yes,
    terms: "Free for any use, including commercial. Keep the copyright notice.",
};

/// SUPIR's own license (SupPixel): its weights are for non-commercial use only.
const SUPIR_LICENSE: CatalogLicense = CatalogLicense {
    name: "SUPIR Software License",
    url: "https://github.com/Fanghua-Yu/SUPIR/blob/master/LICENSE",
    commercial_use: CommercialUse::No,
    terms: "Non-commercial use only, including restoring images you sell. Commercial use needs written permission from SupPixel.",
};

/// A SeedVR2 description: `what` it is for, then [`seedvr2_needs`].
macro_rules! seedvr2_description {
    ($what:literal) => {
        concat!($what, " ", seedvr2_needs!())
    };
}

pub(crate) const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        id: "4x-ultrasharp",
        name: "4x UltraSharp",
        description: "Crisp edges for AI-generated art.",
        filename: "4x-UltraSharp.pth",
        url: "https://huggingface.co/Kim2091/UltraSharp/resolve/920fe218c211f831b43cb30327f203e2b59f5dab/4x-UltraSharp.pth",
        sha256: "a5812231fc936b42af08a5edba784195495d303d5b3248c24489ef0c4021fe01",
        scale: 4,
        kind: UpscaleKind::Sr,
        license: CC_BY_NC_SA_4_0,
    },
    CatalogEntry {
        id: "realesrgan-x4plus",
        name: "RealESRGAN x4plus",
        description: "General / photo-like 4× upscale.",
        filename: "RealESRGAN_x4plus.pth",
        url: "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.1.0/RealESRGAN_x4plus.pth",
        sha256: "4fa0d38905f75ac06eb49a7951b426670021be3018265fd191d2125df9d682f1",
        scale: 4,
        kind: UpscaleKind::Sr,
        license: REAL_ESRGAN_BSD_3,
    },
    CatalogEntry {
        id: "realesrgan-x2plus",
        name: "RealESRGAN x2plus",
        description: "Modest 2× enlarge.",
        filename: "RealESRGAN_x2plus.pth",
        url: "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.1/RealESRGAN_x2plus.pth",
        sha256: "49fafd45f8fd7aa8d31ab2a22d14d91b536c34494a5cfe31eb5d89c2fa266abb",
        scale: 2,
        kind: UpscaleKind::Sr,
        license: REAL_ESRGAN_BSD_3,
    },
    CatalogEntry {
        id: "4x-nomos8k-sc",
        name: "4x Nomos8k SC",
        description: "Photo ESRGAN - JPEG / light blur (Nomos8k).",
        filename: "4xNomos8kSC.safetensors",
        url: "https://huggingface.co/Phips/4xNomos8kSC/resolve/623bdf3d1ec5bccb02548a79eec1b62d32ff86fd/4xNomos8kSC.safetensors",
        sha256: "9e158a603ceb1a21de7159cbdf32c402d1d68d03397f3d6d473d0152fc12122c",
        scale: 4,
        kind: UpscaleKind::Sr,
        license: CC_BY_4_0,
    },
    CatalogEntry {
        id: "4x-nomos8k-dat",
        name: "4x Nomos8k DAT",
        description: "Photo DAT - realistic SR (Nomos8k).",
        filename: "4xNomos8kDAT.safetensors",
        url: "https://huggingface.co/Phips/4xNomos8kDAT/resolve/b727ff61e956d7c170b0a00f6c5f86efb75ea190/4xNomos8kDAT.safetensors",
        sha256: "1ddb1be06180daae8d583ef387c1020abed32085a0448bca624f4f4310949868",
        scale: 4,
        kind: UpscaleKind::Sr,
        license: CC_BY_4_0,
    },
    CatalogEntry {
        id: "4x-nomos2-hq-dat2",
        name: "4x Nomos2 HQ DAT2",
        description: "Clean / non-degraded input (Nomos v2).",
        filename: "4xNomos2_hq_dat2.safetensors",
        url: "https://huggingface.co/Phips/4xNomos2_hq_dat2/resolve/b64c1bdf9fc707ff6a6a708b29caf3442dc7d7fc/4xNomos2_hq_dat2.safetensors",
        sha256: "278c78ba9fd333ace4b02b3aeaa0254428baea20a63d3e995e2e4f8a60173f6f",
        scale: 4,
        kind: UpscaleKind::Sr,
        license: CC_BY_4_0,
    },
    CatalogEntry {
        id: "4x-nomos-uni-span",
        name: "4x NomosUni SPAN",
        description: "Fast universal - JPEG + multiscale (NomosUni).",
        filename: "4xNomosUni_span_multijpg.safetensors",
        url: "https://huggingface.co/Phips/4xNomosUni_span_multijpg/resolve/eb7c9845fb088203dcc9b5d94735c2a5f6b6213a/4xNomosUni_span_multijpg.safetensors",
        sha256: "3bedff643a1ba51b12e0174ebca62649a930ae3e7b0868be9706d8659d4d32a2",
        scale: 4,
        kind: UpscaleKind::Sr,
        license: CC_BY_4_0,
    },
    CatalogEntry {
        id: "4x-bhi-dat2-real",
        name: "4x BHI DAT2 Real",
        description: "Photos with blur, noise or JPEG damage (BHI).",
        filename: "4xBHI_dat2_real.safetensors",
        url: "https://huggingface.co/Phips/4xBHI_dat2_real/resolve/a3649540af0897b69ff45bd8b2a5a632749a8e71/4xBHI_dat2_real.safetensors",
        sha256: "1f651fe8e2b7ad978eee0db9c8de89b7bbfd9d2d671ffababb9baf6e2d5b38f6",
        scale: 4,
        kind: UpscaleKind::Sr,
        license: CC_BY_4_0,
    },
    CatalogEntry {
        id: "4x-bhi-realplksr-dysample-real",
        name: "4x BHI RealPLKSR Real",
        description: "Faster BHI for damaged photos (RealPLKSR).",
        filename: "4xBHI_realplksr_dysample_real.safetensors",
        url: "https://huggingface.co/Phips/4xBHI_realplksr_dysample_real/resolve/04267a3c6d487e6ed883e567dedd7f09135e6deb/4xBHI_realplksr_dysample_real.safetensors",
        sha256: "e4cbccc2e3c1890c4f5268f575ad1aee2e224cf3f37e2fc74451eb5bfa6a75c2",
        scale: 4,
        kind: UpscaleKind::Sr,
        license: CC_BY_4_0,
    },
    CatalogEntry {
        id: "4x-clearreality-v1-soft",
        name: "4x ClearReality V1 Soft",
        description: "Small and fast, natural photo detail.",
        filename: "4x-ClearRealityV1_Soft.safetensors",
        url: "https://huggingface.co/Kim2091/ClearRealityV1/resolve/6bfd32e08342ad5d8ae5ac2fd6629a72d525c76e/4x-ClearRealityV1_Soft.safetensors",
        sha256: "e5c1fff3a5ed01f0661f562abe1df43f41dbbf02b98ccacb98d6f31169f898c0",
        scale: 4,
        kind: UpscaleKind::Sr,
        license: APACHE_2_0,
    },
    CatalogEntry {
        id: SEEDVR2_DEFAULT_ID,
        name: "SeedVR2 3B",
        description: seedvr2_description!("Restores soft or damaged detail as it upscales."),
        filename: "seedvr2_3b_int8_convrot.safetensors",
        url: "https://huggingface.co/Comfy-Org/SeedVR2/resolve/a31b4bb015e3c4c5e0f518cfbe071c808e3929ce/diffusion_models/seedvr2_3b_int8_convrot.safetensors",
        sha256: "c3dec8bcc5916843a8a858572970597462e1f2dc598d6dfd818f6cd40f53a157",
        scale: 2,
        kind: UpscaleKind::Seedvr2,
        license: APACHE_2_0,
    },
    CatalogEntry {
        id: "seedvr2-7b",
        name: "SeedVR2 7B",
        description: seedvr2_description!("Stronger restore than 3B; slower and needs more VRAM."),
        filename: "seedvr2_7b_int8_convrot.safetensors",
        url: "https://huggingface.co/Comfy-Org/SeedVR2/resolve/a31b4bb015e3c4c5e0f518cfbe071c808e3929ce/diffusion_models/seedvr2_7b_int8_convrot.safetensors",
        sha256: "5aa0d25fc9d35e449b659d0c9a5dcb22e2a4fa04032101b95a39da42b32c1be6",
        scale: 2,
        kind: UpscaleKind::Seedvr2,
        license: APACHE_2_0,
    },
    CatalogEntry {
        id: "seedvr2-7b-sharp",
        name: "SeedVR2 7B Sharp",
        description: seedvr2_description!("7B tuned for sharper detail; slower and needs more VRAM."),
        filename: "seedvr2_7b_sharp_int8_convrot.safetensors",
        url: "https://huggingface.co/Comfy-Org/SeedVR2/resolve/a31b4bb015e3c4c5e0f518cfbe071c808e3929ce/diffusion_models/seedvr2_7b_sharp_int8_convrot.safetensors",
        sha256: "db48be2f1cc7e36b01a2aa529810f5d9c6a971edd29be225cf1b0eb18d51c366",
        scale: 2,
        kind: UpscaleKind::Seedvr2,
        license: APACHE_2_0,
    },
    CatalogEntry {
        id: "seedvr2-3b-old",
        name: "SeedVR2 3B (earlier)",
        description: seedvr2_description!("The earlier 3B weights: weaker, but smoother and cleaner."),
        filename: "seedvr2_3b_old_int8_convrot.safetensors",
        url: "https://huggingface.co/Comfy-Org/SeedVR2/resolve/a31b4bb015e3c4c5e0f518cfbe071c808e3929ce/diffusion_models/seedvr2_3b_old_int8_convrot.safetensors",
        sha256: "d751bfc73b635b11369970d893cb0ce8532831b20ceedae619be0f1f8aa9fce4",
        scale: 2,
        kind: UpscaleKind::Seedvr2,
        license: APACHE_2_0,
    },
    CatalogEntry {
        id: "supir-v0q",
        name: "SUPIR v0Q",
        description: "Generative restoration - quality (needs SDXL + ~12GB VRAM; experimental in ComfyUI).",
        filename: "SUPIR-v0Q_fp16.safetensors",
        url: "https://huggingface.co/Kijai/SUPIR_pruned/resolve/eaabd8ecd86906f97626a39f3b9fe882d52d697d/SUPIR-v0Q_fp16.safetensors",
        sha256: "3eef33ec7633122ca23b1e5ef167faa048b5a0845768694d5e8070138ac013ce",
        scale: 2,
        kind: UpscaleKind::Supir,
        license: SUPIR_LICENSE,
    },
    CatalogEntry {
        id: "supir-v0f",
        name: "SUPIR v0F",
        description: "Generative restoration - fidelity (needs SDXL + ~12GB VRAM; experimental in ComfyUI).",
        filename: "SUPIR-v0F_fp16.safetensors",
        url: "https://huggingface.co/Kijai/SUPIR_pruned/resolve/eaabd8ecd86906f97626a39f3b9fe882d52d697d/SUPIR-v0F_fp16.safetensors",
        sha256: "a8f1846de1985cf0473fac6d8c0ef17c9498a90d1c19906e944134c5572275d0",
        scale: 2,
        kind: UpscaleKind::Supir,
        license: SUPIR_LICENSE,
    },
];

pub(crate) fn catalog_entry(id: &str) -> Result<&'static CatalogEntry, String> {
    CATALOG
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("Unknown upscale model: {id}"))
}

pub(crate) fn model_subdir(kind: UpscaleKind) -> &'static str {
    match kind {
        UpscaleKind::Sr => "upscale_models",
        UpscaleKind::Supir => "model_patches",
        UpscaleKind::Seedvr2 => "diffusion_models",
    }
}

pub(crate) fn dest_for(app: &AppHandle, entry: &CatalogEntry) -> Result<PathBuf, String> {
    let dir = comfy::models_dir(app)?.join(model_subdir(entry.kind));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(entry.filename))
}

/// `entry`'s file relative to the models folder.
pub(super) fn rel_path(entry: &CatalogEntry) -> PathBuf {
    Path::new(model_subdir(entry.kind)).join(entry.filename)
}

/// Whether `entry`'s weights are installed ([`InstalledModels::file_ready`]).
pub(crate) fn file_ready(installed: &InstalledModels, entry: &CatalogEntry) -> bool {
    installed.file_ready(&rel_path(entry), entry.url)
}

/// Whether the file models of `kind` run with is installed (true for a plain SR model).
pub(crate) fn companion_ready(installed: &InstalledModels, kind: UpscaleKind) -> bool {
    companion(kind).is_none_or(|c| installed.file_ready(&c.rel_path(), c.url))
}

/// Each catalog entry as a pack, for the uninstall protect set. A SUPIR or SeedVR2 entry
/// also needs its companion file, so while one is installed, uninstalling another pack that
/// lists the same file (the other SeedVR2 models, or the `sdxl-base` Blueprint for SUPIR's
/// checkpoint) keeps it.
pub(crate) fn pack_files() -> Vec<PackFiles> {
    CATALOG
        .iter()
        .map(|e| {
            let mut files = vec![KnownFile {
                rel: rel_path(e),
                url: e.url.into(),
            }];
            files.extend(companion(e.kind).map(Companion::known_file));
            PackFiles {
                pack: PackRef::Upscale(e.id),
                files,
            }
        })
        .collect()
}

/// Every catalog file plus each companion file once, for the install ledger's back-fill.
pub(crate) fn download_files() -> Vec<KnownFile> {
    CATALOG
        .iter()
        .map(|e| KnownFile {
            rel: rel_path(e),
            url: e.url.into(),
        })
        .chain([SUPIR_SDXL.known_file(), SEEDVR2_VAE.known_file()])
        .collect()
}

/// The model Refine starts on: SeedVR2 3B where the NVIDIA card runs its int8 weights
/// (`int8_runs`), the plain [`DEFAULT_UPSCALE_ID`] on AMD, Intel, CPU or an older card.
pub(crate) fn machine_default_id(int8_runs: bool) -> &'static str {
    if int8_runs {
        SEEDVR2_DEFAULT_ID
    } else {
        DEFAULT_UPSCALE_ID
    }
}

/// The catalog as Refine lists it, given the ledger and this machine's default model.
fn catalog_infos(installed: &InstalledModels, default_id: &str) -> Vec<UpscaleModelInfo> {
    CATALOG
        .iter()
        .map(|e| UpscaleModelInfo {
            id: e.id.into(),
            name: e.name.into(),
            description: e.description.into(),
            filename: e.filename.into(),
            url: e.url.into(),
            scale: e.scale,
            kind: e.kind,
            license: e.license.to_license(),
            ready: file_ready(installed, e) && companion_ready(installed, e.kind),
            is_default: e.id == default_id,
        })
        .collect()
}

/// The upscale catalog with what is installed and this machine's default model.
pub fn list_upscalers(app: &AppHandle) -> Result<Vec<UpscaleModelInfo>, String> {
    let installed = InstalledModels::load(app)?;
    let int8_runs = crate::gpu::runs_int8_weights(&crate::gpu::detect_gpus());
    Ok(catalog_infos(&installed, machine_default_id(int8_runs)))
}

/// Display name of catalog model `id` (empty means [`DEFAULT_UPSCALE_ID`]), or `None` for an
/// id the catalog doesn't know.
pub fn model_name(id: &str) -> Option<&'static str> {
    let id = if id.is_empty() {
        DEFAULT_UPSCALE_ID
    } else {
        id
    };
    catalog_entry(id).ok().map(|e| e.name)
}

/// True when catalog model `id` refines the image itself (SUPIR, SeedVR2), so Ultimate SD
/// Upscale never runs after it. A plain SR model or an unknown id doesn't.
pub fn model_refines_itself(id: &str) -> bool {
    catalog_entry(id).is_ok_and(|e| e.kind != UpscaleKind::Sr)
}

/// HTTP files for Download Manager progress (label, url, dest, the SHA-256 it must match).
/// A SUPIR or SeedVR2 model downloads its companion file first.
pub fn http_files(
    app: &AppHandle,
    id: &str,
) -> Result<Vec<(String, String, PathBuf, &'static str)>, String> {
    let entry = catalog_entry(id)?;
    let mut files = Vec::new();
    if let Some(c) = companion(entry.kind) {
        let dest = comfy::models_dir(app)?.join(c.rel_path());
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        files.push((c.filename.into(), c.url.into(), dest, c.sha256));
    }
    let dest = dest_for(app, entry)?;
    files.push((entry.filename.into(), entry.url.into(), dest, entry.sha256));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::ModelAsset;
    use crate::user_packs::tests::temp_root;

    #[test]
    fn every_catalog_file_pins_a_sha256() {
        let mut seen = std::collections::HashSet::new();
        for entry in CATALOG {
            assert!(
                crate::download::is_sha256_hex(entry.sha256),
                "{} has no valid sha256",
                entry.id
            );
            assert!(seen.insert(entry.sha256), "{} reuses a hash", entry.id);
        }
        for c in [SUPIR_SDXL, SEEDVR2_VAE] {
            assert!(crate::download::is_sha256_hex(c.sha256), "{}", c.label);
            assert!(seen.insert(c.sha256), "{} reuses a hash", c.label);
        }
    }

    #[test]
    fn every_hugging_face_file_names_a_commit() {
        // Each hash is for the file at one commit; a branch link could serve other bytes.
        let urls = CATALOG
            .iter()
            .map(|e| e.url)
            .chain([SUPIR_SDXL.url, SEEDVR2_VAE.url]);
        for url in urls.filter(|u| {
            crate::providers::detect(u) == Some(crate::providers::ProviderKind::HuggingFace)
        }) {
            assert!(crate::providers::hf_link_names_commit(url), "{url}");
        }
    }

    #[test]
    fn every_download_link_ends_in_its_file_name() {
        for e in CATALOG {
            assert!(e.url.ends_with(&format!("/{}", e.filename)), "{}", e.id);
        }
        for c in [SUPIR_SDXL, SEEDVR2_VAE] {
            assert!(c.url.ends_with(&format!("/{}", c.filename)), "{}", c.label);
        }
    }

    #[test]
    fn every_model_states_its_license_and_non_commercial_ones_say_so() {
        for e in CATALOG {
            crate::catalog_license::check_license(&e.license.to_license())
                .unwrap_or_else(|err| panic!("{}: {err}", e.id));
            // The license is its own field now: no description repeats it.
            for word in ["Apache", "CC BY", "BSD", "commercial"] {
                assert!(!e.description.contains(word), "{}: {}", e.id, e.description);
            }
            let nc = e.id == "4x-ultrasharp" || e.kind == UpscaleKind::Supir;
            assert_eq!(
                e.license.commercial_use == CommercialUse::No,
                nc,
                "{}",
                e.id
            );
        }
        let ultrasharp = catalog_entry("4x-ultrasharp").unwrap();
        assert_eq!(ultrasharp.license.name, "CC BY-NC-SA 4.0");
        assert!(ultrasharp
            .url
            .starts_with("https://huggingface.co/Kim2091/UltraSharp/resolve/"));
        for e in CATALOG.iter().filter(|e| e.kind == UpscaleKind::Seedvr2) {
            assert_eq!(e.license, APACHE_2_0, "{}", e.id);
        }
        // The screens get the same license.
        let installed = InstalledModels::empty(Path::new("C:/nowhere"));
        let infos = catalog_infos(&installed, DEFAULT_UPSCALE_ID);
        let supir = infos.iter().find(|m| m.id == "supir-v0q").unwrap();
        assert_eq!(supir.license, SUPIR_LICENSE.to_license());
        assert_eq!(supir.license.commercial_use, CommercialUse::No);
    }

    #[test]
    fn seedvr2_offers_3b_7b_and_7b_sharp_and_says_what_it_needs() {
        let seedvr2: Vec<&str> = CATALOG
            .iter()
            .filter(|e| e.kind == UpscaleKind::Seedvr2)
            .map(|e| e.id)
            .collect();
        for id in ["seedvr2-3b", "seedvr2-7b", "seedvr2-7b-sharp"] {
            assert!(seedvr2.contains(&id), "{id}");
        }
        for e in CATALOG.iter().filter(|e| e.kind == UpscaleKind::Seedvr2) {
            assert!(e.description.ends_with(seedvr2_needs!()), "{}", e.id);
            assert!(e
                .url
                .starts_with("https://huggingface.co/Comfy-Org/SeedVR2/resolve/"));
            assert_eq!(rel_path(e), Path::new("diffusion_models").join(e.filename));
        }
        assert_eq!(
            companion(UpscaleKind::Seedvr2).unwrap().rel_path(),
            Path::new("vae").join(SEEDVR2_VAE_FILENAME)
        );
    }

    #[test]
    fn the_default_is_seedvr2_only_where_its_int8_weights_run() {
        assert_eq!(machine_default_id(true), "seedvr2-3b");
        assert_eq!(machine_default_id(false), DEFAULT_UPSCALE_ID);
        assert_eq!(
            catalog_entry(DEFAULT_UPSCALE_ID).unwrap().kind,
            UpscaleKind::Sr
        );

        let root = temp_root("upscale-default");
        let installed = InstalledModels::empty(&root);
        for int8 in [true, false] {
            let infos = catalog_infos(&installed, machine_default_id(int8));
            let defaults: Vec<&str> = infos
                .iter()
                .filter(|m| m.is_default)
                .map(|m| m.id.as_str())
                .collect();
            assert_eq!(defaults, vec![machine_default_id(int8)]);
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_seedvr2_model_is_ready_only_with_its_vae() {
        let root = temp_root("upscale-seedvr2-ready");
        let entry = catalog_entry("seedvr2-3b").unwrap();
        let record = |rels: &[PathBuf]| {
            let rows = rels.iter().map(|rel| {
                let dest = root.join(rel);
                fs::create_dir_all(dest.parent().unwrap()).unwrap();
                fs::write(&dest, b"weights").unwrap();
                ModelAsset {
                    rel_path: crate::db::asset_key(rel.to_str().unwrap()).unwrap(),
                    url: "u".into(),
                    size: 7,
                    sha256: None,
                    completed_at: 1,
                }
            });
            InstalledModels::new(root.clone(), rows.collect::<Vec<_>>())
        };
        let ready = |installed: &InstalledModels| {
            catalog_infos(installed, DEFAULT_UPSCALE_ID)
                .into_iter()
                .find(|m| m.id == entry.id)
                .unwrap()
                .ready
        };
        assert!(!ready(&record(&[rel_path(entry)])), "no VAE yet");
        assert!(ready(&record(&[rel_path(entry), SEEDVR2_VAE.rel_path()])));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_official_blueprint_sharing_a_companion_file_uses_its_source() {
        // One file on disk, so one source and one hash for both catalogs.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/blueprints");
        let mut manifests = 0;
        for dir in fs::read_dir(&root).unwrap() {
            let path = dir.unwrap().path().join("manifest.json");
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            manifests += 1;
            let manifest: serde_json::Value = serde_json::from_str(&raw).unwrap();
            for m in manifest["models"].as_array().into_iter().flatten() {
                for c in [SUPIR_SDXL, SEEDVR2_VAE] {
                    let same_file = m["path"] == c.subdir && m["filename"] == c.filename;
                    let same_url = m["url"] == c.url;
                    if same_file || same_url {
                        let at = path.display();
                        assert!(
                            same_file && same_url,
                            "{at}: the {} file and URL go together",
                            c.label
                        );
                        assert_eq!(m["sha256"], c.sha256, "{at}");
                    }
                }
            }
        }
        assert!(
            manifests > 10,
            "read the Official Blueprints from {}",
            root.display()
        );
    }

    #[test]
    fn supir_shares_the_realvisxl_checkpoint_with_sdxl_base() {
        // Core SUPIR runs on any SDXL checkpoint, so it uses the one `sdxl-base` ships:
        // one download for both.
        let raw = include_str!("../../../content/blueprints/sdxl-base/manifest.json");
        let manifest: serde_json::Value = serde_json::from_str(raw).unwrap();
        let checkpoint = manifest["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["role"] == "checkpoint")
            .unwrap();
        assert_eq!(checkpoint["filename"], SUPIR_SDXL_FILENAME);
        assert_eq!(checkpoint["path"], "checkpoints");
        assert_eq!(checkpoint["url"], SUPIR_SDXL_URL);
        assert_eq!(checkpoint["sha256"], SUPIR_SDXL_SHA256);

        // Each SUPIR entry installs (and protects) that file; each SeedVR2 entry its VAE.
        for pack in pack_files() {
            let PackRef::Upscale(id) = pack.pack else {
                continue;
            };
            let kind = catalog_entry(id).unwrap().kind;
            let has = |c: &Companion| {
                pack.files
                    .iter()
                    .any(|f| f.rel == c.rel_path() && f.url == c.url)
            };
            assert_eq!(has(&SUPIR_SDXL), kind == UpscaleKind::Supir, "{id}");
            assert_eq!(has(&SEEDVR2_VAE), kind == UpscaleKind::Seedvr2, "{id}");
        }
    }

    #[test]
    fn every_catalog_file_has_a_ledger_key() {
        let files = download_files();
        assert_eq!(
            files.len(),
            CATALOG.len() + 2,
            "catalog plus two companions"
        );
        for file in &files {
            let key = crate::db::asset_key(file.rel.to_str().unwrap()).unwrap();
            assert!(
                [
                    "upscale_models/",
                    "model_patches/",
                    "diffusion_models/",
                    "checkpoints/",
                    "vae/"
                ]
                .iter()
                .any(|dir| key.starts_with(dir)),
                "{key}"
            );
            assert!(!file.url.is_empty(), "{key}");
        }
    }

    #[test]
    fn only_supir_and_seedvr2_refine_by_themselves() {
        assert!(model_refines_itself("supir-v0q"));
        assert!(model_refines_itself("seedvr2-7b"));
        assert!(!model_refines_itself("4x-ultrasharp"));
        assert!(!model_refines_itself("gone"));
    }
}
