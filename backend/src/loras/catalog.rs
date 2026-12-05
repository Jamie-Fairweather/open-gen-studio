//! LoRA catalog listing and manifest loading.
//!
//! The user's own (Mine) packs are the LoRAs people pick. Official packs (`content/loras`)
//! are only helpers that power a Blueprint feature, offered in the LoRA panel of the
//! Blueprints their `helperFor` names (see [`super::types::LoraManifestFile::helper_for`]).
//!
//! Packs are keyed by origin and id, the same way Blueprints are: when a Mine pack and an
//! Official one share an id, the Mine pack keeps the plain id and the Official copy is
//! listed and loaded as `official@<id>` (see [`crate::user_packs::official_ref`]).

use crate::ipc::CatalogOrigin;
use crate::model_assets::{InstalledModels, KnownFile};
use crate::model_uninstall::{PackFiles, PackRef};
use crate::providers::{self, ResolvedModelUrl};
use crate::recipe::RecipeArch;
use crate::safe_path;
use crate::user_packs::{official_ref, split_ref};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{path::BaseDirectory, AppHandle, Manager};

use super::types::{BrokenLoraPack, LoraManifestFile, LoraPack, LoraVariant, LoraVariantInfo};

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

/// Errors unless `id` can be a LoRA pack folder name.
pub(crate) fn validate_id(id: &str) -> Result<(), String> {
    // A pack id is a folder name; `.` or `C:x` would name a different folder. `@` is
    // kept for `official@<id>` references, so no real id may hold it.
    if id.starts_with('_') || id.contains('@') || safe_path::safe_file_name(id).is_err() {
        return Err(format!("invalid LoRA id: {id}"));
    }
    Ok(())
}

