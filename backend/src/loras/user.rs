//! User LoRA CRUD and generate-time stack resolution.

use crate::comfy;
use crate::user_packs;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

use super::catalog::{
    get_lora, load_manifest, official_dir, user_dir, validate_id, validate_variant,
    variant_for_arch, variant_ready,
};
use super::types::{LoraManifestFile, LoraPack, SaveUserLoraArgs};

/// Save a user LoRA pack. With `args.create_new`, an id already used by another
/// pack (ignoring case) is refused instead of overwritten.
pub fn save_user_lora(app: &AppHandle, args: SaveUserLoraArgs) -> Result<LoraPack, String> {
    validate_id(&args.id)?;
    if args.name.trim().is_empty() {
        return Err("name is required".into());
    }
    if args.variants.is_empty() {
        return Err("at least one arch variant is required".into());
    }
    for v in &args.variants {
        validate_variant(v)?;
    }

    let user = user_dir(app)?;
    let official = official_dir(app).ok();
    let dir = save_target(&user, official.as_deref(), &args.id, args.create_new)?;

    let variants: Vec<Value> = args
        .variants
        .iter()
        .map(|v| {
            json!({
                "arch": v.arch,
                "filename": v.filename,
                "path": if v.path.trim().is_empty() { "loras" } else { v.path.trim() },
                "url": crate::providers::sanitize_url_for_storage(&v.url),
            })
        })
        .collect();

    let manifest = json!({
        "id": args.id,
        "name": args.name.trim(),
        "description": args.description,
        "triggerWords": args.trigger_words,
        "defaultStrength": args.default_strength,
        "strengthMin": args.strength_min,
        "strengthMax": args.strength_max,
        "variants": variants,
    });

    user_packs::write_manifest("LoRA", &dir, &manifest, args.create_new)?;

    let _ = app.emit("loras://updated", &args.id);
    get_lora(app, &args.id)
}

/// Folder a user LoRA save writes to. Official ids are always refused; a new pack
/// (`create_new`) also refuses any id already in use, ignoring case.
fn save_target(
    user: &Path,
    official: Option<&Path>,
    id: &str,
    create_new: bool,
) -> Result<PathBuf, String> {
    if create_new {
        user_packs::ensure_new_id("LoRA", id, user, official)?;
    } else if official.is_some_and(|d| d.join(id).join("manifest.json").is_file()) {
        return Err(format!(
            "id '{id}' is reserved by an Official LoRA - pick another id"
        ));
    }
    Ok(user.join(id))
}

pub fn delete_user_lora(app: &AppHandle, id: &str) -> Result<(), String> {
    validate_id(id)?;
    let dir = user_dir(app)?.join(id);
    if !dir.is_dir() {
        return Err(format!("User LoRA not found: {id}"));
    }
    // GC weights while this pack still exists so it is excluded from protectors by id.
    let _ = super::uninstall::uninstall_all_variants(app, id)?;
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    let _ = app.emit("loras://updated", id);
    Ok(())
}

pub fn set_user_lora_thumbnail(
    app: &AppHandle,
    id: &str,
    bytes: Vec<u8>,
    ext: &str,
) -> Result<String, String> {
    validate_id(id)?;
    let dir = user_dir(app)?.join(id);
    if !dir.join("manifest.json").is_file() {
        return Err(format!("User LoRA not found: {id}"));
    }
    let path = crate::thumbnails::write_in_dir(&dir, &bytes, ext)?;
    let _ = app.emit("loras://updated", id);
    Ok(crate::blueprints::path_for_asset_protocol(path))
}

pub fn clear_user_lora_thumbnail(app: &AppHandle, id: &str) -> Result<(), String> {
    validate_id(id)?;
    let dir = user_dir(app)?.join(id);
    if !dir.join("manifest.json").is_file() {
        return Err(format!("User LoRA not found: {id}"));
    }
    crate::thumbnails::clear_in_dir(&dir)?;
    let _ = app.emit("loras://updated", id);
    Ok(())
}

/// Resolve User Mode `loras: [{id, strength}]` into compiler input
/// `[{id, filename, strength}]` (id kept for gallery reuse).
/// Errors if a pack/variant is missing or the file is not on disk.
pub fn resolve_stack_for_generate(
    app: &AppHandle,
    arch: &str,
    values: &mut HashMap<String, Value>,
) -> Result<(), String> {
    let Some(arr) = values.get("loras").cloned() else {
        return Ok(());
    };
    let Some(items) = arr.as_array() else {
        values.insert("loras".into(), json!([]));
        return Ok(());
    };
    if items.is_empty() {
        return Ok(());
    }

    let models_root = comfy::models_dir(app)?;
    let resolved = resolve_stack(items, arch, &models_root, |id| {
        load_manifest(app, id).map(|(_dir, manifest, _source)| manifest)
    })?;
    values.insert("loras".into(), Value::Array(resolved));
    Ok(())
}

