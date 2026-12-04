//! LoRA catalog listing and manifest loading.

use crate::comfy;
use crate::download;
use crate::safe_path;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{path::BaseDirectory, AppHandle, Manager};

use super::types::{LoraManifestFile, LoraPack, LoraVariant, LoraVariantInfo};

pub fn official_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    #[cfg(debug_assertions)]
    {
        candidates.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("content")
                .join("loras"),
        );
    }

    for rel in ["loras", "_up_/loras"] {
        if let Ok(p) = app.path().resolve(rel, BaseDirectory::Resource) {
            candidates.push(p);
        }
    }
    if let Ok(resource) = app.path().resource_dir() {
        candidates.push(resource.join("_up_").join("loras"));
        candidates.push(resource.join("loras"));
    }

    // Intentionally no release fallback to CARGO_MANIFEST_DIR — that path only
    // exists on the build machine and masked empty Store packages in certification.

    for path in candidates {
        if path.is_dir() {
            return Ok(path);
        }
    }
    Err("Official LoRAs directory not found".into())
}

pub fn user_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::app_paths::app_data_dir(app)?
        .join("loras")
        .join("user");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub fn open_user_loras_dir(app: &AppHandle) -> Result<String, String> {
    let dir = user_dir(app)?;
    crate::blueprints::open_dir_in_os(&dir)?;
    Ok(crate::blueprints::path_for_asset_protocol(dir))
}

pub(crate) fn validate_id(id: &str) -> Result<(), String> {
    // A pack id is a folder name; `.` or `C:x` would name a different folder.
    if id.starts_with('_') || safe_path::safe_file_name(id).is_err() {
        return Err(format!("invalid LoRA id: {id}"));
    }
    Ok(())
}

/// Folder a variant's file lives in, relative to the models folder (`loras` by default).
fn variant_dir(v: &LoraVariant) -> &str {
    match v.path.trim() {
        "" => "loras",
        path => path,
    }
}

/// `v`'s file relative to the models folder, refused when its `path` or `filename`
/// could lead outside it (see [`safe_path::model_file`]).
pub(crate) fn variant_rel_path(v: &LoraVariant) -> Result<PathBuf, String> {
    let dir = variant_dir(v);
    safe_path::model_file(dir, &v.filename)
        .map_err(|_| format!("invalid LoRA path or filename: {dir} / {}", v.filename))
}

pub(crate) fn validate_variant(v: &LoraVariant) -> Result<(), String> {
    if v.arch.trim().is_empty() {
        return Err("variant missing arch".into());
    }
    variant_rel_path(v).map(|_| ())
}

pub(crate) fn variant_ready(models_root: &Path, v: &LoraVariant) -> bool {
    // A variant that could point outside the library never counts as installed.
    let Ok(rel) = variant_rel_path(v) else {
        return false;
    };
    let dest = models_root.join(rel);
    // Downloads land via `.part`, so only a complete file under the final name counts.
    download::local_file_complete(&dest)
}

fn read_pack(dir: &Path, source: &str, models_root: &Path) -> Option<LoraPack> {
    let raw = fs::read_to_string(dir.join("manifest.json")).ok()?;
    let m: LoraManifestFile = serde_json::from_str(&raw).ok()?;
    if m.id.starts_with('_') || m.variants.is_empty() {
        return None;
    }
    let variants: Vec<LoraVariantInfo> = m
        .variants
        .iter()
        .map(|v| {
            let path = if v.path.trim().is_empty() {
                "loras".into()
            } else {
                v.path.clone()
            };
            LoraVariantInfo {
                arch: v.arch.clone(),
                filename: v.filename.clone(),
                path,
                url: v.url.clone(),
                ready: variant_ready(models_root, v),
            }
        })
        .collect();
    let variants_ready = variants.iter().filter(|v| v.ready).count();
    let mut arches: Vec<String> = variants.iter().map(|v| v.arch.clone()).collect();
    arches.sort();
    arches.dedup();
    Some(LoraPack {
        id: m.id,
        name: m.name,
        description: m.description,
        source: source.into(),
        trigger_words: m.trigger_words,
        default_strength: m.default_strength,
        strength_min: m.strength_min,
        strength_max: m.strength_max,
        arches,
        variant_count: variants.len() as u32,
        variants_ready: variants_ready as u32,
        variants,
        thumbnail_path: crate::thumbnails::find_in_dir(dir)
            .map(crate::blueprints::path_for_asset_protocol),
    })
}

