//! Where a LoRA variant downloads from and to (the Download Manager fetches it).

use crate::comfy;
use crate::safe_path;
use std::path::PathBuf;
use tauri::AppHandle;

use super::catalog::{load_manifest, validate_variant, variant_for_arch, variant_rel_path};

pub struct VariantDownload {
    pub url: String,
    pub dest: PathBuf,
    pub filename: String,
    /// SHA-256 the download must match, when the pack pins one.
    pub sha256: Option<String>,
}

/// Resolve URL + on-disk dest for one LoRA arch variant.
pub fn variant_download(app: &AppHandle, id: &str, arch: &str) -> Result<VariantDownload, String> {
    let (_dir, manifest, _source) = load_manifest(app, id)?;
    let variant = variant_for_arch(&manifest, arch)?;
    validate_variant(variant)?;
    if variant.url.trim().is_empty() {
        return Err(format!(
            "LoRA '{}' ({arch}) has no download URL - place {} in models/loras/",
            id, variant.filename
        ));
    }

    let models_root = comfy::models_dir(app)?;
    let dest = safe_path::contained_join(&models_root, &variant_rel_path(variant)?)?;
    Ok(VariantDownload {
        url: variant.url.clone(),
        dest,
        filename: variant.filename.clone(),
        sha256: variant.sha256.clone(),
    })
}