/// Resolve each stack entry by its pack `id` to the file of that pack's `arch` variant,
/// which must be installed. Any `filename` the client sent is ignored: the file name
/// always comes from the pack's own manifest.
fn resolve_stack(
    items: &[Value],
    arch: &str,
    models_root: &Path,
    load: impl Fn(&str) -> Result<LoraManifestFile, String>,
) -> Result<Vec<Value>, String> {
    items
        .iter()
        .map(|item| {
            let strength = item.get("strength").and_then(|v| v.as_f64()).unwrap_or(1.0);
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "LoRA stack entry missing id".to_string())?;
            validate_id(id)?;
            let manifest = load(id)?;
            let variant = variant_for_arch(&manifest, arch)?;
            validate_variant(variant)?;
            if !variant_ready(models_root, variant) {
                return Err(format!(
                    "LoRA '{id}' ({arch}) is not installed - install it from the LoRA library first"
                ));
            }
            // Keep pack id alongside filename so gallery metadata can restore the stack.
            Ok(json!({
                "id": id,
                "filename": variant.filename,
                "strength": strength,
            }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_packs::tests::{add_pack, temp_root};

    #[test]
    fn new_lora_refuses_taken_id_and_suggests_a_free_one() {
        let root = temp_root("lora-save-target");
        let (user, official) = (root.join("user"), root.join("official"));
        add_pack(&user, "detail-boost");
        add_pack(&official, "official-style");

        let err = save_target(&user, Some(&official), "detail-boost", true).unwrap_err();
        assert!(err.contains("'detail-boost' already exists"), "{err}");
        assert!(err.contains("'detail-boost-2'"), "{err}");

        add_pack(&user, "Mixed-Case");
        let err = save_target(&user, Some(&official), "mixed-case", true).unwrap_err();
        assert!(err.contains("'Mixed-Case' already exists"), "{err}");

        let err = save_target(&user, Some(&official), "official-style", true).unwrap_err();
        assert!(err.contains("Official LoRA"), "{err}");

        // New LoRA ids follow the same lowercase rules as Blueprints.
        assert!(save_target(&user, Some(&official), "My Pack", true).is_err());

        let dir = save_target(&user, Some(&official), "detail-boost-2", true).unwrap();
        assert_eq!(dir, user.join("detail-boost-2"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn editing_a_lora_saves_in_place_but_never_over_official() {
        let root = temp_root("lora-save-edit");
        let (user, official) = (root.join("user"), root.join("official"));
        add_pack(&user, "detail-boost");
        add_pack(&official, "official-style");

        let dir = save_target(&user, Some(&official), "detail-boost", false).unwrap();
        assert_eq!(dir, user.join("detail-boost"));
        assert!(save_target(&user, Some(&official), "official-style", false).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    fn flux_pack(id: &str, filename: &str) -> LoraManifestFile {
        serde_json::from_value(json!({
            "id": id,
            "name": id,
            "variants": [{ "arch": "flux", "filename": filename, "url": "" }],
        }))
        .unwrap()
    }

    #[test]
    fn stack_resolves_installed_variant_by_id_and_ignores_client_filename() {
        let root = temp_root("lora-resolve");
        fs::create_dir_all(root.join("loras")).unwrap();
        fs::write(root.join("loras").join("detail.ckpt"), b"weights").unwrap();
        let load = |id: &str| -> Result<LoraManifestFile, String> {
            match id {
                "detail" => Ok(flux_pack("detail", "detail.ckpt")),
                "missing-file" => Ok(flux_pack("missing-file", "nowhere.ckpt")),
                "escape" => Ok(flux_pack("escape", "C:evil.ckpt")),
                _ => Err(format!("LoRA not found: {id}")),
            }
        };

        let items = vec![json!({
            "id": "detail",
            "filename": "../../../Windows/evil.ckpt",
            "strength": 0.5,
        })];
        let out = resolve_stack(&items, "flux", &root, load).unwrap();
        assert_eq!(
            out,
            vec![json!({ "id": "detail", "filename": "detail.ckpt", "strength": 0.5 })]
        );

        // A bare filename is no longer trusted.
        let err = resolve_stack(&[json!({ "filename": "detail.ckpt" })], "flux", &root, load)
            .unwrap_err();
        assert!(err.contains("missing id"), "{err}");
        // Wrong architecture.
        let err = resolve_stack(&[json!({ "id": "detail" })], "sdxl", &root, load).unwrap_err();
        assert!(err.contains("no variant for arch"), "{err}");
        // Not installed.
        let err =
            resolve_stack(&[json!({ "id": "missing-file" })], "flux", &root, load).unwrap_err();
        assert!(err.contains("not installed"), "{err}");
        // Unsafe manifest filename.
        assert!(resolve_stack(&[json!({ "id": "escape" })], "flux", &root, load).is_err());
        // Unsafe id never reaches the loader.
        let err = resolve_stack(&[json!({ "id": "." })], "flux", &root, load).unwrap_err();
        assert!(err.contains("invalid LoRA id"), "{err}");

        let _ = fs::remove_dir_all(&root);
    }
}
