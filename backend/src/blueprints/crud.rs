use crate::ipc::{BlueprintsUpdated, CatalogOrigin};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use tauri_specta::Event;

use crate::download;
use crate::media::MediaCategory;
use crate::model_assets::InstalledModels;
use crate::providers::{self, ProviderKind, ResolvedModelUrl};
use crate::recipe::RecipeArch;
use crate::user_packs;

use super::choice;
use super::install::{model_is_ready, validate_model_paths, validate_model_paths_allow_empty_url};
use super::paths::{
    official_dir, path_for_asset_protocol, split_ref, user_dir, validate_blueprint_id,
};
use super::types::{
    BlueprintDetail, BlueprintModelInfo, FileNeeds, LicenseAcceptance, ManifestFile, ModelEntry,
    RecipeCapabilities, UninstallSummary,
};

/// Blueprint detail from disk. Never touches the network: a model's gated flag comes from the
/// manifest or from earlier probes (cached), because this runs while queueing a generate, for
/// GPU queue chip labels and for history labels.
///
/// `blueprint_id` is a list id: a plain id (Mine first, then Official) or `official@<id>`.
/// The detail keeps that id so callers can match it back to the list.
pub fn get_detail(app: &AppHandle, blueprint_id: &str) -> Result<BlueprintDetail, String> {
    let Located {
        dir,
        manifest,
        source,
    } = locate(app, blueprint_id)?;
    let installed = InstalledModels::load(app)?;
    let models_ready = manifest
        .models
        .iter()
        .filter(|m| model_is_ready(m, &installed))
        .count();

    let models: Vec<BlueprintModelInfo> = manifest
        .models
        .iter()
        .map(|m| {
            let gated = m.is_gated() || download::url_is_gated_cached(&m.url);
            BlueprintModelInfo {
                filename: m.filename.clone(),
                path: m.path.clone(),
                url: m.url.clone(),
                sha256: m.sha256.clone(),
                gated,
                role: m.role.clone(),
                ready: model_is_ready(m, &installed),
                acceptance: m.acceptance.as_ref().map(LicenseAcceptance::gate),
            }
        })
        .collect();

    Ok(BlueprintDetail {
        id: blueprint_id.to_string(),
        name: manifest.name.clone(),
        category: manifest.category,
        description: manifest.description.clone(),
        runtime: manifest.runtime.clone(),
        minimum_vram_gb: manifest.minimum_vram_gb,
        model_count: manifest.models.len() as u32,
        models_ready: models_ready as u32,
        controls: crate::recipe::synthetic_controls(&manifest),
        flow_type: manifest.flow_type.clone(),
        arch: manifest.arch.clone(),
        capabilities: manifest.capabilities.clone(),
        source,
        sampler: manifest.sampler.clone(),
        scheduler: manifest.scheduler.clone(),
        models,
        defaults: manifest.defaults.clone(),
        thumbnail_path: crate::thumbnails::find_in_dir(&dir).map(path_for_asset_protocol),
        license: manifest.license.clone(),
        size_caps: crate::recipe::manifest_size_caps(&manifest),
    })
}

/// Write or replace the user blueprint thumbnail. Only the Mine folder is touched, so this
/// works even when an Official Blueprint shares the id.
pub fn set_user_blueprint_thumbnail(
    app: &AppHandle,
    id: &str,
    bytes: &[u8],
) -> Result<String, String> {
    let dir = existing_user_pack(app, id)?;
    let path = crate::thumbnails::write_in_dir(&dir, bytes)?;
    let _ = BlueprintsUpdated(id.to_string()).emit(app);
    Ok(path_for_asset_protocol(path))
}

/// Remove the user blueprint thumbnail. Only the Mine folder is touched.
pub fn clear_user_blueprint_thumbnail(app: &AppHandle, id: &str) -> Result<(), String> {
    let dir = existing_user_pack(app, id)?;
    crate::thumbnails::clear_in_dir(&dir)?;
    let _ = BlueprintsUpdated(id.to_string()).emit(app);
    Ok(())
}

/// The Mine folder for `id`, which must already hold a manifest.
fn existing_user_pack(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
    validate_blueprint_id(id)?;
    let dir = user_dir(app)?.join(id);
    if !dir.join("manifest.json").is_file() {
        return Err(format!("User blueprint not found: {id}"));
    }
    Ok(dir)
}

