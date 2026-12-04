use crate::comfy;
use crate::model_assets::{InstalledModels, KnownFile};
use crate::model_uninstall::{PackFiles, PackRef};
use crate::upscale::types::{
    UpscaleKind, UpscaleModelInfo, DEFAULT_UPSCALE_ID, SUPIR_SDXL_FILENAME, SUPIR_SDXL_SHA256,
    SUPIR_SDXL_URL,
};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

#[derive(Debug, Clone, Copy)]
pub(crate) struct CatalogEntry {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    pub(crate) description: &'static str,
    pub(crate) filename: &'static str,
    /// Download link. A Hugging Face link names the commit `sha256` was read from, not a
    /// branch (`bun scripts/pin-hashes.mjs <url>` prints both for a `resolve/main` link).
    pub(crate) url: &'static str,
    /// SHA-256 the download must match (`bun scripts/pin-hashes.mjs <url>`).
    pub(crate) sha256: &'static str,
    pub(crate) scale: u32,
    pub(crate) kind: UpscaleKind,
}

pub(crate) const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        id: "4x-ultrasharp",
        name: "4x UltraSharp",
        description: "Crisp edges - default for AI-generated art",
        filename: "4x-UltraSharp.pth",
        url: "https://huggingface.co/Shandypur/ESRGAN-4x-UltraSharp/resolve/774d12ae1d03b7cf11e3fa75316a22ebcec994f9/4x-UltraSharp.pth",
        sha256: "a5812231fc936b42af08a5edba784195495d303d5b3248c24489ef0c4021fe01",
        scale: 4,
        kind: UpscaleKind::Sr,
    },
    CatalogEntry {
        id: "realesrgan-x4plus",
        name: "RealESRGAN x4plus",
        description: "General / photo-like 4× upscale",
        filename: "RealESRGAN_x4plus.pth",
        url: "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.1.0/RealESRGAN_x4plus.pth",
        sha256: "4fa0d38905f75ac06eb49a7951b426670021be3018265fd191d2125df9d682f1",
        scale: 4,
        kind: UpscaleKind::Sr,
    },
    CatalogEntry {
        id: "realesrgan-x2plus",
        name: "RealESRGAN x2plus",
        description: "Modest 2× enlarge",
        filename: "RealESRGAN_x2plus.pth",
        url: "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.1/RealESRGAN_x2plus.pth",
        sha256: "49fafd45f8fd7aa8d31ab2a22d14d91b536c34494a5cfe31eb5d89c2fa266abb",
        scale: 2,
        kind: UpscaleKind::Sr,
    },
    CatalogEntry {
        id: "4x-nomos8k-sc",
        name: "4x Nomos8k SC",
        description: "Photo ESRGAN - JPEG / light blur (Nomos8k)",
        filename: "4xNomos8kSC.safetensors",
        url: "https://huggingface.co/Phips/4xNomos8kSC/resolve/623bdf3d1ec5bccb02548a79eec1b62d32ff86fd/4xNomos8kSC.safetensors",
        sha256: "9e158a603ceb1a21de7159cbdf32c402d1d68d03397f3d6d473d0152fc12122c",
        scale: 4,
        kind: UpscaleKind::Sr,
    },
    CatalogEntry {
        id: "4x-nomos8k-dat",
        name: "4x Nomos8k DAT",
        description: "Photo DAT - realistic SR (Nomos8k)",
        filename: "4xNomos8kDAT.safetensors",
        url: "https://huggingface.co/Phips/4xNomos8kDAT/resolve/b727ff61e956d7c170b0a00f6c5f86efb75ea190/4xNomos8kDAT.safetensors",
        sha256: "1ddb1be06180daae8d583ef387c1020abed32085a0448bca624f4f4310949868",
        scale: 4,
        kind: UpscaleKind::Sr,
    },
    CatalogEntry {
        id: "4x-nomos2-hq-dat2",
        name: "4x Nomos2 HQ DAT2",
        description: "Clean / non-degraded input (Nomos v2)",
        filename: "4xNomos2_hq_dat2.safetensors",
        url: "https://huggingface.co/Phips/4xNomos2_hq_dat2/resolve/b64c1bdf9fc707ff6a6a708b29caf3442dc7d7fc/4xNomos2_hq_dat2.safetensors",
        sha256: "278c78ba9fd333ace4b02b3aeaa0254428baea20a63d3e995e2e4f8a60173f6f",
        scale: 4,
        kind: UpscaleKind::Sr,
    },
    CatalogEntry {
        id: "4x-nomos-uni-span",
        name: "4x NomosUni SPAN",
        description: "Fast universal - JPEG + multiscale (NomosUni)",
        filename: "4xNomosUni_span_multijpg.safetensors",
        url: "https://huggingface.co/Phips/4xNomosUni_span_multijpg/resolve/eb7c9845fb088203dcc9b5d94735c2a5f6b6213a/4xNomosUni_span_multijpg.safetensors",
        sha256: "3bedff643a1ba51b12e0174ebca62649a930ae3e7b0868be9706d8659d4d32a2",
        scale: 4,
        kind: UpscaleKind::Sr,
    },
    CatalogEntry {
        id: "supir-v0q",
        name: "SUPIR v0Q",
        description: "Generative restoration - quality (needs SDXL + ~12GB VRAM; non-commercial)",
        filename: "SUPIR-v0Q_fp16.safetensors",
        url: "https://huggingface.co/Kijai/SUPIR_pruned/resolve/eaabd8ecd86906f97626a39f3b9fe882d52d697d/SUPIR-v0Q_fp16.safetensors",
        sha256: "3eef33ec7633122ca23b1e5ef167faa048b5a0845768694d5e8070138ac013ce",
        scale: 2,
        kind: UpscaleKind::Supir,
    },
    CatalogEntry {
        id: "supir-v0f",
        name: "SUPIR v0F",
        description: "Generative restoration - fidelity (needs SDXL + ~12GB VRAM; non-commercial)",
        filename: "SUPIR-v0F_fp16.safetensors",
        url: "https://huggingface.co/Kijai/SUPIR_pruned/resolve/eaabd8ecd86906f97626a39f3b9fe882d52d697d/SUPIR-v0F_fp16.safetensors",
        sha256: "a8f1846de1985cf0473fac6d8c0ef17c9498a90d1c19906e944134c5572275d0",
        scale: 2,
        kind: UpscaleKind::Supir,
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
        UpscaleKind::Supir => "checkpoints",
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

/// The SUPIR companion SDXL checkpoint, relative to the models folder.
pub(super) fn sdxl_rel_path() -> PathBuf {
    Path::new("checkpoints").join(SUPIR_SDXL_FILENAME)
}

/// Whether `entry`'s weights are installed ([`InstalledModels::file_ready`]).
pub(crate) fn file_ready(installed: &InstalledModels, entry: &CatalogEntry) -> bool {
    installed.file_ready(&rel_path(entry), entry.url)
}

/// Whether the SUPIR companion SDXL checkpoint is installed.
pub(crate) fn sdxl_ready(installed: &InstalledModels) -> bool {
    installed.file_ready(&sdxl_rel_path(), SUPIR_SDXL_URL)
}

/// Each catalog entry as a pack, for the uninstall protect set. A SUPIR entry also needs
/// the SDXL checkpoint, so while SUPIR is installed, uninstalling an SDXL Blueprint that
/// lists the same checkpoint keeps it.
pub(crate) fn pack_files() -> Vec<PackFiles> {
    CATALOG
        .iter()
        .map(|e| {
            let mut files = vec![KnownFile {
                rel: rel_path(e),
                url: e.url.into(),
            }];
            if e.kind == UpscaleKind::Supir {
                files.push(KnownFile {
                    rel: sdxl_rel_path(),
                    url: SUPIR_SDXL_URL.into(),
                });
            }
            PackFiles {
                pack: PackRef::Upscale(e.id),
                files,
            }
        })
        .collect()
}

/// Every catalog file plus the SUPIR companion SDXL, for the install ledger's back-fill.
pub(crate) fn download_files() -> Vec<KnownFile> {
    CATALOG
        .iter()
        .map(|e| KnownFile {
            rel: rel_path(e),
            url: e.url.into(),
        })
        .chain(std::iter::once(KnownFile {
            rel: sdxl_rel_path(),
            url: SUPIR_SDXL_URL.into(),
        }))
        .collect()
}

pub fn list_upscalers(app: &AppHandle) -> Result<Vec<UpscaleModelInfo>, String> {
    let installed = InstalledModels::load(app)?;
    Ok(CATALOG
        .iter()
        .map(|e| {
            let mut ready = file_ready(&installed, e);
            if e.kind == UpscaleKind::Supir {
                ready = ready && sdxl_ready(&installed) && super::nodes::supir_ready(app);
            }
            UpscaleModelInfo {
                id: e.id.into(),
                name: e.name.into(),
                description: e.description.into(),
                filename: e.filename.into(),
                url: e.url.into(),
                scale: e.scale,
                kind: e.kind,
                ready,
            }
        })
        .collect())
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

/// True when catalog model `id` runs on (and so installs with) the SUPIR custom node: SUPIR
/// weights do; a plain SR model or an unknown id doesn't.
pub fn model_needs_supir(id: &str) -> bool {
    catalog_entry(id).is_ok_and(|e| e.kind == UpscaleKind::Supir)
}

/// HTTP files for Download Manager progress (label, url, dest, the SHA-256 it must match).
/// SUPIR includes the companion SDXL checkpoint first.
pub fn http_files(
    app: &AppHandle,
    id: &str,
) -> Result<Vec<(String, String, PathBuf, &'static str)>, String> {
    let entry = catalog_entry(id)?;
    let mut files = Vec::new();
    if entry.kind == UpscaleKind::Supir {
        files.push((
            SUPIR_SDXL_FILENAME.into(),
            SUPIR_SDXL_URL.into(),
            comfy::models_dir(app)?.join(sdxl_rel_path()),
            SUPIR_SDXL_SHA256,
        ));
    }
    let dest = dest_for(app, entry)?;
    files.push((entry.filename.into(), entry.url.into(), dest, entry.sha256));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(crate::download::is_sha256_hex(SUPIR_SDXL_SHA256));
    }

    #[test]
    fn every_hugging_face_file_names_a_commit() {
        // Each hash is for the file at one commit; a branch link could serve other bytes.
        let urls = CATALOG.iter().map(|e| e.url).chain([SUPIR_SDXL_URL]);
        for url in urls.filter(|u| {
            crate::providers::detect(u) == Some(crate::providers::ProviderKind::HuggingFace)
        }) {
            assert!(crate::providers::hf_link_names_commit(url), "{url}");
        }
    }

    #[test]
    fn an_official_blueprint_sharing_the_supir_sdxl_uses_its_source() {
        // One file on disk, so one source and one hash for both catalogs. `sdxl-base`
        // ships RealVisXL V5.0, so today no Official Blueprint lists SUPIR's checkpoint;
        // one that does later must download the same bytes to the same place.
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
                let same_file = m["path"] == "checkpoints" && m["filename"] == SUPIR_SDXL_FILENAME;
                let same_url = m["url"] == SUPIR_SDXL_URL;
                if same_file || same_url {
                    let at = path.display();
                    assert!(
                        same_file && same_url,
                        "{at}: SUPIR's SDXL file and URL go together"
                    );
                    assert_eq!(m["sha256"], SUPIR_SDXL_SHA256, "{at}");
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
    fn supir_still_downloads_plain_sdxl_base_not_the_sdxl_blueprint() {
        // `sdxl-base` moved to RealVisXL V5.0; SUPIR keeps its own pinned SDXL 1.0 Base.
        let raw = include_str!("../../../content/blueprints/sdxl-base/manifest.json");
        let manifest: serde_json::Value = serde_json::from_str(raw).unwrap();
        let models = manifest["models"].as_array().unwrap();
        assert!(models.iter().all(|m| m["filename"] != SUPIR_SDXL_FILENAME));
        assert!(SUPIR_SDXL_URL.starts_with(
            "https://huggingface.co/stabilityai/stable-diffusion-xl-base-1.0/resolve/"
        ));
        assert!(SUPIR_SDXL_URL.ends_with(&format!("/{SUPIR_SDXL_FILENAME}")));
        // Each SUPIR entry still installs (and protects) that file.
        let supir_ids: Vec<&str> = CATALOG
            .iter()
            .filter(|e| e.kind == UpscaleKind::Supir)
            .map(|e| e.id)
            .collect();
        assert!(!supir_ids.is_empty(), "the catalog has a SUPIR entry");
        for pack in pack_files() {
            let PackRef::Upscale(id) = pack.pack else {
                continue;
            };
            let has_sdxl = pack
                .files
                .iter()
                .any(|f| f.rel == sdxl_rel_path() && f.url == SUPIR_SDXL_URL);
            assert_eq!(has_sdxl, supir_ids.contains(&id), "{id}");
        }
    }

    #[test]
    fn every_catalog_file_has_a_ledger_key() {
        let files = download_files();
        assert_eq!(
            files.len(),
            CATALOG.len() + 1,
            "catalog plus the SUPIR SDXL"
        );
        for file in &files {
            let key = crate::db::asset_key(file.rel.to_str().unwrap()).unwrap();
            assert!(
                key.starts_with("upscale_models/") || key.starts_with("checkpoints/"),
                "{key}"
            );
            assert!(!file.url.is_empty(), "{key}");
        }
    }
}
