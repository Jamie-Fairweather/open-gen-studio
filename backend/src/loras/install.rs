//! Where a LoRA variant downloads from and to (the Download Manager fetches it).

use crate::comfy;
use crate::providers::{self, ResolvedModelUrl};
use crate::recipe::RecipeArch;
use crate::safe_path;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

use super::catalog::{
    load_manifest, resolve_model_page, validate_variant, variant_for_arch, variant_rel_path,
};
use super::types::LoraVariant;

pub struct VariantDownload {
    pub url: String,
    pub dest: PathBuf,
    pub filename: String,
    /// SHA-256 the download must match, when the pack pins one.
    pub sha256: Option<String>,
}

/// Resolve URL + on-disk dest for one LoRA arch variant.
///
/// A bare CivitAI model page (a manifest never re-saved in the Creator) is resolved to its
/// newest version for the variant's arch or LoRA family first, so it never downloads a file
/// built for another base model.
///
/// # Errors
/// The pack or variant can't be loaded, it has no URL, its file would land outside the
/// models folder, or its model page can't be resolved to a version.
pub fn variant_download(app: &AppHandle, id: &str, arch: &str) -> Result<VariantDownload, String> {
    let (_dir, manifest, _source) = load_manifest(app, id)?;
    let variant = variant_for_arch(&manifest, arch)?;
    let models_root = comfy::models_dir(app)?;
    plan_download(id, variant, &models_root, providers::resolve_lora_for_arch)
}

/// [`variant_download`] for `variant` of pack `id`, with the model page lookup passed in.
fn plan_download(
    id: &str,
    variant: &LoraVariant,
    models_root: &Path,
    resolve: impl FnOnce(&str, Option<RecipeArch>) -> Result<ResolvedModelUrl, String>,
) -> Result<VariantDownload, String> {
    validate_variant(variant)?;
    if variant.url.trim().is_empty() {
        return Err(format!(
            "LoRA '{id}' ({}) has no download URL - place {} in models/loras/",
            variant.arch, variant.filename
        ));
    }
    let dest = safe_path::contained_join(models_root, &variant_rel_path(variant)?)?;
    // The file keeps the manifest's name, which is what the pack loads.
    let url = match resolve_model_page(variant, resolve)? {
        Some(pinned) => pinned.download_url.trim().to_string(),
        None => variant.url.clone(),
    };
    Ok(VariantDownload {
        url,
        dest,
        filename: variant.filename.clone(),
        sha256: variant.sha256.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ProviderKind;
    use crate::user_packs::tests::temp_root;

    fn variant(arch: &str, url: &str) -> LoraVariant {
        LoraVariant {
            arch: arch.into(),
            filename: "detail.safetensors".into(),
            path: "loras".into(),
            url: url.into(),
            sha256: None,
            trigger_words: vec![],
            license: None,
        }
    }

    #[test]
    fn a_model_page_downloads_the_version_for_the_variants_family() {
        let root = temp_root("lora-install-page");
        let asked = std::cell::RefCell::new(None);
        let plan = plan_download(
            "detail",
            &variant("pony", "https://civitai.com/models/7/detail"),
            &root,
            |url, arch| {
                *asked.borrow_mut() = Some((url.to_string(), arch));
                Ok(ResolvedModelUrl {
                    provider: Some(ProviderKind::CivitAi),
                    source_url: url.into(),
                    download_url: "https://civitai.com/api/download/models/42".into(),
                    filename: Some("other-name.safetensors".into()),
                    requires_auth: true,
                })
            },
        )
        .unwrap();
        assert_eq!(
            asked.into_inner(),
            Some((
                "https://civitai.com/models/7/detail".to_string(),
                Some(RecipeArch::Pony)
            ))
        );
        assert_eq!(plan.url, "https://civitai.com/api/download/models/42");
        // The file keeps the name the pack loads.
        assert_eq!(plan.filename, "detail.safetensors");
        assert_eq!(plan.dest, root.join("loras").join("detail.safetensors"));

        // A page with no version for the arch queues nothing.
        let err = plan_download(
            "detail",
            &variant("sd15", "https://civitai.com/models/7"),
            &root,
            |_, _| Err("CivitAI model 7 has no version for sd15".into()),
        )
        .err()
        .unwrap();
        assert!(err.starts_with("sd15 variant: "), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn links_that_name_their_file_download_as_they_are() {
        let root = temp_root("lora-install-direct");
        let never = |url: &str, _: Option<RecipeArch>| -> Result<ResolvedModelUrl, String> {
            panic!("no lookup expected for {url}")
        };
        for url in [
            "https://civitai.com/api/download/models/42",
            "https://civitai.com/models/7?modelVersionId=42",
            "https://huggingface.co/org/repo/resolve/main/x.safetensors",
        ] {
            let plan = plan_download("detail", &variant("sdxl", url), &root, never).unwrap();
            assert_eq!(plan.url, url);
        }
        let err = plan_download("detail", &variant("sdxl", " "), &root, never)
            .err()
            .unwrap();
        assert!(err.contains("has no download URL"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
