//! User LoRA CRUD and generate-time stack resolution.

use crate::blueprints::UninstallSummary;
use crate::ipc::{CatalogOrigin, LorasUpdated};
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
    get_lora, load_manifest, official_dir, resolve_model_page, user_dir, validate_id, validate_ref,
    validate_variant, variant_for_model, variant_ready,
};
use super::types::{
    check_strength_range, LoraManifestFile, LoraPack, LoraVariant, SaveUserLoraArgs,
};

/// Save a user LoRA pack. With `args.create_new`, an id already used by another
/// pack (ignoring case) is refused instead of overwritten. An edit saves the Mine pack in
/// place, even when an Official pack took the same id later.
///
/// Every CivitAI model-page link is pinned to one version for its variant's arch, and
/// every Hugging Face branch link to the commit it names now, before it is written (see
/// [`pin_variant_url`]), including links that were hand-edited into the manifest and sent
/// back unchanged. A variant sent back unchanged keeps its saved `sha256` (see
/// [`keep_saved_checksum`]).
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
    let saved = if args.create_new {
        Vec::new()
    } else {
        saved_variants(&dir)
    };
    for v in &mut args.variants {
        // Compared before pinning: the checksum belongs to the link that was saved.
        keep_saved_checksum(v, &saved);
        pin_variant_url(
            v,
            providers::resolve_lora_for_arch,
            providers::hf_commit_link,
        )?;
        // The pinned file name comes from CivitAI: check it like a typed one.
        validate_variant(v)?;
    }

    let variants: Vec<Value> = args.variants.iter().map(variant_json).collect();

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

/// One variant as the manifest stores it.
fn variant_json(v: &LoraVariant) -> Value {
    let mut variant = json!({
        "arch": v.arch,
        "filename": v.filename,
        "path": if v.path.trim().is_empty() { "loras" } else { v.path.trim() },
        "url": providers::sanitize_url_for_storage(&v.url),
    });
    if let Some(sha256) = v.sha256.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        variant["sha256"] = json!(sha256);
    }
    if !v.trigger_words.is_empty() {
        variant["triggerWords"] = json!(v.trigger_words);
    }
    variant
}

/// The variants saved in `dir`'s manifest, or none when it can't be read. Only used to
/// carry their checksums over (see [`keep_saved_checksum`]).
fn saved_variants(dir: &Path) -> Vec<LoraVariant> {
    #[derive(serde::Deserialize)]
    struct Saved {
        #[serde(default)]
        variants: Vec<LoraVariant>,
    }
    fs::read_to_string(dir.join("manifest.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Saved>(&raw).ok())
        .map(|saved| saved.variants)
        .unwrap_or_default()
}

/// Give `v` the `sha256` of its saved variant when it comes back unchanged: same arch,
/// link and file name. The Creator never shows checksums, so without this a hand-added
/// one was lost on every save. A changed link or file name drops it, since it described
/// the old file. A checksum `v` already carries is kept.
fn keep_saved_checksum(v: &mut LoraVariant, saved: &[LoraVariant]) {
    if v.sha256.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        return;
    }
    v.sha256 = saved
        .iter()
        .find(|s| s.arch == v.arch && s.url.trim() == v.url.trim() && s.filename == v.filename)
        .and_then(|s| s.sha256.clone())
        .filter(|s| crate::download::is_sha256_hex(s.trim()));
}

/// Refuse a save the list would later skip: bad id or variant, no name, no variants, a
/// malformed checksum, or strengths outside their own range.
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
        if let Some(sha256) = v.sha256.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if !crate::download::is_sha256_hex(sha256) {
                return Err(format!(
                    "the {} variant has an invalid sha256 (want 64 hex digits)",
                    v.arch
                ));
            }
        }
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