/// Load a Blueprint manifest by list id (see [`get_detail`]).
pub(crate) fn load_manifest(
    app: &AppHandle,
    blueprint_id: &str,
) -> Result<(PathBuf, ManifestFile), String> {
    let found = locate(app, blueprint_id)?;
    Ok((found.dir, found.manifest))
}

/// A Blueprint found on disk, with the side it came from.
pub(crate) struct Located {
    pub(crate) dir: PathBuf,
    pub(crate) manifest: ManifestFile,
    /// Official or Mine.
    pub(crate) source: CatalogOrigin,
}

/// Find a Blueprint by list id (see [`locate_in`]) in the app's Mine and Official folders,
/// each model pointed at the file this machine uses ([`choice::choose_for_machine`]): install,
/// readiness, generate and Uninstall all see the same pick.
///
/// # Errors
/// The id is invalid, or no folder holds a valid manifest for it.
pub(crate) fn locate(app: &AppHandle, blueprint_id: &str) -> Result<Located, String> {
    let user = user_dir(app).ok();
    let official = official_dir(app).ok();
    let mut found = locate_in(user.as_deref(), official.as_deref(), blueprint_id)?;
    if found
        .manifest
        .models
        .iter()
        .any(|m| !m.alternatives.is_empty())
    {
        let installed = InstalledModels::load(app).ok();
        choice::choose_for_machine(app, [&mut found.manifest], installed.as_ref());
    }
    Ok(found)
}

/// Find a Blueprint by list id: Mine first, then Official; `official@<id>` only looks
/// at Official. A folder whose manifest fails [`read_manifest`] is skipped exactly like
/// the list skips it, so a plain id falls through to the Official copy the list shows.
pub(crate) fn locate_in(
    user: Option<&Path>,
    official: Option<&Path>,
    blueprint_id: &str,
) -> Result<Located, String> {
    let (id, official_only) = split_ref(blueprint_id);
    validate_blueprint_id(id)?;
    let user = if official_only { None } else { user };
    let mut first_error = None;
    for (root, source) in [
        (user, CatalogOrigin::Mine),
        (official, CatalogOrigin::Official),
    ] {
        let Some(root) = root else { continue };
        let dir = root.join(id);
        if !dir.join("manifest.json").is_file() {
            continue;
        }
        match read_manifest(&dir, id) {
            Ok(mut manifest) => {
                if source == CatalogOrigin::Mine {
                    manifest.drop_official_only();
                }
                return Ok(Located {
                    dir,
                    manifest,
                    source,
                });
            }
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| format!("Blueprint not found: {blueprint_id}")))
}

/// Read and check `<dir>/manifest.json` for the Blueprint folder `id`. The list and every
/// load use this one check, so a pack the list shows can always be opened, run and deleted.
///
/// # Errors
/// The id is not a valid folder name or is a `_template`, the manifest can't be read or
/// parsed, its id doesn't match the folder, or it has no `arch` (not a recipe Blueprint).
pub(crate) fn read_manifest(dir: &Path, id: &str) -> Result<ManifestFile, String> {
    validate_blueprint_id(id)?;
    if id.starts_with('_') {
        return Err(format!("'{id}' is a template folder, not a Blueprint"));
    }
    let raw = fs::read_to_string(dir.join("manifest.json"))
        .map_err(|e| format!("Blueprint '{id}': could not read manifest.json ({e})"))?;
    let mut manifest: ManifestFile = serde_json::from_str(&raw)
        .map_err(|e| format!("Blueprint '{id}': invalid manifest.json ({e})"))?;
    if manifest.id != id {
        return Err(format!(
            "manifest id '{}' does not match folder '{id}'",
            manifest.id
        ));
    }
    if manifest.arch.trim().is_empty() {
        return Err(format!(
            "Blueprint '{id}' is missing arch - only recipe blueprints are supported"
        ));
    }
    // An alias (`sd3`) names the same arch as its id (`sd3.5`). Hand every reader the id,
    // so the Creator form, arch labels and LoRA variant matching never see the alias.
    if let Some(arch) = RecipeArch::parse(manifest.arch.trim()) {
        manifest.arch = arch.as_str().to_string();
    }
    for model in &manifest.models {
        check_alternatives(id, model)?;
        for file in model.every_file() {
            if let Some(sha256) = &file.sha256 {
                // A malformed pin would fail every download of the file; say so at load.
                if !crate::download::is_sha256_hex(sha256.trim()) {
                    return Err(format!(
                        "Blueprint '{id}': model '{}' has an invalid sha256 (want 64 hex digits)",
                        file.filename
                    ));
                }
            }
        }
    }
    Ok(manifest)
}