pub fn list_loras(app: &AppHandle) -> Result<Vec<LoraPack>, String> {
    let models_root = comfy::models_dir(app)?;
    let mut out = Vec::new();

    if let Ok(official) = official_dir(app) {
        for entry in fs::read_dir(&official).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            if path.is_dir() {
                if let Some(pack) = read_pack(&path, "official", &models_root) {
                    out.push(pack);
                }
            }
        }
    }

    let user = user_dir(app)?;
    for entry in fs::read_dir(&user).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            if let Some(pack) = read_pack(&path, "user", &models_root) {
                out.push(pack);
            }
        }
    }

    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

pub fn get_lora(app: &AppHandle, id: &str) -> Result<LoraPack, String> {
    validate_id(id)?;
    list_loras(app)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| format!("LoRA not found: {id}"))
}

pub(crate) fn load_manifest(
    app: &AppHandle,
    id: &str,
) -> Result<(PathBuf, LoraManifestFile, String), String> {
    validate_id(id)?;
    let user = user_dir(app)?.join(id);
    if user.join("manifest.json").is_file() {
        let raw = fs::read_to_string(user.join("manifest.json")).map_err(|e| e.to_string())?;
        let m: LoraManifestFile = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        return Ok((user, m, "user".into()));
    }
    let official = official_dir(app)?.join(id);
    if official.join("manifest.json").is_file() {
        let raw = fs::read_to_string(official.join("manifest.json")).map_err(|e| e.to_string())?;
        let m: LoraManifestFile = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        return Ok((official, m, "official".into()));
    }
    Err(format!("LoRA not found: {id}"))
}

pub(crate) fn variant_for_arch<'a>(
    manifest: &'a LoraManifestFile,
    arch: &str,
) -> Result<&'a LoraVariant, String> {
    manifest
        .variants
        .iter()
        .find(|v| v.arch == arch)
        .ok_or_else(|| format!("LoRA '{}' has no variant for arch '{arch}'", manifest.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variant(path: &str, filename: &str) -> LoraVariant {
        LoraVariant {
            arch: "flux".into(),
            filename: filename.into(),
            path: path.into(),
            url: String::new(),
        }
    }

    #[test]
    fn ids_are_single_safe_folder_names() {
        for ok in ["detail-boost", "Mixed_Case", "v1.5"] {
            assert!(validate_id(ok).is_ok(), "{ok}");
        }
        for bad in [
            "", ".", "..", "_example", "a/b", "a\\b", "C:x", "a:b", "\\x",
        ] {
            assert!(validate_id(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn variant_paths_stay_inside_the_models_folder() {
        let want: PathBuf = ["loras", "x.safetensors"].iter().collect();
        assert_eq!(
            variant_rel_path(&variant("", "x.safetensors")).unwrap(),
            want
        );
        assert_eq!(
            variant_rel_path(&variant(" loras ", "x.safetensors")).unwrap(),
            want
        );
        for (path, filename) in [
            ("\\Users\\me\\Startup", "x.safetensors"),
            ("C:loras", "x.safetensors"),
            ("..", "x.safetensors"),
            ("\\\\server\\share", "x.safetensors"),
            ("loras", "C:x.safetensors"),
            ("loras", "x.safetensors:stream"),
            ("loras", "..\\x.safetensors"),
            ("loras", "\\x.safetensors"),
            ("loras", ""),
        ] {
            let v = variant(path, filename);
            assert!(validate_variant(&v).is_err(), "{path:?} + {filename:?}");
            assert!(
                !variant_ready(Path::new("."), &v),
                "{path:?} + {filename:?}"
            );
        }
    }
}
