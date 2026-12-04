//! User LoRA CRUD and generate-time stack resolution.

use crate::blueprints::UninstallSummary;
use crate::ipc::LorasUpdated;
use crate::model_assets::InstalledModels;
use crate::providers::{self, ResolvedModelUrl};
use crate::recipe::RecipeArch;
use crate::user_packs;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use tauri_specta::Event;

use super::catalog::{
    get_lora, load_manifest, official_dir, user_dir, validate_id, validate_ref, validate_variant,
    variant_for_model, variant_ready,
};
use super::types::{
    check_strength_range, LoraManifestFile, LoraPack, LoraVariant, SaveUserLoraArgs,
};

/// Save a user LoRA pack. With `args.create_new`, an id already used by another
/// pack (ignoring case) is refused instead of overwritten. An edit saves the Mine pack in
/// place, even when an Official pack took the same id later.
///
/// Every CivitAI model-page link is pinned to one version for its variant's arch before
/// it is written (see [`pin_variant_url`]), including links that were hand-edited into
/// the manifest and sent back unchanged.
///
/// # Errors
/// Invalid args, a taken or reserved id, a CivitAI page that can't be pinned, or the
/// manifest can't be written.
pub fn save_user_lora(app: &AppHandle, mut args: SaveUserLoraArgs) -> Result<LoraPack, String> {
    validate_save_args(&args)?;

    let user = user_dir(app)?;
    let official = official_dir(app).ok();
    // Check before resolving links so a taken id fails fast.
    let dir = save_target(&user, official.as_deref(), &args.id, args.create_new)?;
    for v in &mut args.variants {
        pin_variant_url(v, providers::resolve_for_arch)?;
        // The pinned file name comes from CivitAI: check it like a typed one.
        validate_variant(v)?;
    }

    let variants: Vec<Value> = args
        .variants
        .iter()
        .map(|v| {
            let mut variant = json!({
                "arch": v.arch,
                "filename": v.filename,
                "path": if v.path.trim().is_empty() { "loras" } else { v.path.trim() },
                "url": providers::sanitize_url_for_storage(&v.url),
            });
            if !v.trigger_words.is_empty() {
                variant["triggerWords"] = json!(v.trigger_words);
            }
            variant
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

    let _ = LorasUpdated(args.id.to_string()).emit(app);
    get_lora(app, &args.id)
}

/// Refuse a save the list would later skip: bad id or variant, no name, no variants, or
/// strengths outside their own range.
fn validate_save_args(args: &SaveUserLoraArgs) -> Result<(), String> {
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
    check_strength_range(args.strength_min, args.strength_max)?;
    if !(args.strength_min..=args.strength_max).contains(&args.default_strength) {
        return Err(format!(
            "defaultStrength ({}) must be between strengthMin ({}) and strengthMax ({})",
            args.default_strength, args.strength_min, args.strength_max
        ));
    }
    Ok(())
}

/// Point `v` at one exact CivitAI version when its link is a bare model page.
///
/// A model page fetches whatever is newest at install time (maybe built for another base
/// model) under the old file name, so it is resolved with `resolve` to the newest version
/// for the variant's arch, and stored as that version's download link and file name.
/// Links that already name their file (a version or download link, Hugging Face, a direct
/// URL) are left as they are, with no network call, so editing offline still works.
///
/// # Errors
/// The page could not be pinned; the error names the variant's arch and passes the
/// CivitAI error through.
fn pin_variant_url(
    v: &mut LoraVariant,
    resolve: impl Fn(&str, Option<RecipeArch>) -> Result<ResolvedModelUrl, String>,
) -> Result<(), String> {
    if !providers::needs_version_pin(&v.url) {
        return Ok(());
    }
    let resolved = resolve(v.url.trim(), RecipeArch::parse(v.arch.trim()))
        .map_err(|e| format!("{} variant: {e}", v.arch))?;
    let download_url = resolved.download_url.trim();
    if download_url.is_empty() || providers::needs_version_pin(download_url) {
        return Err(format!(
            "{} variant: CivitAI did not give a version for {} - paste a version link",
            v.arch, v.url
        ));
    }
    v.url = download_url.to_string();
    if let Some(name) = resolved.filename.filter(|n| !n.trim().is_empty()) {
        v.filename = name.trim().to_string();
    }
    Ok(())
}

/// Folder a user LoRA save writes to. A new pack (`create_new`) refuses any id already in
/// use, ignoring case. An edit saves its Mine pack in place, even when a later Official
/// pack took the same id; it may not start a Mine copy of an Official id.
fn save_target(
    user: &Path,
    official: Option<&Path>,
    id: &str,
    create_new: bool,
) -> Result<PathBuf, String> {
    if create_new {
        user_packs::ensure_new_id("LoRA", id, user, official)?;
    } else if !user.join(id).join("manifest.json").is_file()
        && official.is_some_and(|d| d.join(id).join("manifest.json").is_file())
    {
        return Err(format!(
            "id '{id}' is reserved by an Official LoRA - pick another id"
        ));
    }
    Ok(user.join(id))
}

/// Delete a Mine LoRA: first its variant files that nothing else needs (refused while it
/// is in use, see [`super::uninstall_all_variants`]), then its folder. Returns what
/// happened to the files.
///
/// # Errors
/// When the pack is not found, removal is refused, or the folder can't be deleted.
pub fn delete_user_lora(app: &AppHandle, id: &str) -> Result<UninstallSummary, String> {
    validate_id(id)?;
    let dir = user_dir(app)?.join(id);
    if !dir.is_dir() {
        return Err(format!("User LoRA not found: {id}"));
    }
    // Remove weights while this pack still exists, so it is the target and not a protector.
    let summary = super::uninstall::uninstall_all_variants(app, id)?;
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    let _ = LorasUpdated(id.to_string()).emit(app);
    Ok(summary)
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
    let _ = LorasUpdated(id.to_string()).emit(app);
    Ok(crate::blueprints::path_for_asset_protocol(path))
}

pub fn clear_user_lora_thumbnail(app: &AppHandle, id: &str) -> Result<(), String> {
    validate_id(id)?;
    let dir = user_dir(app)?.join(id);
    if !dir.join("manifest.json").is_file() {
        return Err(format!("User LoRA not found: {id}"));
    }
    crate::thumbnails::clear_in_dir(&dir)?;
    let _ = LorasUpdated(id.to_string()).emit(app);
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

    let installed = InstalledModels::load(app)?;
    let resolved = resolve_stack(items, arch, &installed, |id| {
        load_manifest(app, id).map(|(_dir, manifest, _source)| manifest)
    })?;
    values.insert("loras".into(), Value::Array(resolved));
    Ok(())
}

/// Error unless every LoRA in `values.loras` has its `arch` file installed (the same rules
/// as [`resolve_stack_for_generate`]), so a generate that would fail is refused when it is
/// queued instead of after waiting its turn.
pub fn check_stack_for_generate(
    app: &AppHandle,
    arch: &str,
    values: &HashMap<String, Value>,
) -> Result<(), String> {
    let Some(items) = values
        .get("loras")
        .and_then(|v| v.as_array())
        .filter(|items| !items.is_empty())
    else {
        return Ok(());
    };
    let installed = InstalledModels::load(app)?;
    resolve_stack(items, arch, &installed, |id| {
        load_manifest(app, id).map(|(_dir, manifest, _source)| manifest)
    })
    .map(|_| ())
}

/// Resolve each stack entry by its pack `id` to the file of the pack's variant that runs
/// on `arch` (its own, else one of the same LoRA family, e.g. `sdxl` on Pony), which
/// must be installed. Any `filename` the client sent is ignored: the file name
/// always comes from the pack's own manifest. The strength is kept inside the pack's
/// `strengthMin..=strengthMax` (a missing one means the pack's `defaultStrength`), so a
/// stale gallery recipe or a hand-made request can't send 50 to the model.
fn resolve_stack(
    items: &[Value],
    arch: &str,
    installed: &InstalledModels,
    load: impl Fn(&str) -> Result<LoraManifestFile, String>,
) -> Result<Vec<Value>, String> {
    items
        .iter()
        .map(|item| {
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "LoRA stack entry missing id".to_string())?;
            // A list id: plain, or `official@<id>` for a shadowed Official pack.
            validate_ref(id)?;
            let manifest = load(id)?;
            manifest
                .check_strengths()
                .map_err(|e| format!("LoRA '{id}': {e}"))?;
            let strength = manifest.clamp_strength(
                item.get("strength")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(manifest.default_strength),
            );
            let variant = variant_for_model(&manifest, arch)?;
            validate_variant(variant)?;
            if !variant_ready(installed, variant) {
                return Err(format!(
                    "LoRA '{id}' ({}) is not installed - install it from the LoRA library first",
                    variant.arch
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

    #[test]
    fn mine_lora_stays_editable_after_an_official_one_takes_its_id() {
        let root = temp_root("lora-save-shadowed");
        let (user, official) = (root.join("user"), root.join("official"));
        add_pack(&user, "detail-boost");
        // An app update ships an Official LoRA with the same id.
        add_pack(&official, "detail-boost");

        let dir = save_target(&user, Some(&official), "detail-boost", false).unwrap();
        assert_eq!(dir, user.join("detail-boost"));
        // Still no way to create a new pack with that id.
        assert!(save_target(&user, Some(&official), "detail-boost", true).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    fn civitai_variant(arch: &str, url: &str, filename: &str) -> LoraVariant {
        LoraVariant {
            arch: arch.into(),
            filename: filename.into(),
            path: "loras".into(),
            url: url.into(),
            sha256: None,
            trigger_words: vec!["word".into()],
        }
    }

    fn pinned(download_url: &str, filename: Option<&str>) -> ResolvedModelUrl {
        ResolvedModelUrl {
            provider: Some(providers::ProviderKind::CivitAi),
            source_url: String::new(),
            download_url: download_url.into(),
            filename: filename.map(Into::into),
            requires_auth: false,
        }
    }

    #[test]
    fn a_civitai_model_page_is_pinned_to_a_version_for_its_arch() {
        let seen = std::cell::RefCell::new(Vec::new());
        let resolve = |url: &str, arch: Option<RecipeArch>| {
            seen.borrow_mut().push((url.to_string(), arch));
            Ok(pinned(
                "https://civitai.com/api/download/models/42",
                Some("detail-v3.safetensors"),
            ))
        };

        // A hand-edited manifest's page link, sent back unchanged by an edit.
        let mut v = civitai_variant(
            "sdxl",
            " https://civitai.com/models/7/detail ",
            "old.safetensors",
        );
        pin_variant_url(&mut v, resolve).unwrap();
        assert_eq!(v.url, "https://civitai.com/api/download/models/42");
        assert_eq!(v.filename, "detail-v3.safetensors");
        assert_eq!(v.trigger_words, vec!["word"]);
        assert_eq!(
            seen.borrow().as_slice(),
            [(
                "https://civitai.com/models/7/detail".to_string(),
                Some(RecipeArch::Sdxl)
            )]
        );

        // No file name from CivitAI: the saved one stays.
        let mut v = civitai_variant("flux", "https://civitai.com/models/7", "keep.safetensors");
        pin_variant_url(&mut v, |_, _| {
            Ok(pinned("https://civitai.com/api/download/models/9", None))
        })
        .unwrap();
        assert_eq!(v.url, "https://civitai.com/api/download/models/9");
        assert_eq!(v.filename, "keep.safetensors");
    }

    #[test]
    fn links_that_name_their_file_are_kept_without_a_lookup() {
        let never = |url: &str, _: Option<RecipeArch>| -> Result<ResolvedModelUrl, String> {
            panic!("no lookup expected for {url}")
        };
        for url in [
            "https://civitai.com/api/download/models/42",
            "https://civitai.com/models/7?modelVersionId=42",
            "https://huggingface.co/org/repo/resolve/main/x.safetensors",
            "https://example.com/x.safetensors",
            "",
        ] {
            let mut v = civitai_variant("flux", url, "x.safetensors");
            pin_variant_url(&mut v, never).unwrap();
            assert_eq!(v.url, url);
            assert_eq!(v.filename, "x.safetensors");
        }
    }

    #[test]
    fn a_model_page_that_cannot_be_pinned_is_not_saved() {
        let mut v = civitai_variant("sdxl", "https://civitai.com/models/7", "x.safetensors");
        let err = pin_variant_url(&mut v, |_, _| {
            Err("no version of this model is built for sdxl".into())
        })
        .unwrap_err();
        assert!(err.starts_with("sdxl variant: no version"), "{err}");
        assert_eq!(v.url, "https://civitai.com/models/7");

        // A "pin" that is still a model page is no pin.
        let err = pin_variant_url(&mut v, |url, _| Ok(pinned(url, None))).unwrap_err();
        assert!(err.contains("did not give a version"), "{err}");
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
        let out = resolve_stack(&items, "flux", &InstalledModels::empty(&root), load).unwrap();
        assert_eq!(
            out,
            vec![json!({ "id": "detail", "filename": "detail.ckpt", "strength": 0.5 })]
        );

        // A bare filename is no longer trusted.
        let err = resolve_stack(
            &[json!({ "filename": "detail.ckpt" })],
            "flux",
            &InstalledModels::empty(&root),
            load,
        )
        .unwrap_err();
        assert!(err.contains("missing id"), "{err}");
        // Wrong architecture.
        let err = resolve_stack(
            &[json!({ "id": "detail" })],
            "sdxl",
            &InstalledModels::empty(&root),
            load,
        )
        .unwrap_err();
        assert!(
            err.contains("no variant that runs on arch 'sdxl' (it has: flux)"),
            "{err}"
        );
        // Not installed.
        let err = resolve_stack(
            &[json!({ "id": "missing-file" })],
            "flux",
            &InstalledModels::empty(&root),
            load,
        )
        .unwrap_err();
        assert!(err.contains("not installed"), "{err}");
        // Unsafe manifest filename.
        assert!(resolve_stack(
            &[json!({ "id": "escape" })],
            "flux",
            &InstalledModels::empty(&root),
            load
        )
        .is_err());
        // Unsafe id never reaches the loader.
        let err = resolve_stack(
            &[json!({ "id": "." })],
            "flux",
            &InstalledModels::empty(&root),
            load,
        )
        .unwrap_err();
        assert!(err.contains("invalid LoRA id"), "{err}");
        let err = resolve_stack(
            &[json!({ "id": "official@../x" })],
            "flux",
            &InstalledModels::empty(&root),
            load,
        )
        .unwrap_err();
        assert!(err.contains("invalid LoRA id"), "{err}");

        // A shadowed Official pack is picked by its list id, which the stack keeps.
        let out = resolve_stack(
            &[json!({ "id": "official@detail", "strength": 1 })],
            "flux",
            &InstalledModels::empty(&root),
            |id| match id {
                "official@detail" => Ok(flux_pack("detail", "detail.ckpt")),
                _ => Err(format!("LoRA not found: {id}")),
            },
        )
        .unwrap();
        assert_eq!(
            out,
            vec![json!({ "id": "official@detail", "filename": "detail.ckpt", "strength": 1.0 })]
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stack_strength_stays_inside_the_pack_range() {
        let root = temp_root("lora-strength");
        fs::create_dir_all(root.join("loras")).unwrap();
        fs::write(root.join("loras").join("age.ckpt"), b"weights").unwrap();
        let pack = |min: f64, max: f64| -> LoraManifestFile {
            serde_json::from_value(json!({
                "id": "age",
                "name": "Age",
                "defaultStrength": 0.25,
                "strengthMin": min,
                "strengthMax": max,
                "variants": [{ "arch": "flux", "filename": "age.ckpt" }],
            }))
            .unwrap()
        };
        let strength = |item: Value, min: f64, max: f64| {
            resolve_stack(&[item], "flux", &InstalledModels::empty(&root), |_| {
                Ok(pack(min, max))
            })
            .map(|out| out[0]["strength"].clone())
        };

        assert_eq!(
            strength(json!({ "id": "age", "strength": 50 }), -3.0, 10.0),
            Ok(json!(10.0))
        );
        assert_eq!(
            strength(json!({ "id": "age", "strength": -9.5 }), -3.0, 10.0),
            Ok(json!(-3.0))
        );
        assert_eq!(
            strength(json!({ "id": "age", "strength": -1.5 }), -3.0, 10.0),
            Ok(json!(-1.5))
        );
        // No strength sent: the pack's default, not a blanket 1.0.
        assert_eq!(
            strength(json!({ "id": "age" }), -3.0, 10.0),
            Ok(json!(0.25))
        );
        assert_eq!(
            strength(json!({ "id": "age", "strength": "x" }), 0.5, 2.0),
            Ok(json!(0.5))
        );
        // A pack with no valid strength is an error, not a panic in `clamp`.
        let err = strength(json!({ "id": "age", "strength": 1 }), 2.0, 1.0).unwrap_err();
        assert!(
            err.contains("strengthMin (2) must not be above strengthMax (1)"),
            "{err}"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sdxl_family_loras_run_on_pony_and_illustrious() {
        let root = temp_root("lora-family");
        fs::create_dir_all(root.join("loras")).unwrap();
        for name in ["xl.safetensors", "pony.safetensors"] {
            fs::write(root.join("loras").join(name), b"weights").unwrap();
        }
        let load = |id: &str| -> Result<LoraManifestFile, String> {
            let variants = match id {
                "xl-only" => json!([{ "arch": "sdxl", "filename": "xl.safetensors" }]),
                "both" => json!([
                    { "arch": "sdxl", "filename": "xl.safetensors" },
                    { "arch": "pony", "filename": "pony.safetensors" },
                ]),
                "not-here" => json!([{ "arch": "sdxl", "filename": "nowhere.safetensors" }]),
                _ => json!([{ "arch": "sd15", "filename": "xl.safetensors" }]),
            };
            Ok(
                serde_json::from_value(json!({ "id": id, "name": id, "variants": variants }))
                    .unwrap(),
            )
        };
        let file = |id: &str, arch: &str| {
            resolve_stack(
                &[json!({ "id": id })],
                arch,
                &InstalledModels::empty(&root),
                load,
            )
            .map(|out| out[0]["filename"].clone())
        };

        // An SDXL LoRA runs on every SDXL-family arch.
        for arch in ["sdxl", "pony", "illustrious"] {
            assert_eq!(file("xl-only", arch), Ok(json!("xl.safetensors")), "{arch}");
        }
        // A pack's own variant wins over a family one.
        assert_eq!(file("both", "pony"), Ok(json!("pony.safetensors")));
        assert_eq!(file("both", "illustrious"), Ok(json!("xl.safetensors")));
        // A family variant that is not on disk names the file it needs.
        let err = file("not-here", "pony").unwrap_err();
        assert!(err.contains("(sdxl) is not installed"), "{err}");
        // SD 1.5 is not part of the SDXL family.
        let err = file("sd15-only", "sdxl").unwrap_err();
        assert!(err.contains("no variant that runs on arch 'sdxl'"), "{err}");

        let _ = fs::remove_dir_all(&root);
    }

    fn save_args(default: f64, min: f64, max: f64) -> SaveUserLoraArgs {
        serde_json::from_value(json!({
            "id": "detail-boost",
            "name": "Detail boost",
            "defaultStrength": default,
            "strengthMin": min,
            "strengthMax": max,
            "variants": [{ "arch": "flux", "filename": "d.safetensors", "triggerWords": ["dtl"] }],
            "createNew": true,
        }))
        .unwrap()
    }

    #[test]
    fn save_refuses_strengths_outside_their_range() {
        assert!(validate_save_args(&save_args(1.0, 0.0, 2.0)).is_ok());
        assert!(validate_save_args(&save_args(-3.0, -3.0, 10.0)).is_ok());
        let err = validate_save_args(&save_args(1.0, 2.0, 0.0)).unwrap_err();
        assert!(
            err.contains("strengthMin (2) must not be above strengthMax (0)"),
            "{err}"
        );
        let err = validate_save_args(&save_args(5.0, 0.0, 2.0)).unwrap_err();
        assert!(err.contains("defaultStrength (5) must be between"), "{err}");
        // Variant trigger words reach the save args.
        assert_eq!(
            save_args(1.0, 0.0, 2.0).variants[0].trigger_words,
            vec!["dtl"]
        );
    }
}
