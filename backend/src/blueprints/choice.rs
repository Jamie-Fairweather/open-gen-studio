//! Which file a Blueprint model uses on this machine, when its Official manifest offers
//! smaller copies (`models[].alternatives`: int8, nvfp4, fp8 / fp4 "mixed" encoders).
//!
//! The standard file (bf16 / fp8) runs everywhere and stays the fallback. A smaller copy is
//! picked only where the GPU ComfyUI runs on handles it well ([`FileNeeds`]), and only while
//! Settings allows it ([`SettingKey::SmallerModelFiles`]). A file already installed for the
//! slot wins over downloading another one, so an update that adds alternatives never makes
//! an installed Blueprint download its models again.

use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::db::{Db, SettingKey};
use crate::gpu::{self, GpuInfo, GpuVendor, SETTING_GPU_VENDOR};
use crate::model_assets::InstalledModels;

use super::install::model_is_ready;
use super::types::{FileNeeds, ManifestFile, ModelAlternative, ModelEntry};

/// True when saving `key` can change which files Blueprints pick, so their list must be
/// read again.
pub(crate) fn file_choice_depends_on(key: SettingKey) -> bool {
    matches!(key, SettingKey::SmallerModelFiles | SettingKey::GpuVendor)
}

/// True unless Settings turned off smaller model files (no row reads as on).
fn smaller_files_enabled(db: &Db) -> bool {
    db.get_setting(SettingKey::SmallerModelFiles.as_str())
        .ok()
        .flatten()
        .is_none_or(|v| v.trim() != "0")
}

/// The fastest file tier this machine may use: [`tier_for`] the detected GPUs and the
/// vendor saved in Settings, or [`FileNeeds::Any`] when Settings turned smaller files off.
/// GPU detection runs once per launch, so this costs a settings read after the first call.
pub(crate) fn machine_tier(app: &AppHandle) -> FileNeeds {
    let (enabled, saved_vendor) = app
        .try_state::<AppState>()
        .and_then(|state| {
            let db = state.db.lock().ok()?;
            let vendor = db
                .get_setting(SETTING_GPU_VENDOR)
                .ok()
                .flatten()
                .as_deref()
                .and_then(GpuVendor::parse);
            Some((smaller_files_enabled(&db), vendor))
        })
        .unwrap_or((true, None));
    if !enabled {
        return FileNeeds::Any;
    }
    tier_for(&gpu::detect_gpus(), saved_vendor)
}

/// Point each of `manifests` at the files this machine uses ([`choose_files`] at
/// [`machine_tier`]), `installed` telling which files are installed (`None`: none). Reads
/// the settings and the GPU only when some manifest offers alternatives.
pub(crate) fn choose_for_machine<'a>(
    app: &AppHandle,
    manifests: impl IntoIterator<Item = &'a mut ManifestFile>,
    installed: Option<&InstalledModels>,
) {
    let mut tier = None;
    for manifest in manifests {
        if manifest.models.iter().all(|m| m.alternatives.is_empty()) {
            continue;
        }
        let tier = *tier.get_or_insert_with(|| machine_tier(app));
        choose_files(manifest, tier, |m| {
            installed.is_some_and(|installed| model_is_ready(m, installed))
        });
    }
}

/// The fastest file tier the GPU ComfyUI runs on handles well: the vendor saved in Settings
/// (`saved_vendor`) when there is one, else the one detection picked.
pub(crate) fn tier_for(gpu: &GpuInfo, saved_vendor: Option<GpuVendor>) -> FileNeeds {
    let mut gpu = gpu.clone();
    if saved_vendor.is_some() {
        gpu.vendor = saved_vendor;
    }
    if gpu::runs_fp4_weights(&gpu) {
        FileNeeds::NvidiaRtx50
    } else if gpu::runs_int8_weights(&gpu) {
        FileNeeds::NvidiaRtx20
    } else {
        FileNeeds::Any
    }
}