/// Errors unless `lora_ref` is a valid list id: a plain id or `official@<id>`.
pub(crate) fn validate_ref(lora_ref: &str) -> Result<(), String> {
    validate_id(split_ref(lora_ref).0)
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

/// The one version a bare CivitAI model page in `v` means: `resolve` (in the app,
/// [`providers::resolve_lora_for_arch`]) is asked for the page's newest version that runs
/// on `v`'s arch, its own or one of the same LoRA family. A page alone would download
/// whatever is newest, maybe built for another base model.
///
/// `Ok(None)` for a link that already names its file (a version or download link, Hugging
/// Face, a direct URL), with no lookup.
///
/// # Errors
/// The page could not be resolved to a version; the error names the variant's arch and
/// passes the CivitAI error through.
pub(crate) fn resolve_model_page(
    v: &LoraVariant,
    resolve: impl FnOnce(&str, Option<RecipeArch>) -> Result<ResolvedModelUrl, String>,
) -> Result<Option<ResolvedModelUrl>, String> {
    if !providers::needs_version_pin(&v.url) {
        return Ok(None);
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
    Ok(Some(resolved))
}

/// Whether `v`'s file is installed: [`InstalledModels::file_ready`] for it. A variant that
/// could point outside the library never counts as installed.
pub(crate) fn variant_ready(installed: &InstalledModels, v: &LoraVariant) -> bool {
    variant_rel_path(v).is_ok_and(|rel| installed.file_ready(&rel, &v.url))
}

/// Read and check the pack in `dir`, whose folder name is `id`. Every list and load goes
/// through here, so a pack the list shows is one generate can load. Errors name the pack
/// and say what is wrong (a folder name that can't be an id, unreadable, invalid JSON, id
/// not matching its folder, no variants, an empty strength range, or a malformed `sha256`).
pub(crate) fn read_manifest(dir: &Path, id: &str) -> Result<LoraManifestFile, String> {
    validate_id(id)?;
    let raw = fs::read_to_string(dir.join("manifest.json"))
        .map_err(|e| format!("LoRA '{id}': could not read manifest.json ({e})"))?;
    let m: LoraManifestFile = serde_json::from_str(&raw)
        .map_err(|e| format!("LoRA '{id}': invalid manifest.json ({e})"))?;
    if m.id != id {
        return Err(format!(
            "LoRA manifest id '{}' does not match folder '{id}'",
            m.id
        ));
    }
    if m.variants.is_empty() {
        return Err(format!("LoRA '{id}' has no variants"));
    }
    m.check_strengths()
        .map_err(|e| format!("LoRA '{id}': {e}"))?;
    for v in &m.variants {
        if let Some(sha256) = &v.sha256 {
            // A malformed pin would fail every download of the file; say so at load.
            if !crate::download::is_sha256_hex(sha256.trim()) {
                return Err(format!(
                    "LoRA '{id}': the {} variant has an invalid sha256 (want 64 hex digits)",
                    v.arch
                ));
            }
        }
    }
    Ok(m)
}

/// A valid pack found on disk, ready to be turned into a list row.
struct ListEntry {
    /// Id the rest of the app uses for this pack (plain, or `official@<id>`).
    id: String,
    source: CatalogOrigin,
    dir: PathBuf,
    manifest: LoraManifestFile,
}

/// Every valid pack from both sides. Nothing is hidden on an id clash: the Mine pack keeps
/// the plain id (as loads do) and the Official copy gets its `official@` id.
fn list_entries(
    official: Vec<(PathBuf, LoraManifestFile)>,
    user: Vec<(PathBuf, LoraManifestFile)>,
) -> Vec<ListEntry> {
    let user_ids: HashSet<String> = user.iter().map(|(_, m)| m.id.clone()).collect();
    let official = official.into_iter().map(|(dir, manifest)| {
        let id = if user_ids.contains(&manifest.id) {
            official_ref(&manifest.id)
        } else {
            manifest.id.clone()
        };
        ListEntry {
            id,
            source: CatalogOrigin::Official,
            dir,
            manifest,
        }
    });
    let user = user.into_iter().map(|(dir, manifest)| ListEntry {
        id: manifest.id.clone(),
        source: CatalogOrigin::Mine,
        dir,
        manifest,
    });
    official.chain(user).collect()
}

fn read_pack(entry: ListEntry, installed: &InstalledModels) -> LoraPack {
    let ListEntry {
        id,
        source,
        dir,
        manifest: m,
    } = entry;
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
                ready: variant_ready(installed, v),
                trigger_words: v.trigger_words.clone(),
                // Official-only config: a Mine pack that copies it states no license.
                license: match source {
                    CatalogOrigin::Official => v.license.clone(),
                    CatalogOrigin::Mine => None,
                },
            }
        })
        .collect();
    let variants_ready = variants.iter().filter(|v| v.ready).count();
    let mut arches: Vec<String> = variants.iter().map(|v| v.arch.clone()).collect();
    arches.sort();
    arches.dedup();
    LoraPack {
        default_strength: m.clamp_strength(m.default_strength),
        id,
        name: m.name,
        description: m.description,
        source,
        trigger_words: m.trigger_words,
        strength_min: m.strength_min,
        strength_max: m.strength_max,
        arches,
        variant_count: variants.len() as u32,
        variants_ready: variants_ready as u32,
        variants,
        thumbnail_path: crate::thumbnails::find_in_dir(&dir)
            .map(crate::blueprints::path_for_asset_protocol),
        // Official-only config, like `license`: a Mine pack is never a helper.
        helper_for: match source {
            CatalogOrigin::Official => m.helper_for,
            CatalogOrigin::Mine => Vec::new(),
        },
    }
}

/// List rows for every valid pack, sorted by name. On a name tie Mine comes before
/// Official, then by id, so the order never depends on folder order on disk.
fn list_packs(
    official: Vec<(PathBuf, LoraManifestFile)>,
    user: Vec<(PathBuf, LoraManifestFile)>,
    installed: &InstalledModels,
) -> Vec<LoraPack> {
    let mut out: Vec<LoraPack> = list_entries(official, user)
        .into_iter()
        .map(|entry| read_pack(entry, installed))
        .collect();
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            // Mine before Official on a name tie.
            .then_with(|| b.source.cmp(&a.source))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// What one root (Official or Mine) holds: the packs that load, and the folders that
/// don't with the reason.
#[derive(Default)]
struct ScannedRoot {
    packs: Vec<(PathBuf, LoraManifestFile)>,
    broken: Vec<BrokenLoraPack>,
}

/// Every pack folder under `root`, checked with the same [`read_manifest`] every load
/// uses. A pack that fails it is left out of `packs` and reported in `broken` (and the
/// log), never silently dropped; `_template` folders are skipped quietly.
fn scan_root(root: &Path, source: CatalogOrigin) -> ScannedRoot {
    let mut out = ScannedRoot::default();
    let Ok(entries) = fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.join("manifest.json").is_file() {
            continue;
        }
        let folder = entry.file_name().to_string_lossy().into_owned();
        if folder.starts_with('_') {
            continue;
        }
        let read = match path.file_name().and_then(|s| s.to_str()) {
            Some(id) => read_manifest(&path, id),
            None => Err(format!("LoRA folder '{folder}': name is not UTF-8")),
        };
        match read {
            Ok(manifest) => out.packs.push((path, manifest)),
            Err(reason) => {
                log::warn!("skipping LoRA {}: {reason}", path.display());
                out.broken.push(BrokenLoraPack {
                    folder,
                    source,
                    reason,
                });
            }
        }
    }
    out
}