/// Check `model`'s smaller alternatives: each downloads a file of its own (a URL and a name
/// unlike the standard file's) and names the cards it is for.
fn check_alternatives(id: &str, model: &ModelEntry) -> Result<(), String> {
    for alt in &model.alternatives {
        let label = &alt.filename;
        if alt.url.trim().is_empty() {
            return Err(format!(
                "Blueprint '{id}': alternative '{label}' has no download url"
            ));
        }
        if alt.needs == FileNeeds::Any {
            return Err(format!(
                "Blueprint '{id}': alternative '{label}' must say which cards it needs"
            ));
        }
        if alt.filename == model.filename
            || model
                .alternatives
                .iter()
                .filter(|other| other.filename == alt.filename)
                .count()
                > 1
        {
            return Err(format!(
                "Blueprint '{id}': alternative '{label}' reuses a file name of its model"
            ));
        }
    }
    Ok(())
}

/// Save a user recipe blueprint. Never writes to Official, and never starts a Mine copy of
/// an Official id (an existing Mine pack stays editable; see `save_target`).
/// With `create_new`, also refuses any id already used by another pack (ignoring case),
/// so saving a new blueprint never overwrites an existing one.
/// Does not write `controls` or `workflow.api.json` - UI controls are synthesized from `arch`.
#[allow(clippy::too_many_arguments)]
pub fn save_user_blueprint(
    app: &AppHandle,
    id: &str,
    name: &str,
    category: MediaCategory,
    description: &str,
    runtime: &str,
    models: Vec<ModelEntry>,
    flow_type: &str,
    arch: &str,
    sampler: &str,
    scheduler: &str,
    capabilities: RecipeCapabilities,
    defaults: serde_json::Map<String, serde_json::Value>,
    create_new: bool,
) -> Result<PathBuf, String> {
    validate_blueprint_id(id)?;
    if name.trim().is_empty() {
        return Err("name is required".into());
    }
    if arch.trim().is_empty() {
        return Err("arch is required (recipe blueprint)".into());
    }
    let user = user_dir(app)?;
    let official = official_dir(app).ok();
    // Check before resolving model URLs so a taken id fails fast.
    let dir = save_target(&user, official.as_deref(), id, create_new)?;
    let recipe_arch = RecipeArch::parse(arch.trim());
    let mut models = models;
    for model in &mut models {
        // Official-only config: a Blueprint the user saves never carries it.
        model.acceptance = None;
        model.alternatives.clear();
        if create_new {
            // New Creator packs always ship downloadable model URLs.
            validate_model_paths(model)?;
        } else {
            // An edit may send back a local-only model (no URL) that was hand-added to
            // the pack: keep it as it is instead of refusing the whole save.
            validate_model_paths_allow_empty_url(model)?;
            if model.url.trim().is_empty() {
                continue;
            }
        }
        pin_model_url(model, recipe_arch)?;
        // Re-probe anonymously so the flag stays correct even if the UI skipped it. When
        // the check gets no answer (offline), keep the flag the UI sent.
        model.gated = download::url_is_gated(&model.url).unwrap_or(model.gated);
    }
    // Keep any new gated answers for the next start.
    super::cache::save_probe_caches(app);

    // Editing replaces only these keys; anything else in the saved manifest (hand-added
    // fields) is kept by `write_manifest`.
    let manifest = serde_json::json!({
        "id": id,
        "name": name.trim(),
        "category": category.as_str(),
        "description": description,
        "runtime": if runtime.trim().is_empty() { "comfyui" } else { runtime.trim() },
        "flowType": if flow_type.trim().is_empty() { "txt2img" } else { flow_type.trim() },
        "arch": arch.trim(),
        "sampler": sampler,
        "scheduler": scheduler,
        "capabilities": capabilities,
        "defaults": defaults,
        "models": models,
    });
    user_packs::write_manifest("Blueprint", &dir, &manifest, create_new)?;

    // Remove legacy workflow file if present from an older save.
    let legacy = dir.join("workflow.api.json");
    if legacy.is_file() {
        let _ = fs::remove_file(&legacy);
    }

    let _ = BlueprintsUpdated(id.to_string()).emit(app);
    Ok(dir)
}