/// Point `v` at one exact file before it is saved.
///
/// - A bare CivitAI model page fetches whatever is newest at install time (maybe built
///   for another base model) under the old file name, so `resolve` turns it into the
///   newest version that runs on the variant's arch (see [`resolve_model_page`]), stored
///   as that version's download link and file name.
/// - A Hugging Face branch link (`resolve/main/…`) serves whatever was uploaded last, so
///   `commit_link` moves it to the commit the branch names now, as Official links are.
///   When Hugging Face can't be asked, the link is saved as it is and pinned on a later
///   save, so editing offline still works.
///
/// Other links (a CivitAI version or download link, a commit link, a direct URL) are left
/// as they are, with no network call.
///
/// # Errors
/// A CivitAI page could not be pinned; the error names the variant's arch and passes the
/// CivitAI error through.
fn pin_variant_url(
    v: &mut LoraVariant,
    resolve: impl FnOnce(&str, Option<RecipeArch>) -> Result<ResolvedModelUrl, String>,
    commit_link: impl FnOnce(&str) -> Result<Option<String>, String>,
) -> Result<(), String> {
    if let Some(resolved) = resolve_model_page(v, resolve)? {
        v.url = resolved.download_url.trim().to_string();
        if let Some(name) = resolved.filename.filter(|n| !n.trim().is_empty()) {
            v.filename = name.trim().to_string();
        }
        return Ok(());
    }
    match commit_link(&v.url) {
        Ok(Some(pinned)) => v.url = pinned,
        Ok(None) => {}
        Err(e) => log::warn!("{} variant: saved {} unpinned: {e}", v.arch, v.url),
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

pub fn set_user_lora_thumbnail(app: &AppHandle, id: &str, bytes: &[u8]) -> Result<String, String> {
    validate_id(id)?;
    let dir = user_dir(app)?.join(id);
    if !dir.join("manifest.json").is_file() {
        return Err(format!("User LoRA not found: {id}"));
    }
    let path = crate::thumbnails::write_in_dir(&dir, bytes)?;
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

/// The Blueprint a LoRA stack runs on.
#[derive(Debug, Clone, Copy)]
pub struct StackTarget<'a> {
    /// The Blueprint's arch: each LoRA loads its file for it.
    pub arch: &'a str,
    /// The Blueprint's id when it is an Official Blueprint, else `None`. An Official LoRA
    /// pack is a helper that only runs on the Official Blueprints its `helperFor` names.
    pub official_blueprint: Option<&'a str>,
}

impl<'a> StackTarget<'a> {
    /// The target for the Blueprint `manifest`, found on the `source` side.
    pub(crate) fn of(manifest: &'a crate::blueprints::ManifestFile, source: CatalogOrigin) -> Self {
        Self {
            arch: &manifest.arch,
            official_blueprint: (source == CatalogOrigin::Official).then_some(manifest.id.as_str()),
        }
    }
}

/// Resolve User Mode `loras: [{id, strength}]` into compiler input
/// `[{id, filename, strength}]` (id kept for gallery reuse).
/// Errors if a pack/variant is missing, the file is not on disk, or an Official helper LoRA
/// is sent to a Blueprint it isn't a helper for.
pub fn resolve_stack_for_generate(
    app: &AppHandle,
    target: StackTarget<'_>,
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
    let resolved = resolve_stack(items, target.arch, &installed, |id| {
        load_for_stack(app, id, target)
    })?;
    values.insert("loras".into(), Value::Array(resolved));
    Ok(())
}

/// Error unless every LoRA in `values.loras` has its file for `target` installed (the same
/// rules as [`resolve_stack_for_generate`]), so a generate that would fail is refused when
/// it is queued instead of after waiting its turn.
pub fn check_stack_for_generate(
    app: &AppHandle,
    target: StackTarget<'_>,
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
    resolve_stack(items, target.arch, &installed, |id| {
        load_for_stack(app, id, target)
    })
    .map(|_| ())
}

/// The manifest of pack `id` for a stack on `target` (see [`check_helper`]).
fn load_for_stack(
    app: &AppHandle,
    id: &str,
    target: StackTarget<'_>,
) -> Result<LoraManifestFile, String> {
    let (_dir, manifest, source) = load_manifest(app, id)?;
    check_helper(&manifest, source, target.official_blueprint)?;
    Ok(manifest)
}

/// Errors when an Official LoRA pack runs on a Blueprint it isn't a helper for: Official
/// packs only power the feature of the Official Blueprints their `helperFor` names (Qwen
/// Image Edit's 4-step Lightning). The user's own packs run on any Blueprint of their arch.
fn check_helper(
    manifest: &LoraManifestFile,
    source: CatalogOrigin,
    official_blueprint: Option<&str>,
) -> Result<(), String> {
    if source == CatalogOrigin::Mine
        || official_blueprint.is_some_and(|bp| manifest.helper_for.iter().any(|h| h == bp))
    {
        return Ok(());
    }
    Err(format!(
        "{} only works with the Blueprint it comes with ({}) - remove it from the LoRAs",
        manifest.name,
        manifest.helper_for.join(", ")
    ))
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
            // Keep pack id alongside filename so gallery metadata can restore the stack, and
            // the file's pinned hash so exports can name it for Civitai (`Lora hashes`).
            let mut entry = json!({
                "id": id,
                "filename": variant.filename,
                "strength": strength,
            });
            if let Some(sha256) = crate::download::pinned_sha256(variant.sha256.as_deref()) {
                entry["sha256"] = json!(sha256);
            }
            Ok(entry)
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
            license: None,
        }
    }

    #[test]
    fn a_saved_mine_variant_never_keeps_a_license() {
        let mut v = civitai_variant("flux", "https://example.com/a.safetensors", "a.safetensors");
        v.license = Some(crate::catalog_license::APACHE_2_0.to_license());
        let saved = variant_json(&v);
        assert!(saved.get("license").is_none(), "{saved}");
        assert_eq!(saved["filename"], "a.safetensors");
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
        pin_variant_url(&mut v, resolve, no_commit_lookup).unwrap();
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
        pin_variant_url(
            &mut v,
            |_, _| Ok(pinned("https://civitai.com/api/download/models/9", None)),
            no_commit_lookup,
        )
        .unwrap();
        assert_eq!(v.url, "https://civitai.com/api/download/models/9");
        assert_eq!(v.filename, "keep.safetensors");
    }

    /// A version lookup that must not happen.
    fn never_resolve(url: &str, _: Option<RecipeArch>) -> Result<ResolvedModelUrl, String> {
        panic!("no version lookup expected for {url}")
    }

    /// A commit lookup that must not happen.
    fn no_commit_lookup(url: &str) -> Result<Option<String>, String> {
        panic!("no commit lookup expected for {url}")
    }

    #[test]
    fn links_that_name_their_file_are_kept_without_a_version_lookup() {
        for url in [
            "https://civitai.com/api/download/models/42",
            "https://civitai.com/models/7?modelVersionId=42",
            "https://huggingface.co/org/repo/resolve/main/x.safetensors",
            "https://example.com/x.safetensors",
            "",
        ] {
            let mut v = civitai_variant("flux", url, "x.safetensors");
            // The real commit lookup answers `None` for anything but a Hugging Face branch link.
            pin_variant_url(&mut v, never_resolve, |_| Ok(None)).unwrap();
            assert_eq!(v.url, url);
            assert_eq!(v.filename, "x.safetensors");
        }
    }

    #[test]
    fn a_hugging_face_branch_link_is_saved_at_its_commit() {
        let branch = "https://huggingface.co/org/repo/resolve/main/x.safetensors";
        let commit = "https://huggingface.co/org/repo/resolve/45d95c497444bbaebe766e1528792fc9158c0c3a/x.safetensors";
        let mut v = civitai_variant("flux", branch, "x.safetensors");
        pin_variant_url(&mut v, never_resolve, |url| {
            assert_eq!(url, branch);
            Ok(Some(commit.into()))
        })
        .unwrap();
        assert_eq!(v.url, commit);
        assert_eq!(v.filename, "x.safetensors");

        // Offline: saved as typed, pinned on a later save.
        let mut v = civitai_variant("flux", branch, "x.safetensors");
        pin_variant_url(&mut v, never_resolve, |_| Err("offline".into())).unwrap();
        assert_eq!(v.url, branch);
    }

    #[test]
    fn a_model_page_that_cannot_be_pinned_is_not_saved() {
        let mut v = civitai_variant("sdxl", "https://civitai.com/models/7", "x.safetensors");
        let err = pin_variant_url(
            &mut v,
            |_, _| Err("no version of this model is built for sdxl".into()),
            no_commit_lookup,
        )
        .unwrap_err();
        assert!(err.starts_with("sdxl variant: no version"), "{err}");
        assert_eq!(v.url, "https://civitai.com/models/7");

        // A "pin" that is still a model page is no pin.
        let err =
            pin_variant_url(&mut v, |url, _| Ok(pinned(url, None)), no_commit_lookup).unwrap_err();
        assert!(err.contains("did not give a version"), "{err}");
    }

    const SHA: &str = "660c6f5b1abae9dc498ac2d21e1347d2abdb0cf6c0c0c8576cd796491d9a6cdd";

    #[test]
    fn an_unchanged_variant_keeps_its_hand_added_checksum() {
        let root = temp_root("lora-save-sha");
        fs::write(
            root.join("manifest.json"),
            json!({
                "id": "detail",
                "name": "Detail",
                "variants": [
                    {
                        "arch": "flux",
                        "filename": "d.safetensors",
                        "url": "https://civitai.com/api/download/models/1",
                        "sha256": SHA,
                    },
                    {
                        "arch": "sdxl",
                        "filename": "xl.safetensors",
                        "url": "https://civitai.com/api/download/models/2",
                        "sha256": SHA,
                    },
                    {
                        "arch": "pony",
                        "filename": "p.safetensors",
                        "url": "https://civitai.com/api/download/models/3",
                        "sha256": "not-a-hash",
                    },
                ],
            })
            .to_string(),
        )
        .unwrap();
        let saved = saved_variants(&root);
        assert_eq!(saved.len(), 3);
        let kept = |arch: &str, url: &str, filename: &str| {
            let mut v = civitai_variant(arch, url, filename);
            keep_saved_checksum(&mut v, &saved);
            v.sha256
        };

        // Sent back as saved: the checksum stays.
        assert_eq!(
            kept(
                "flux",
                "https://civitai.com/api/download/models/1",
                "d.safetensors"
            )
            .as_deref(),
            Some(SHA)
        );
        // A new link or file name, or another arch: it described the old file.
        assert_eq!(
            kept(
                "sdxl",
                "https://civitai.com/api/download/models/9",
                "xl.safetensors"
            ),
            None
        );
        assert_eq!(
            kept(
                "sdxl",
                "https://civitai.com/api/download/models/2",
                "renamed.safetensors"
            ),
            None
        );
        assert_eq!(
            kept(
                "illustrious",
                "https://civitai.com/api/download/models/2",
                "xl.safetensors"
            ),
            None
        );
        // A malformed saved checksum is not carried over.
        assert_eq!(
            kept(
                "pony",
                "https://civitai.com/api/download/models/3",
                "p.safetensors"
            ),
            None
        );
        // One the save sends wins.
        let mut v = civitai_variant(
            "flux",
            "https://civitai.com/api/download/models/1",
            "d.safetensors",
        );
        let other = "a".repeat(64);
        v.sha256 = Some(other.clone());
        keep_saved_checksum(&mut v, &saved);
        assert_eq!(v.sha256, Some(other));

        // The checksum is written back with the variant.
        let mut v = civitai_variant(
            "flux",
            "https://civitai.com/api/download/models/1",
            "d.safetensors",
        );
        keep_saved_checksum(&mut v, &saved);
        assert_eq!(variant_json(&v)["sha256"], json!(SHA));
        v.sha256 = None;
        assert!(variant_json(&v).get("sha256").is_none());

        // No manifest (or an unreadable one): nothing to carry over.
        assert!(saved_variants(&root.join("missing")).is_empty());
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
    fn stack_entries_carry_the_pinned_hash_of_their_file() {
        let root = temp_root("lora-hash");
        fs::create_dir_all(root.join("loras")).unwrap();
        fs::write(root.join("loras").join("detail.ckpt"), b"weights").unwrap();
        let pinned = |sha256: &str| -> LoraManifestFile {
            serde_json::from_value(json!({
                "id": "detail",
                "name": "Detail",
                "variants": [{ "arch": "flux", "filename": "detail.ckpt", "sha256": sha256 }],
            }))
            .unwrap()
        };
        let resolve = |sha256: &str| {
            resolve_stack(
                &[json!({ "id": "detail", "strength": 1 })],
                "flux",
                &InstalledModels::empty(&root),
                |_| Ok(pinned(sha256)),
            )
            .unwrap()
        };
        assert_eq!(resolve(&"AB".repeat(32))[0]["sha256"], "ab".repeat(32));
        // A pin that is not a SHA-256 is left out, not passed on.
        assert!(resolve("not a hash")[0].get("sha256").is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn official_loras_only_run_on_the_blueprints_they_are_helpers_for() {
        let helper: LoraManifestFile = serde_json::from_value(json!({
            "id": "qwen-edit-lightning",
            "name": "Qwen Image Edit Lightning",
            "helperFor": ["qwen-image-edit-2511"],
            "variants": [{ "arch": "qwen-image", "filename": "lightning.safetensors" }],
        }))
        .unwrap();
        let official = CatalogOrigin::Official;
        assert!(check_helper(&helper, official, Some("qwen-image-edit-2511")).is_ok());
        // Same arch, but not the Blueprint it powers.
        let err = check_helper(&helper, official, Some("qwen-image-2512")).unwrap_err();
        assert!(
            err.contains("Qwen Image Edit Lightning only works with the Blueprint it comes with (qwen-image-edit-2511)"),
            "{err}"
        );
        // A Mine Blueprint is never an Official one, even with the same id.
        assert!(check_helper(&helper, official, None).is_err());
        // An Official pack that names no Blueprint runs nowhere.
        let orphan = flux_pack("old", "old.ckpt");
        assert!(check_helper(&orphan, official, Some("flux-dev")).is_err());
        // The user's own packs run anywhere, whatever their manifest says.
        assert!(check_helper(&helper, CatalogOrigin::Mine, None).is_ok());
        assert!(check_helper(&orphan, CatalogOrigin::Mine, Some("flux-dev")).is_ok());
    }

    #[test]
    fn stack_strength_stays_inside_the_pack_range() {
        let root = temp_root("lora-strength");
        fs::create_dir_all(root.join("loras")).unwrap();
        fs::write(root.join("loras").join("slider.ckpt"), b"weights").unwrap();
        let pack = |min: f64, max: f64| -> LoraManifestFile {
            serde_json::from_value(json!({
                "id": "slider",
                "name": "Slider",
                "defaultStrength": 0.25,
                "strengthMin": min,
                "strengthMax": max,
                "variants": [{ "arch": "flux", "filename": "slider.ckpt" }],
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
            strength(json!({ "id": "slider", "strength": 50 }), -3.0, 10.0),
            Ok(json!(10.0))
        );
        assert_eq!(
            strength(json!({ "id": "slider", "strength": -9.5 }), -3.0, 10.0),
            Ok(json!(-3.0))
        );
        assert_eq!(
            strength(json!({ "id": "slider", "strength": -1.5 }), -3.0, 10.0),
            Ok(json!(-1.5))
        );
        // No strength sent: the pack's default, not a blanket 1.0.
        assert_eq!(
            strength(json!({ "id": "slider" }), -3.0, 10.0),
            Ok(json!(0.25))
        );
        assert_eq!(
            strength(json!({ "id": "slider", "strength": "x" }), 0.5, 2.0),
            Ok(json!(0.5))
        );
        // A pack with no valid strength is an error, not a panic in `clamp`.
        let err = strength(json!({ "id": "slider", "strength": 1 }), 2.0, 1.0).unwrap_err();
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

    #[test]
    fn save_refuses_a_malformed_checksum() {
        let mut args = save_args(1.0, 0.0, 2.0);
        args.variants[0].sha256 = Some(SHA.into());
        assert!(validate_save_args(&args).is_ok());
        args.variants[0].sha256 = Some("abc".into());
        let err = validate_save_args(&args).unwrap_err();
        assert!(err.contains("flux variant has an invalid sha256"), "{err}");
    }
}