/// Point every model of `manifest` that has alternatives at the file to use on a machine of
/// `tier`, `is_ready` telling which files are installed. Call it once, on a manifest just
/// read from disk.
///
/// Candidates are the standard file and each alternative `tier` runs, most demanding first
/// (the smallest, fastest file), the standard file last. The first one installed wins;
/// with none installed, the first one is downloaded. The files not picked stay in
/// `alternatives` (the standard one as [`FileNeeds::Any`]), so Uninstall still finds a file
/// an earlier pick downloaded.
pub(crate) fn choose_files(
    manifest: &mut ManifestFile,
    tier: FileNeeds,
    is_ready: impl Fn(&ModelEntry) -> bool,
) {
    for model in &mut manifest.models {
        if model.alternatives.is_empty() {
            continue;
        }
        let mut files: Vec<ModelAlternative> = Vec::with_capacity(model.alternatives.len() + 1);
        files.push(ModelAlternative {
            filename: model.filename.clone(),
            url: model.url.clone(),
            sha256: model.sha256.clone(),
            needs: FileNeeds::Any,
        });
        files.append(&mut model.alternatives);
        let mut candidates: Vec<usize> = (0..files.len())
            .filter(|&i| files[i].needs <= tier)
            .collect();
        // Stable: among files of one tier, the manifest's order stands.
        candidates.sort_by(|&a, &b| files[b].needs.cmp(&files[a].needs));
        let pick = candidates
            .iter()
            .copied()
            .find(|&i| is_ready(&model.with_file(&files[i])))
            .or_else(|| candidates.first().copied())
            .unwrap_or(0);
        let chosen = files.remove(pick);
        model.filename = chosen.filename;
        model.url = chosen.url;
        model.sha256 = chosen.sha256;
        model.alternatives = files;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::GpuAdapter;
    use serde_json::json;
    use std::collections::HashSet;

    /// A Z-Image Turbo-like manifest: a bf16 model with int8 and nvfp4 copies, the shared
    /// Qwen 3 4B encoder with fp8 / fp4 "mixed" copies, and a VAE with none.
    fn z_image() -> ManifestFile {
        serde_json::from_value(json!({
            "id": "z-image-turbo",
            "name": "Z-Image Turbo",
            "runtime": "comfyui",
            "minimumVramGb": 8,
            "arch": "z-image",
            "models": [
                {
                    "role": "unet",
                    "filename": "z_image_turbo_bf16.safetensors",
                    "path": "diffusion_models",
                    "url": "https://example.com/bf16",
                    "alternatives": [
                        {
                            "filename": "z_image_turbo_int8_convrot.safetensors",
                            "url": "https://example.com/int8",
                            "needs": "nvidiaRtx20"
                        },
                        {
                            "filename": "z_image_turbo_nvfp4.safetensors",
                            "url": "https://example.com/nvfp4",
                            "needs": "nvidiaRtx50"
                        }
                    ]
                },
                {
                    "role": "text_encoder",
                    "filename": "qwen_3_4b.safetensors",
                    "path": "text_encoders",
                    "url": "https://example.com/qwen",
                    "alternatives": [
                        {
                            "filename": "qwen_3_4b_fp8_mixed.safetensors",
                            "url": "https://example.com/qwen-fp8",
                            "needs": "nvidiaRtx20"
                        },
                        {
                            "filename": "qwen_3_4b_fp4_mixed.safetensors",
                            "url": "https://example.com/qwen-fp4",
                            "needs": "nvidiaRtx50"
                        }
                    ]
                },
                {
                    "role": "vae",
                    "filename": "ae.safetensors",
                    "path": "vae",
                    "url": "https://example.com/ae"
                }
            ]
        }))
        .unwrap()
    }

    fn files(manifest: &ManifestFile) -> Vec<&str> {
        manifest
            .models
            .iter()
            .map(|m| m.filename.as_str())
            .collect()
    }

    /// `z_image()` as a machine of `tier` with `installed` files would use it.
    fn chosen(tier: FileNeeds, installed: &[&str]) -> ManifestFile {
        let installed: HashSet<&str> = installed.iter().copied().collect();
        let mut manifest = z_image();
        choose_files(&mut manifest, tier, |m: &ModelEntry| {
            installed.contains(m.filename.as_str())
        });
        manifest
    }

    #[test]
    fn amd_intel_and_the_cpu_keep_the_standard_files() {
        assert_eq!(
            files(&chosen(FileNeeds::Any, &[])),
            [
                "z_image_turbo_bf16.safetensors",
                "qwen_3_4b.safetensors",
                "ae.safetensors"
            ]
        );
        // An int8 file left from an NVIDIA card is never wired in on another vendor.
        assert_eq!(
            files(&chosen(
                FileNeeds::Any,
                &["z_image_turbo_int8_convrot.safetensors"]
            ))[0],
            "z_image_turbo_bf16.safetensors"
        );
    }

    #[test]
    fn rtx_20_to_40_cards_get_int8_and_the_fp8_encoder() {
        assert_eq!(
            files(&chosen(FileNeeds::NvidiaRtx20, &[])),
            [
                "z_image_turbo_int8_convrot.safetensors",
                "qwen_3_4b_fp8_mixed.safetensors",
                "ae.safetensors"
            ]
        );
    }

    #[test]
    fn rtx_50_cards_get_nvfp4_and_the_fp4_encoder() {
        assert_eq!(
            files(&chosen(FileNeeds::NvidiaRtx50, &[])),
            [
                "z_image_turbo_nvfp4.safetensors",
                "qwen_3_4b_fp4_mixed.safetensors",
                "ae.safetensors"
            ]
        );
    }

    #[test]
    fn an_installed_file_wins_over_downloading_a_smaller_one() {
        // Installed before the update (or by Flux.2 klein, which shares the encoder): keep
        // using it instead of downloading 12 GB again.
        let manifest = chosen(
            FileNeeds::NvidiaRtx20,
            &["z_image_turbo_bf16.safetensors", "qwen_3_4b.safetensors"],
        );
        assert_eq!(
            files(&manifest)[..2],
            ["z_image_turbo_bf16.safetensors", "qwen_3_4b.safetensors"]
        );
        // On an RTX 50, an installed int8 file beats the standard one and a new download.
        let manifest = chosen(
            FileNeeds::NvidiaRtx50,
            &[
                "z_image_turbo_bf16.safetensors",
                "z_image_turbo_int8_convrot.safetensors",
            ],
        );
        assert_eq!(
            files(&manifest)[0],
            "z_image_turbo_int8_convrot.safetensors"
        );
    }

    #[test]
    fn the_files_not_picked_stay_listed_for_uninstall() {
        let manifest = chosen(FileNeeds::NvidiaRtx20, &[]);
        let unet = &manifest.models[0];
        assert_eq!(unet.url, "https://example.com/int8");
        assert_eq!(unet.path, "diffusion_models");
        assert_eq!(unet.role, "unet");
        let every: Vec<String> = unet.every_file().map(|m| m.filename).collect();
        assert_eq!(
            every,
            [
                "z_image_turbo_int8_convrot.safetensors",
                "z_image_turbo_bf16.safetensors",
                "z_image_turbo_nvfp4.safetensors"
            ]
        );
        let standard = &unet.alternatives[0];
        assert_eq!(standard.needs, FileNeeds::Any);
        assert_eq!(standard.url, "https://example.com/bf16");
    }

    #[test]
    fn a_model_without_alternatives_is_left_alone() {
        let manifest = chosen(FileNeeds::NvidiaRtx50, &[]);
        let vae = &manifest.models[2];
        assert_eq!(vae.filename, "ae.safetensors");
        assert!(vae.alternatives.is_empty());
    }

    fn gpu(vendor: GpuVendor, cap: Option<&str>) -> GpuInfo {
        let adapter = GpuAdapter {
            vendor,
            name: "GPU".into(),
            memory_total: Some("16303 MiB".into()),
            driver_version: None,
            compute_cap: cap.map(str::to_string),
            cuda_version: Some("13.0".into()),
            integrated: false,
            cuda_index: None,
            unsupported_reason: None,
        };
        GpuInfo {
            available: true,
            name: Some(adapter.name.clone()),
            memory_total: adapter.memory_total.clone(),
            driver_version: None,
            vendor: Some(vendor),
            nvidia_variant: None,
            adapters: vec![adapter],
            needs_vendor_choice: false,
            unsupported_reason: None,
            error: None,
        }
    }

    #[test]
    fn the_tier_follows_the_card_comfyui_runs_on() {
        assert_eq!(
            tier_for(&gpu(GpuVendor::Nvidia, Some("12.0")), None),
            FileNeeds::NvidiaRtx50
        );
        assert_eq!(
            tier_for(&gpu(GpuVendor::Nvidia, Some("8.6")), None),
            FileNeeds::NvidiaRtx20
        );
        assert_eq!(
            tier_for(&gpu(GpuVendor::Nvidia, Some("6.1")), None),
            FileNeeds::Any,
            "GTX 10-series"
        );
        assert_eq!(
            tier_for(&gpu(GpuVendor::Nvidia, None), None),
            FileNeeds::Any,
            "unknown compute capability"
        );
        assert_eq!(tier_for(&gpu(GpuVendor::Amd, None), None), FileNeeds::Any);
        assert_eq!(tier_for(&gpu(GpuVendor::Intel, None), None), FileNeeds::Any);
        // ComfyUI was installed for the AMD card on a PC that also has an RTX card.
        assert_eq!(
            tier_for(&gpu(GpuVendor::Nvidia, Some("8.9")), Some(GpuVendor::Amd)),
            FileNeeds::Any
        );
    }

    #[test]
    fn only_settings_that_change_the_pick_reload_the_list() {
        assert!(file_choice_depends_on(SettingKey::SmallerModelFiles));
        assert!(file_choice_depends_on(SettingKey::GpuVendor));
        assert!(!file_choice_depends_on(SettingKey::NotifyWhenDone));
    }

    #[test]
    fn smaller_files_are_on_until_turned_off() {
        let dir = crate::user_packs::tests::temp_root("smaller-files-setting");
        let db = Db::open(&dir).unwrap();
        assert!(smaller_files_enabled(&db));
        db.set_setting(SettingKey::SmallerModelFiles.as_str(), "0")
            .unwrap();
        assert!(!smaller_files_enabled(&db));
        db.set_setting(SettingKey::SmallerModelFiles.as_str(), "1")
            .unwrap();
        assert!(smaller_files_enabled(&db));
    }
}