/// Valid packs in the Official folder (none when it can't be found) and the Mine folder.
fn scan_both(app: &AppHandle) -> (ScannedRoot, ScannedRoot) {
    let official = official_dir(app)
        .map(|d| scan_root(&d, CatalogOrigin::Official))
        .unwrap_or_default();
    let user = user_dir(app)
        .map(|d| scan_root(&d, CatalogOrigin::Mine))
        .unwrap_or_default();
    (official, user)
}

/// Official + Mine LoRA packs. When both have a pack with the same id, both are listed:
/// the Mine pack keeps the plain id and the Official one is listed as `official@<id>`.
///
/// # Errors
/// When the install ledger or the Mine folder can't be opened.
pub fn list_loras(app: &AppHandle) -> Result<Vec<LoraPack>, String> {
    let installed = InstalledModels::load(app)?;
    let official = official_dir(app)
        .map(|d| scan_root(&d, CatalogOrigin::Official).packs)
        .unwrap_or_default();
    let user = scan_root(&user_dir(app)?, CatalogOrigin::Mine).packs;
    Ok(list_packs(official, user, &installed))
}

/// Pack folders [`list_loras`] leaves out because their manifest can't be used, each with
/// the reason, sorted by folder name.
///
/// # Errors
/// When the Mine folder can't be opened.
pub fn list_broken_loras(app: &AppHandle) -> Result<Vec<BrokenLoraPack>, String> {
    let mut out = official_dir(app)
        .map(|d| scan_root(&d, CatalogOrigin::Official).broken)
        .unwrap_or_default();
    out.extend(scan_root(&user_dir(app)?, CatalogOrigin::Mine).broken);
    out.sort_by(|a, b| {
        a.folder
            .to_lowercase()
            .cmp(&b.folder.to_lowercase())
            .then_with(|| a.source.cmp(&b.source))
    });
    Ok(out)
}

/// LoRA pack folders that couldn't be read, or the Official or Mine folder when it can't be
/// found. Their files are missing from [`pack_files`], so a clean-up that deletes the files
/// no pack lists must not run while this is non-empty.
pub(crate) fn unreadable_packs(app: &AppHandle) -> Vec<String> {
    let official = match official_dir(app) {
        Ok(dir) => dir,
        Err(e) => return vec![e],
    };
    let user = match user_dir(app) {
        Ok(dir) => dir,
        Err(e) => return vec![e],
    };
    [
        (official, CatalogOrigin::Official),
        (user, CatalogOrigin::Mine),
    ]
    .iter()
    .flat_map(|(dir, source)| {
        scan_root(dir, *source)
            .broken
            .into_iter()
            .map(move |b| dir.join(b.folder).display().to_string())
    })
    .collect()
}

/// Every downloadable variant file of an Official or Mine pack, for the install ledger's
/// one-time back-fill. Variants with no URL or an unsafe path are left out.
pub(crate) fn download_files(app: &AppHandle) -> Vec<KnownFile> {
    let (official, user) = scan_both(app);
    official
        .packs
        .into_iter()
        .chain(user.packs)
        .flat_map(|(_, manifest)| manifest.variants)
        .filter(|v| !v.url.trim().is_empty())
        .filter_map(|v| {
            Some(KnownFile {
                rel: variant_rel_path(&v).ok()?,
                url: v.url,
            })
        })
        .collect()
}

/// Every variant of every listed pack (by its list id) as its own pack of one file, for
/// the uninstall protect set. Variants with an unsafe path are left out (never installed).
pub(crate) fn pack_files(app: &AppHandle) -> Vec<PackFiles> {
    let official = official_dir(app).ok();
    let user = user_dir(app).ok();
    pack_files_in(official.as_deref(), user.as_deref())
}

