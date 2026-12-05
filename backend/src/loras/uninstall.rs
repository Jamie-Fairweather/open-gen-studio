//! LoRA Uninstall: remove variant files that nothing else needs
//! ([`crate::model_uninstall`] holds the rules).

use crate::ipc::LorasUpdated;
use std::path::PathBuf;
use tauri::AppHandle;
use tauri_specta::Event;

use crate::blueprints::UninstallSummary;
use crate::model_uninstall::{self, Target};

use super::catalog::{load_manifest, validate_ref, variant_for_arch, variant_rel_path};
use super::types::LoraVariant;

/// The files `variants` name, as paths under the models folder. A variant that could point
/// outside it is left out: it is never deleted.
fn uninstall_candidates<'a>(variants: impl IntoIterator<Item = &'a LoraVariant>) -> Vec<PathBuf> {
    variants
        .into_iter()
        .filter_map(|v| variant_rel_path(v).ok())
        .collect()
}

/// Remove one LoRA arch variant's downloaded file if no other pack needs it.
///
/// # Errors
/// When the pack or variant is not found, or removal is refused (see
/// [`model_uninstall::uninstall`]).
pub fn uninstall_variant(
    app: &AppHandle,
    id: &str,
    arch: &str,
) -> Result<UninstallSummary, String> {
    validate_ref(id)?;
    let (_dir, manifest, _source) = load_manifest(app, id)?;
    let variant = variant_for_arch(&manifest, arch)?;
    let summary = model_uninstall::uninstall(
        app,
        Target::Lora {
            id,
            arch: Some(arch),
        },
        &manifest.name,
        &uninstall_candidates([variant]),
    )?;
    let _ = LorasUpdated(id.to_string()).emit(app);
    Ok(summary)
}

/// Remove every variant file of a pack that no other pack needs.
///
/// # Errors
/// When the pack is not found, or removal is refused (see [`model_uninstall::uninstall`]).
pub fn uninstall_all_variants(app: &AppHandle, id: &str) -> Result<UninstallSummary, String> {
    validate_ref(id)?;
    let (_dir, manifest, _source) = load_manifest(app, id)?;
    let summary = model_uninstall::uninstall(
        app,
        Target::Lora { id, arch: None },
        &manifest.name,
        &uninstall_candidates(&manifest.variants),
    )?;
    let _ = LorasUpdated(id.to_string()).emit(app);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn variant(path: &str, filename: &str) -> LoraVariant {
        LoraVariant {
            arch: "flux".into(),
            filename: filename.into(),
            path: path.into(),
            url: String::new(),
            sha256: None,
            trigger_words: Vec::new(),
            license: None,
        }
    }

    #[test]
    fn candidates_skip_variants_outside_the_models_folder() {
        let variants = [
            variant("loras", "ok.safetensors"),
            variant("", "default-folder.safetensors"),
            variant("..", "escape.safetensors"),
            variant("C:\\Users\\me", "escape.safetensors"),
            variant("loras", "..\\escape.safetensors"),
        ];
        assert_eq!(
            uninstall_candidates(&variants),
            vec![
                Path::new("loras").join("ok.safetensors"),
                Path::new("loras").join("default-folder.safetensors"),
            ]
        );
    }
}