/// Point `model` at the file it will really download, then clean its URL for storage.
///
/// A CivitAI link is stored as its version-pinned download URL: a model page would fetch
/// whatever is newest at install time (maybe built for another base model) under the old
/// filename. With `arch`, a model page pins to its newest version for that arch. A Hugging
/// Face branch link (`resolve/main/…`) is stored at the commit the branch names now.
///
/// # Errors
/// A CivitAI model page could not be pinned to a version (the CivitAI error is passed
/// through). A link that already names its file is kept when resolving fails.
fn pin_model_url(model: &mut ModelEntry, arch: Option<RecipeArch>) -> Result<(), String> {
    match providers::resolve_for_arch(&model.url, arch) {
        Ok(resolved) => apply_resolved(model, resolved),
        Err(e) if providers::needs_version_pin(&model.url) => {
            let label = if model.role.is_empty() {
                &model.filename
            } else {
                &model.role
            };
            return Err(format!("{label}: {e}"));
        }
        Err(_) => {}
    }
    model.url = providers::sanitize_url_for_storage(&model.url);
    // A Hugging Face branch link serves whatever was uploaded last: store the commit the
    // branch names now, as Official links do. When Hugging Face can't be asked, the link
    // is kept and pinned on a later save.
    match providers::hf_commit_link(&model.url) {
        Ok(Some(pinned)) => model.url = pinned,
        Ok(None) => {}
        Err(e) => log::warn!("{}: saved {} unpinned: {e}", model.role, model.url),
    }
    Ok(())
}

/// Take the resolved filename (always for CivitAI, else only when the entry has no usable
/// one) and, for CivitAI, the version-pinned download URL.
fn apply_resolved(model: &mut ModelEntry, resolved: ResolvedModelUrl) {
    let civitai = resolved.provider == Some(ProviderKind::CivitAi);
    if let Some(name) = resolved.filename.filter(|n| !n.is_empty()) {
        if model.filename.trim().is_empty() || !model.filename.contains('.') || civitai {
            model.filename = name;
        }
    }
    if civitai && !resolved.download_url.is_empty() {
        model.url = resolved.download_url;
    }
}

/// Folder a user blueprint save writes to. A new blueprint (`create_new`) refuses any id
/// already in use, ignoring case. An edit saves its Mine pack in place, even when a later
/// Official Blueprint took the same id; it may not start a Mine copy of an Official id.
fn save_target(
    user: &Path,
    official: Option<&Path>,
    id: &str,
    create_new: bool,
) -> Result<PathBuf, String> {
    if create_new {
        user_packs::ensure_new_id("Blueprint", id, user, official)?;
    } else if !user.join(id).join("manifest.json").is_file()
        && official.is_some_and(|d| d.join(id).join("manifest.json").is_file())
    {
        return Err(format!(
            "id '{id}' is reserved by an Official blueprint - choose another id"
        ));
    }
    Ok(user.join(id))
}