/// [`pack_files`] for the packs in the Official folder `official` and the Mine folder
/// `user` (a missing folder has none).
pub(crate) fn pack_files_in(official: Option<&Path>, user: Option<&Path>) -> Vec<PackFiles> {
    let scan = |root: Option<&Path>, source| {
        root.map(|dir| scan_root(dir, source).packs)
            .unwrap_or_default()
    };
    pack_files_of(list_entries(
        scan(official, CatalogOrigin::Official),
        scan(user, CatalogOrigin::Mine),
    ))
}

fn pack_files_of(entries: Vec<ListEntry>) -> Vec<PackFiles> {
    let mut out = Vec::new();
    for entry in entries {
        for v in &entry.manifest.variants {
            let Ok(rel) = variant_rel_path(v) else {
                continue;
            };
            out.push(PackFiles {
                pack: PackRef::Lora {
                    id: entry.id.clone(),
                    arch: v.arch.clone(),
                },
                files: vec![KnownFile {
                    rel,
                    url: v.url.clone(),
                }],
            });
        }
    }
    out
}

/// One pack by list id (plain, or `official@<id>`), exactly as [`list_loras`] shows it.
///
/// # Errors
/// The id is invalid or no listed pack has it.
pub fn get_lora(app: &AppHandle, id: &str) -> Result<LoraPack, String> {
    validate_ref(id)?;
    list_loras(app)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| format!("LoRA not found: {id}"))
}

/// Load a pack's folder, manifest and origin by list id (see
/// [`locate_in`]).
pub(crate) fn load_manifest(
    app: &AppHandle,
    id: &str,
) -> Result<(PathBuf, LoraManifestFile, CatalogOrigin), String> {
    let user = user_dir(app).ok();
    let official = official_dir(app).ok();
    locate_in(user.as_deref(), official.as_deref(), id)
}

/// Find a pack by list id: Mine first, then Official; `official@<id>` only looks at
/// Official. A folder whose manifest fails [`read_manifest`] is skipped exactly like the
/// list skips it, so a plain id falls through to the Official copy the list shows.
fn locate_in(
    user: Option<&Path>,
    official: Option<&Path>,
    lora_ref: &str,
) -> Result<(PathBuf, LoraManifestFile, CatalogOrigin), String> {
    let (id, official_only) = split_ref(lora_ref);
    validate_id(id)?;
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
            Ok(manifest) => return Ok((dir, manifest, source)),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| format!("LoRA not found: {lora_ref}")))
}

/// The pack's variant built for exactly `arch` (install and uninstall target one file).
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

/// The variant a model of `arch` loads: its own when the pack has one, else the first
/// variant of the same LoRA family (an `sdxl` LoRA on a Pony or Illustrious model, see
/// [`crate::recipe::loras_compatible`]).
pub(crate) fn variant_for_model<'a>(
    manifest: &'a LoraManifestFile,
    arch: &str,
) -> Result<&'a LoraVariant, String> {
    if let Ok(own) = variant_for_arch(manifest, arch) {
        return Ok(own);
    }
    let model = RecipeArch::parse(arch);
    manifest
        .variants
        .iter()
        .find(|v| {
            model
                .zip(RecipeArch::parse(&v.arch))
                .is_some_and(|(model, lora)| crate::recipe::loras_compatible(lora, model))
        })
        .ok_or_else(|| {
            let has = manifest
                .variants
                .iter()
                .map(|v| v.arch.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "LoRA '{}' has no variant that runs on arch '{arch}' (it has: {has})",
                manifest.id
            )
        })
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
            sha256: None,
            trigger_words: Vec::new(),
            license: None,
        }
    }

    fn write_pack(root: &Path, folder: &str, manifest: &str) {
        fs::create_dir_all(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("manifest.json"), manifest).unwrap();
    }

    #[test]
    fn broken_packs_are_skipped_with_a_reason() {
        let root = crate::user_packs::tests::temp_root("lora-scan");
        let good = r#"{"id":"good","name":"Good","triggerWords":["pack"],"defaultStrength":5,
            "variants":[{"arch":"flux","filename":"g.safetensors"},
                        {"arch":"krea2","filename":"k.safetensors","triggerWords":["k_word"]}]}"#;
        write_pack(&root, "good", good);
        write_pack(&root, "_example", good);
        let broken = [
            ("not-json", "{ oops", "invalid manifest.json"),
            (
                "renamed",
                r#"{"id":"old","name":"x","variants":[{"arch":"flux","filename":"a"}]}"#,
                "does not match folder 'renamed'",
            ),
            ("empty", r#"{"id":"empty","name":"x"}"#, "has no variants"),
            (
                "upside-down",
                r#"{"id":"upside-down","name":"x","strengthMin":2,"strengthMax":-2,
                    "variants":[{"arch":"flux","filename":"a"}]}"#,
                "strengthMin (2) must not be above strengthMax (-2)",
            ),
            (
                "bad-hash",
                r#"{"id":"bad-hash","name":"x",
                    "variants":[{"arch":"flux","filename":"a","url":"https://x/a","sha256":"abc"}]}"#,
                "the flux variant has an invalid sha256",
            ),
        ];
        for (folder, manifest, want) in &broken {
            write_pack(&root, folder, manifest);
            let err = read_manifest(&root.join(folder), folder).unwrap_err();
            assert!(err.contains(want), "{folder}: {err}");
        }
        // `@` is kept for `official@` references, so a folder holding it is no pack.
        write_pack(
            &root,
            "official@good",
            r#"{"id":"official@good","name":"x","variants":[{"arch":"flux","filename":"a"}]}"#,
        );

        let scanned = scan_root(&root, CatalogOrigin::Mine);
        // Every broken folder is reported with the same reason a load gives.
        let mut reported: Vec<(&str, &str)> = scanned
            .broken
            .iter()
            .map(|b| (b.folder.as_str(), b.source.as_str()))
            .collect();
        reported.sort();
        let mut want: Vec<(&str, &str)> = broken.iter().map(|(f, _, _)| (*f, "mine")).collect();
        want.push(("official@good", "mine"));
        want.sort();
        assert_eq!(reported, want);
        for b in &scanned.broken {
            let expected = broken
                .iter()
                .find(|(f, _, _)| *f == b.folder)
                .map_or("invalid LoRA id", |(_, _, want)| want);
            assert!(b.reason.contains(expected), "{}: {}", b.folder, b.reason);
        }

        let packs = list_packs(Vec::new(), scanned.packs, &InstalledModels::empty(&root));
        let ids: Vec<&str> = packs.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["good"]);
        let pack = &packs[0];
        // The listed default always fits the slider range.
        assert_eq!(pack.default_strength, 2.0);
        assert_eq!(pack.trigger_words, vec!["pack"]);
        // Each variant carries only its own words; empty means the pack's apply.
        assert!(pack.variants[0].trigger_words.is_empty());
        assert_eq!(pack.variants[1].trigger_words, vec!["k_word"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn every_shipped_lora_pack_is_valid() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../content/loras");
        let mut count = 0;
        for entry in fs::read_dir(&root).unwrap() {
            let dir = entry.unwrap().path();
            if !dir.join("manifest.json").is_file() {
                continue;
            }
            let id = dir.file_name().unwrap().to_string_lossy().into_owned();
            if id.starts_with('_') {
                continue;
            }
            count += 1;
            validate_id(&id).unwrap();
            let m = read_manifest(&dir, &id).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                (m.strength_min..=m.strength_max).contains(&m.default_strength),
                "{id}: defaultStrength outside its range"
            );
            let mut arches = Vec::new();
            for v in &m.variants {
                validate_variant(v).unwrap_or_else(|e| panic!("{id}: {e}"));
                assert!(
                    crate::recipe::RecipeArch::parse(&v.arch).is_some(),
                    "{id}: unknown arch {}",
                    v.arch
                );
                assert!(!arches.contains(&v.arch), "{id}: two {} variants", v.arch);
                // Like the Blueprints: a Hugging Face file is read from a fixed commit.
                assert!(
                    crate::providers::detect(&v.url)
                        != Some(crate::providers::ProviderKind::HuggingFace)
                        || crate::providers::hf_link_names_commit(&v.url),
                    "{id}: {} is not pinned to a commit (run bun scripts/pin-hashes.mjs)",
                    v.url
                );
                // Like the Blueprints: every download is checked against a pinned hash.
                if !v.url.trim().is_empty() {
                    let sha = v.sha256.as_deref().unwrap_or_default();
                    assert!(
                        crate::download::is_sha256_hex(sha) && sha == sha.to_ascii_lowercase(),
                        "{id}: {} variant has no sha256 (run bun scripts/pin-hashes.mjs)",
                        v.arch
                    );
                }
                // Every Official file states its license (each one often sits on a base
                // model with its own terms).
                let license = v
                    .license
                    .as_ref()
                    .unwrap_or_else(|| panic!("{id}: {} variant has no \"license\"", v.arch));
                crate::catalog_license::check_license(license)
                    .unwrap_or_else(|e| panic!("{id}: {} variant: {e}", v.arch));
                arches.push(v.arch.clone());
            }
        }
        assert!(count >= 1, "only {count} shipped LoRA packs");
    }

    #[test]
    fn every_shipped_lora_pack_is_a_helper_for_a_shipped_blueprint_it_runs_on() {
        // Official LoRA packs are only helpers: the LoRA picker lists Mine packs, and an
        // Official pack is offered nowhere but the LoRA panel of the Blueprints it names.
        // So each one names at least one, and each named Blueprint ships, takes LoRAs and
        // has an arch one of the pack's files runs on.
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("content");
        let packs = scan_root(&root.join("loras"), CatalogOrigin::Official);
        assert!(packs.broken.is_empty(), "{:?}", packs.broken);
        assert!(!packs.packs.is_empty());
        for (_, m) in &packs.packs {
            assert!(!m.helper_for.is_empty(), "{}: no \"helperFor\"", m.id);
            for bp_id in &m.helper_for {
                let dir = root.join("blueprints").join(bp_id);
                let bp = crate::blueprints::read_manifest(&dir, bp_id)
                    .unwrap_or_else(|e| panic!("{}: helperFor {bp_id}: {e}", m.id));
                assert!(bp.capabilities.loras, "{}: {bp_id} takes no LoRAs", m.id);
                variant_for_model(m, &bp.arch).unwrap_or_else(|e| panic!("{bp_id}: {e}"));
            }
        }
    }

    #[test]
    fn the_retired_official_lora_packs_are_gone() {
        // #299: the Official age slider, Cinematic Shot and Lenovo UltraReal packs were
        // removed. Their downloads show in Storage as unused (see `model_uninstall`), and
        // the Studio drops them from a saved stack (`frontend/lib/retired-loras.ts`).
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../content/loras");
        for id in ["age-slider", "cinematic-shot", "lenovo-ultrareal"] {
            assert!(!root.join(id).exists(), "{id} still ships");
        }
        // The helper that stays keeps its license (an Apache-2.0 file).
        let m = read_manifest(&root.join("qwen-edit-lightning"), "qwen-edit-lightning").unwrap();
        let license = variant_for_arch(&m, "qwen-image")
            .ok()
            .and_then(|v| v.license.as_ref())
            .map(|l| l.commercial_use);
        assert_eq!(license, Some(crate::blueprints::CommercialUse::Yes));
    }

    #[test]
    fn only_official_packs_are_helpers() {
        let root = crate::user_packs::tests::temp_root("lora-helper-for");
        let (user, official) = (root.join("user"), root.join("official"));
        let manifest = |id: &str| {
            format!(
                r#"{{"id":"{id}","name":"{id}","helperFor":["qwen-image-edit-2511"],
                    "variants":[{{"arch":"qwen-image","filename":"{id}.safetensors"}}]}}"#
            )
        };
        write_pack(&official, "speed", &manifest("speed"));
        write_pack(&user, "mine", &manifest("mine"));
        let packs = list_packs(
            scan_root(&official, CatalogOrigin::Official).packs,
            scan_root(&user, CatalogOrigin::Mine).packs,
            &InstalledModels::empty(&root),
        );
        let helper_for = |id: &str| {
            packs
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.helper_for.clone())
                .unwrap()
        };
        assert_eq!(helper_for("speed"), vec!["qwen-image-edit-2511"]);
        // A Mine pack that copies the field is still an ordinary pick.
        assert!(helper_for("mine").is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn qwen_edit_lightning_is_lightx2vs_4_step_lora_for_edit_2511() {
        // A Blueprint can't bundle a LoRA, so Qwen Image Edit 2511's 4-step option ships as
        // this helper pack, offered in that Blueprint's LoRA panel only: the file the
        // official template loads, on the qwen-image arch, and a description that says how
        // to set it up.
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../content/loras");
        let m = read_manifest(&root.join("qwen-edit-lightning"), "qwen-edit-lightning").unwrap();
        assert_eq!(m.helper_for, vec!["qwen-image-edit-2511"]);
        assert_eq!(m.variants.len(), 1);
        let v = variant_for_arch(&m, "qwen-image").unwrap();
        assert_eq!(
            v.filename,
            "Qwen-Image-Edit-2511-Lightning-4steps-V1.0-bf16.safetensors"
        );
        assert_eq!(v.path, "loras");
        assert!(
            v.url.starts_with(
                "https://huggingface.co/lightx2v/Qwen-Image-Edit-2511-Lightning/resolve/"
            ) && v.url.ends_with(&format!("/{}", v.filename)),
            "{}",
            v.url
        );
        assert!(v.sha256.as_deref().unwrap().starts_with("22226e8d"));
        assert_eq!(m.default_strength, 1.0);
        for words in ["Edit 2511", "4 steps", "CFG to 1"] {
            assert!(m.description.contains(words), "{words}: {}", m.description);
        }
    }

    #[test]
    fn ids_are_single_safe_folder_names() {
        for ok in ["detail-boost", "Mixed_Case", "v1.5"] {
            assert!(validate_id(ok).is_ok(), "{ok}");
        }
        for bad in [
            "", ".", "..", "_example", "a/b", "a\\b", "C:x", "a:b", "\\x", "a@b",
        ] {
            assert!(validate_id(bad).is_err(), "{bad:?}");
        }
        // A list id may name the Official copy, but only of a valid id.
        assert!(validate_ref("official@detail-boost").is_ok());
        for bad in [
            "official@",
            "official@../x",
            "official@official@x",
            "mine@x",
        ] {
            assert!(validate_ref(bad).is_err(), "{bad:?}");
        }
    }

    fn flux_manifest(id: &str, name: &str, filename: &str) -> String {
        serde_json::json!({
            "id": id,
            "name": name,
            "variants": [{ "arch": "flux", "filename": filename }],
        })
        .to_string()
    }

    #[test]
    fn mine_and_official_with_the_same_id_are_both_listed_and_loadable() {
        let root = crate::user_packs::tests::temp_root("lora-list-clash");
        let (user, official) = (root.join("user"), root.join("official"));
        write_pack(
            &official,
            "detail",
            &flux_manifest("detail", "Detail", "official.safetensors"),
        );
        write_pack(
            &official,
            "grain",
            &flux_manifest("grain", "Grain", "grain.safetensors"),
        );
        write_pack(
            &user,
            "detail",
            &flux_manifest("detail", "Detail", "mine.safetensors"),
        );

        let packs = list_packs(
            scan_root(&official, CatalogOrigin::Official).packs,
            scan_root(&user, CatalogOrigin::Mine).packs,
            &InstalledModels::empty(&root),
        );
        let rows: Vec<(&str, &str, &str)> = packs
            .iter()
            .map(|p| {
                (
                    p.id.as_str(),
                    p.source.as_str(),
                    p.variants[0].filename.as_str(),
                )
            })
            .collect();
        // Same name: Mine first. Each copy keeps its own variant files.
        assert_eq!(
            rows,
            vec![
                ("detail", "mine", "mine.safetensors"),
                ("official@detail", "official", "official.safetensors"),
                ("grain", "official", "grain.safetensors"),
            ]
        );

        // Every listed id loads the same pack the list showed.
        for pack in &packs {
            let (_, manifest, source) = locate_in(Some(&user), Some(&official), &pack.id)
                .unwrap_or_else(|e| panic!("{}: {e}", pack.id));
            assert_eq!(source, pack.source, "{}", pack.id);
            assert_eq!(
                manifest.variants[0].filename, pack.variants[0].filename,
                "{}",
                pack.id
            );
        }
        assert!(locate_in(Some(&user), Some(&official), "official@../x").is_err());
        assert!(locate_in(Some(&user), Some(&official), "missing").is_err());
        // `official@` never falls back to the Mine copy.
        assert!(locate_in(Some(&user), None, "official@detail").is_err());

        // Each copy protects its own files: removing Mine's variant is not removing
        // Official's, because their pack refs differ.
        let entries = list_entries(
            scan_root(&official, CatalogOrigin::Official).packs,
            scan_root(&user, CatalogOrigin::Mine).packs,
        );
        let mut refs: Vec<String> = pack_files_of(entries)
            .into_iter()
            .map(|p| match p.pack {
                PackRef::Lora { id, arch } => format!("{id}:{arch}"),
                other => panic!("{other:?}"),
            })
            .collect();
        refs.sort();
        assert_eq!(
            refs,
            vec!["detail:flux", "grain:flux", "official@detail:flux"]
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_official_packs_list_a_license_and_mine_packs_ignore_one() {
        let root = crate::user_packs::tests::temp_root("lora-license");
        let (user, official) = (root.join("user"), root.join("official"));
        let with_license = |id: &str| {
            serde_json::json!({
                "id": id,
                "name": id,
                "variants": [{
                    "arch": "flux",
                    "filename": format!("{id}.safetensors"),
                    "license": {
                        "name": "FLUX.1 [dev] Non-Commercial License",
                        "url": "https://huggingface.co/black-forest-labs/FLUX.1-dev/blob/main/LICENSE.md",
                        "commercialUse": "no",
                        "terms": "Non-commercial license for the model."
                    }
                }]
            })
            .to_string()
        };
        write_pack(&official, "grain", &with_license("grain"));
        // A Mine pack copied from an Official one, license and all.
        write_pack(&user, "copied", &with_license("copied"));

        let packs = list_packs(
            scan_root(&official, CatalogOrigin::Official).packs,
            scan_root(&user, CatalogOrigin::Mine).packs,
            &InstalledModels::empty(&root),
        );
        let license_of = |id: &str| {
            packs.iter().find(|p| p.id == id).unwrap().variants[0]
                .license
                .clone()
        };
        let official_license = license_of("grain").expect("Official license");
        assert_eq!(
            official_license.commercial_use,
            crate::blueprints::CommercialUse::No
        );
        assert_eq!(license_of("copied"), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_broken_mine_copy_does_not_hide_the_official_pack() {
        let root = crate::user_packs::tests::temp_root("lora-list-ghost");
        let (user, official) = (root.join("user"), root.join("official"));
        write_pack(
            &official,
            "shared",
            &flux_manifest("shared", "Shared", "s.safetensors"),
        );
        write_pack(&user, "shared", "oops");

        let user_scan = scan_root(&user, CatalogOrigin::Mine);
        assert_eq!(user_scan.broken.len(), 1);
        assert!(user_scan.broken[0].reason.contains("invalid manifest.json"));
        let packs = list_packs(
            scan_root(&official, CatalogOrigin::Official).packs,
            user_scan.packs,
            &InstalledModels::empty(&root),
        );
        let ids: Vec<(&str, &str)> = packs
            .iter()
            .map(|p| (p.id.as_str(), p.source.as_str()))
            .collect();
        assert_eq!(ids, vec![("shared", "official")]);
        let (_, _, source) = locate_in(Some(&user), Some(&official), "shared").unwrap();
        assert_eq!(source, CatalogOrigin::Official);

        // With no Official copy, the load reports why the Mine one is broken.
        let err = locate_in(Some(&user), None, "shared").unwrap_err();
        assert!(err.contains("invalid manifest.json"), "{err}");
        let _ = fs::remove_dir_all(&root);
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
                !variant_ready(&InstalledModels::empty(Path::new(".")), &v),
                "{path:?} + {filename:?}"
            );
        }
    }

    #[test]
    fn a_downloadable_variant_is_ready_only_once_its_download_is_recorded() {
        let root = crate::user_packs::tests::temp_root("lora-ledger");
        fs::create_dir_all(root.join("loras")).unwrap();
        fs::write(root.join("loras").join("d.ckpt"), b"weights").unwrap();
        let mut v = variant("", "d.ckpt");
        v.url = "https://example.com/d.ckpt".into();

        assert!(!variant_ready(&InstalledModels::empty(&root), &v));
        let recorded = crate::db::ModelAsset {
            rel_path: "loras/d.ckpt".into(),
            url: v.url.clone(),
            size: 7,
            sha256: None,
            completed_at: 0,
        };
        assert!(variant_ready(
            &InstalledModels::new(root.clone(), [recorded]),
            &v
        ));
        let _ = fs::remove_dir_all(&root);
    }
}