/// Delete a Mine Blueprint: first its model files that nothing else needs (refused while
/// it is in use, see [`super::uninstall_models`]), then its folder. Returns what happened
/// to the model files.
///
/// # Errors
/// When the pack is not found, removal is refused, or the folder can't be deleted.
pub fn delete_user_blueprint(app: &AppHandle, id: &str) -> Result<UninstallSummary, String> {
    validate_blueprint_id(id)?;
    let dir = user_dir(app)?.join(id);
    if !dir.is_dir() {
        return Err(format!("User blueprint not found: {id}"));
    }
    // Remove weights while this pack still exists, so it is the target and not a protector.
    let summary = super::uninstall::uninstall_models(app, id)?;
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    let _ = BlueprintsUpdated(id.to_string()).emit(app);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_packs::tests::{add_pack, temp_root};

    fn entry(url: &str, filename: &str) -> ModelEntry {
        ModelEntry {
            filename: filename.into(),
            path: "checkpoints".into(),
            url: url.into(),
            sha256: None,
            gated: false,
            role: "checkpoint".into(),
            acceptance: None,
            alternatives: Vec::new(),
        }
    }

    fn resolved(provider: ProviderKind, download_url: &str, filename: &str) -> ResolvedModelUrl {
        ResolvedModelUrl {
            provider: Some(provider),
            source_url: String::new(),
            download_url: download_url.into(),
            filename: Some(filename.into()),
            requires_auth: false,
        }
    }

    #[test]
    fn civitai_models_are_saved_with_the_version_pinned_download_url() {
        let mut model = entry("https://civitai.com/models/1/my-model", "");
        apply_resolved(
            &mut model,
            resolved(
                ProviderKind::CivitAi,
                "https://civitai.com/api/download/models/42",
                "my-model-v3.safetensors",
            ),
        );
        assert_eq!(model.url, "https://civitai.com/api/download/models/42");
        assert_eq!(model.filename, "my-model-v3.safetensors");
    }

    #[test]
    fn other_links_keep_their_url_and_a_usable_filename() {
        let url = "https://huggingface.co/org/repo/resolve/main/model.safetensors";
        let mut model = entry(url, "renamed.safetensors");
        apply_resolved(
            &mut model,
            resolved(ProviderKind::HuggingFace, url, "model.safetensors"),
        );
        assert_eq!(model.url, url);
        assert_eq!(model.filename, "renamed.safetensors");

        let mut model = entry(url, "");
        apply_resolved(
            &mut model,
            resolved(ProviderKind::HuggingFace, url, "model.safetensors"),
        );
        assert_eq!(model.filename, "model.safetensors");
    }

    #[test]
    fn a_model_page_that_cannot_be_pinned_is_not_saved() {
        // No network is needed to refuse it: the link is not CivitAI's model page shape.
        let mut model = entry("https://civitai.com/user/someone", "x.safetensors");
        let err = pin_model_url(&mut model, Some(RecipeArch::Sdxl)).unwrap_err();
        assert!(err.starts_with("checkpoint: "), "{err}");
        assert_eq!(model.url, "https://civitai.com/user/someone");
    }

    #[test]
    fn new_blueprint_refuses_taken_id_and_suggests_a_free_one() {
        let root = temp_root("bp-save-target");
        let (user, official) = (root.join("user"), root.join("official"));
        add_pack(&user, "my-flux");
        add_pack(&official, "z-image-turbo");

        let err = save_target(&user, Some(&official), "my-flux", true).unwrap_err();
        assert!(err.contains("'my-flux' already exists"), "{err}");
        assert!(err.contains("'my-flux-2'"), "{err}");

        // Same folder on Windows/macOS: case-only differences are taken too.
        add_pack(&user, "Old-Pack");
        let err = save_target(&user, Some(&official), "old-pack", true).unwrap_err();
        assert!(err.contains("'Old-Pack' already exists"), "{err}");

        let err = save_target(&user, Some(&official), "z-image-turbo", true).unwrap_err();
        assert!(err.contains("Official Blueprint"), "{err}");

        // Capital letters are refused for new ids.
        assert!(save_target(&user, Some(&official), "My-New", true).is_err());

        let dir = save_target(&user, Some(&official), "my-flux-2", true).unwrap();
        assert_eq!(dir, user.join("my-flux-2"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn editing_a_blueprint_saves_in_place_but_never_over_official() {
        let root = temp_root("bp-save-edit");
        let (user, official) = (root.join("user"), root.join("official"));
        add_pack(&user, "my-flux");
        add_pack(&official, "z-image-turbo");

        let dir = save_target(&user, Some(&official), "my-flux", false).unwrap();
        assert_eq!(dir, user.join("my-flux"));
        assert!(save_target(&user, Some(&official), "z-image-turbo", false).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mine_pack_stays_editable_after_an_official_one_takes_its_id() {
        let root = temp_root("bp-save-shadowed");
        let (user, official) = (root.join("user"), root.join("official"));
        add_pack(&user, "flux-dev");
        // An app update ships an Official Blueprint with the same id.
        add_pack(&official, "flux-dev");

        let dir = save_target(&user, Some(&official), "flux-dev", false).unwrap();
        assert_eq!(dir, user.join("flux-dev"));
        // Still no way to create a new pack with that id.
        assert!(save_target(&user, Some(&official), "flux-dev", true).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_malformed_sha256_is_refused_at_load() {
        let root = temp_root("bp-bad-sha");
        let dir = root.join("pack");
        fs::create_dir_all(&dir).unwrap();
        let manifest = |sha: &str| {
            serde_json::json!({
                "id": "pack", "name": "Pack", "category": "image",
                "runtime": "comfyui", "arch": "flux",
                "models": [{
                    "role": "vae", "path": "vae", "filename": "ae.safetensors",
                    "url": "https://example.com/ae.safetensors", "sha256": sha,
                }],
            })
            .to_string()
        };
        fs::write(dir.join("manifest.json"), manifest("not-a-hash")).unwrap();
        let err = read_manifest(&dir, "pack").unwrap_err();
        assert!(
            err.contains("model 'ae.safetensors' has an invalid sha256"),
            "{err}"
        );

        fs::write(dir.join("manifest.json"), manifest(&"ab".repeat(32))).unwrap();
        let m = read_manifest(&dir, "pack").unwrap();
        assert_eq!(
            m.models[0].sha256.as_deref(),
            Some("ab".repeat(32).as_str())
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_alternative_must_download_its_own_file_for_named_cards() {
        let root = temp_root("bp-bad-alternative");
        let dir = root.join("pack");
        fs::create_dir_all(&dir).unwrap();
        let write = |alternative: serde_json::Value| {
            let manifest = serde_json::json!({
                "id": "pack", "name": "Pack", "category": "image",
                "runtime": "comfyui", "arch": "z-image",
                "models": [{
                    "role": "unet", "path": "diffusion_models",
                    "filename": "model_bf16.safetensors",
                    "url": "https://example.com/bf16.safetensors",
                    "alternatives": [alternative],
                }],
            });
            fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
        };
        let int8 = |filename: &str, url: &str, needs: &str| serde_json::json!({ "filename": filename, "url": url, "needs": needs });

        write(int8(
            "model_int8.safetensors",
            "https://example.com/int8",
            "nvidiaRtx20",
        ));
        let m = read_manifest(&dir, "pack").unwrap();
        assert_eq!(m.models[0].alternatives[0].needs, FileNeeds::NvidiaRtx20);

        for (alternative, says) in [
            (
                int8("model_int8.safetensors", " ", "nvidiaRtx20"),
                "has no download url",
            ),
            (
                int8("model_int8.safetensors", "https://example.com/int8", "any"),
                "must say which cards it needs",
            ),
            (
                int8(
                    "model_bf16.safetensors",
                    "https://example.com/int8",
                    "nvidiaRtx20",
                ),
                "reuses a file name",
            ),
            (
                serde_json::json!({
                    "filename": "model_int8.safetensors",
                    "url": "https://example.com/int8",
                    "needs": "nvidiaRtx20",
                    "sha256": "nope",
                }),
                "invalid sha256",
            ),
        ] {
            write(alternative);
            let err = read_manifest(&dir, "pack").unwrap_err();
            assert!(err.contains(says), "{err}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_blueprint_the_user_adds_has_no_alternatives() {
        let root = temp_root("bp-mine-alternatives");
        let user = root.join("user");
        let dir = user.join("pack");
        fs::create_dir_all(&dir).unwrap();
        let manifest = serde_json::json!({
            "id": "pack", "name": "Pack", "category": "image",
            "runtime": "comfyui", "arch": "z-image",
            "models": [{
                "role": "unet", "path": "diffusion_models",
                "filename": "model_bf16.safetensors",
                "url": "https://example.com/bf16.safetensors",
                "alternatives": [{
                    "filename": "model_int8.safetensors",
                    "url": "https://example.com/int8",
                    "needs": "nvidiaRtx20",
                }],
            }],
        });
        fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
        let found = locate_in(Some(&user), None, "pack").unwrap();
        assert_eq!(found.source, CatalogOrigin::Mine);
        assert!(found.manifest.models[0].alternatives.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_hand_added_size_is_kept_on_a_mine_blueprint_and_through_a_creator_save() {
        use crate::blueprints::ManifestSize;
        use crate::recipe::{manifest_size_caps, SizeCaps};
        let root = temp_root("bp-mine-size");
        let user = root.join("user");
        let dir = user.join("pack");
        fs::create_dir_all(&dir).unwrap();
        let manifest = serde_json::json!({
            "id": "pack", "name": "Pack", "category": "image",
            "runtime": "comfyui", "arch": "sdxl",
            "size": { "maxMegapixels": 2.0, "maxSide": 2048 },
        });
        fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
        let own = SizeCaps {
            max_megapixels: 2.0,
            max_side: 2048,
            // Left out: the arch's.
            step: 64,
        };
        // Not Official-only: a Blueprint the user adds keeps it.
        let found = locate_in(Some(&user), None, "pack").unwrap();
        assert_eq!(found.source, CatalogOrigin::Mine);
        assert_eq!(
            found.manifest.size,
            Some(ManifestSize {
                max_megapixels: Some(2.0),
                max_side: Some(2048),
                step: None,
            })
        );
        assert_eq!(manifest_size_caps(&found.manifest), own);

        // A Creator save sends only the keys it knows; the hand-added size stays.
        let creator = serde_json::json!({
            "id": "pack", "name": "Pack renamed", "category": "image",
            "runtime": "comfyui", "flowType": "txt2img", "arch": "sdxl",
            "sampler": "", "scheduler": "", "capabilities": {}, "defaults": {}, "models": [],
        });
        user_packs::write_manifest("Blueprint", &dir, &creator, false).unwrap();
        let saved = read_manifest(&dir, "pack").unwrap();
        assert_eq!(saved.name, "Pack renamed");
        assert_eq!(manifest_size_caps(&saved), own);

        // Without one, a Mine Blueprint gets its arch's caps.
        fs::write(
            dir.join("manifest.json"),
            serde_json::json!({
                "id": "pack", "name": "Pack", "category": "image",
                "runtime": "comfyui", "arch": "krea2",
            })
            .to_string(),
        )
        .unwrap();
        let bare = locate_in(Some(&user), None, "pack").unwrap().manifest;
        assert_eq!(manifest_size_caps(&bare).max_side, 1024);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_arch_alias_loads_as_its_canonical_id() {
        let root = temp_root("bp-arch-alias");
        let dir = root.join("pack");
        fs::create_dir_all(&dir).unwrap();
        let manifest = |arch: &str| {
            serde_json::json!({
                "id": "pack", "name": "Pack", "category": "image",
                "runtime": "comfyui", "arch": arch,
            })
            .to_string()
        };
        fs::write(dir.join("manifest.json"), manifest("sd3")).unwrap();
        assert_eq!(read_manifest(&dir, "pack").unwrap().arch, "sd3.5");

        // An arch this build doesn't know is left as written (the compiler reports it).
        fs::write(dir.join("manifest.json"), manifest("future-arch")).unwrap();
        assert_eq!(read_manifest(&dir, "pack").unwrap().arch, "future-arch");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn official_ref_only_loads_the_official_copy() {
        let root = temp_root("bp-locate-ref");
        let (user, official) = (root.join("user"), root.join("official"));
        for (side, name) in [(&user, "Mine"), (&official, "Official")] {
            let dir = side.join("flux-dev");
            fs::create_dir_all(&dir).unwrap();
            let manifest = serde_json::json!({
                "id": "flux-dev", "name": name, "category": "image",
                "runtime": "comfyui", "arch": "flux",
            });
            fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
        }

        let mine = locate_in(Some(&user), Some(&official), "flux-dev").unwrap();
        assert_eq!(
            (mine.source, mine.manifest.name.as_str()),
            (CatalogOrigin::Mine, "Mine")
        );
        let theirs = locate_in(Some(&user), Some(&official), "official@flux-dev").unwrap();
        assert_eq!(
            (theirs.source, theirs.manifest.name.as_str()),
            (CatalogOrigin::Official, "Official")
        );
        assert!(locate_in(Some(&user), Some(&official), "official@../x").is_err());
        assert!(locate_in(Some(&user), Some(&official), "missing").is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
