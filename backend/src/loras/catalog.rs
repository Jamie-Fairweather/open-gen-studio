//! LoRA catalog listing and manifest loading.

use crate::model_assets::{InstalledModels, KnownFile};
use crate::model_uninstall::{PackFiles, PackRef};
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

/// Whether `v`'s file is installed: [`InstalledModels::file_ready`] for it. A variant that
/// could point outside the library never counts as installed.
pub(crate) fn variant_ready(installed: &InstalledModels, v: &LoraVariant) -> bool {
    variant_rel_path(v).is_ok_and(|rel| installed.file_ready(&rel, &v.url))
}

/// Read and check the pack in `dir`, whose folder name is `id`. Every list and load goes
/// through here, so a pack the list shows is one generate can load. Errors name the pack
/// and say what is wrong (unreadable, invalid JSON, id not matching its folder, no
/// variants, an empty strength range, or a malformed `sha256`).
pub(crate) fn read_manifest(dir: &Path, id: &str) -> Result<LoraManifestFile, String> {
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

fn read_pack(
    dir: &Path,
    m: LoraManifestFile,
    source: &str,
    installed: &InstalledModels,
) -> LoraPack {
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
            }
        })
        .collect();
    let variants_ready = variants.iter().filter(|v| v.ready).count();
    let mut arches: Vec<String> = variants.iter().map(|v| v.arch.clone()).collect();
    arches.sort();
    arches.dedup();
    LoraPack {
        default_strength: m.clamp_strength(m.default_strength),
        id: m.id,
        name: m.name,
        description: m.description,
        source: source.into(),
        trigger_words: m.trigger_words,
        strength_min: m.strength_min,
        strength_max: m.strength_max,
        arches,
        variant_count: variants.len() as u32,
        variants_ready: variants_ready as u32,
        variants,
        thumbnail_path: crate::thumbnails::find_in_dir(dir)
            .map(crate::blueprints::path_for_asset_protocol),
    }
}

/// Valid packs under `root`, as list rows.
fn scan_root(root: &Path, source: &str, installed: &InstalledModels) -> Vec<LoraPack> {
    scan_manifests(root)
        .into_iter()
        .map(|(dir, manifest)| read_pack(&dir, manifest, source, installed))
        .collect()
}

/// Every valid pack folder under `root` with its manifest. A pack that fails
/// [`read_manifest`] is left out and logged (never silently dropped); `_template` folders
/// are skipped quietly.
fn scan_manifests(root: &Path) -> Vec<(PathBuf, LoraManifestFile)> {
    scan_manifests_with_failures(root).0
}

/// [`scan_manifests`], plus the pack folders it left out because they couldn't be read.
fn scan_manifests_with_failures(root: &Path) -> (Vec<(PathBuf, LoraManifestFile)>, Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return (Vec::new(), Vec::new());
    };
    let mut out = Vec::new();
    let mut failed = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.join("manifest.json").is_file() {
            continue;
        }
        let Some(folder) = path.file_name().and_then(|s| s.to_str()) else {
            log::warn!("skipping LoRA {}: folder name is not UTF-8", path.display());
            failed.push(path);
            continue;
        };
        if folder.starts_with('_') {
            continue;
        }
        match read_manifest(&path, folder) {
            Ok(manifest) => out.push((path, manifest)),
            Err(e) => {
                log::warn!("skipping LoRA {}: {e}", path.display());
                failed.push(path);
            }
        }
    }
    (out, failed)
}

/// LoRA pack folders that couldn't be read, or the Official folder when it can't be found.
/// Their files are missing from [`pack_files`], so a clean-up that deletes the files no pack
/// lists must not run while this is non-empty.
pub(crate) fn unreadable_packs(app: &AppHandle) -> Vec<String> {
    let official = match official_dir(app) {
        Ok(dir) => dir,
        Err(e) => return vec![e],
    };
    let user = match user_dir(app) {
        Ok(dir) => dir,
        Err(e) => return vec![e],
    };
    scan_manifests_with_failures(&official)
        .1
        .into_iter()
        .chain(scan_manifests_with_failures(&user).1)
        .map(|p| p.display().to_string())
        .collect()
}

pub fn list_loras(app: &AppHandle) -> Result<Vec<LoraPack>, String> {
    let installed = InstalledModels::load(app)?;
    let mut out = Vec::new();
    if let Ok(official) = official_dir(app) {
        out.extend(scan_root(&official, "official", &installed));
    }
    out.extend(scan_root(&user_dir(app)?, "user", &installed));
    out.sort_by_key(|p| p.name.to_lowercase());
    Ok(out)
}

/// Every downloadable variant file of an Official or Mine pack, for the install ledger's
/// one-time back-fill. Variants with no URL or an unsafe path are left out.
pub(crate) fn download_files(app: &AppHandle) -> Vec<KnownFile> {
    let mut roots = Vec::new();
    if let Ok(dir) = official_dir(app) {
        roots.push(dir);
    }
    if let Ok(dir) = user_dir(app) {
        roots.push(dir);
    }
    roots
        .iter()
        .flat_map(|root| scan_manifests(root))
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

/// Every variant of every Official and Mine pack as its own pack of one file, for the
/// uninstall protect set. Variants with an unsafe path are left out (never installed).
pub(crate) fn pack_files(app: &AppHandle) -> Vec<PackFiles> {
    let mut roots = Vec::new();
    if let Ok(dir) = official_dir(app) {
        roots.push(dir);
    }
    if let Ok(dir) = user_dir(app) {
        roots.push(dir);
    }
    let mut out = Vec::new();
    for (_, manifest) in roots.iter().flat_map(|root| scan_manifests(root)) {
        for v in &manifest.variants {
            let Ok(rel) = variant_rel_path(v) else {
                continue;
            };
            out.push(PackFiles {
                pack: PackRef::Lora {
                    id: manifest.id.clone(),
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
        let m = read_manifest(&user, id)?;
        return Ok((user, m, "user".into()));
    }
    let official = official_dir(app)?.join(id);
    if official.join("manifest.json").is_file() {
        let m = read_manifest(&official, id)?;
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
            sha256: None,
            trigger_words: Vec::new(),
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
        for (folder, manifest, want) in broken {
            write_pack(&root, folder, manifest);
            let err = read_manifest(&root.join(folder), folder).unwrap_err();
            assert!(err.contains(want), "{folder}: {err}");
        }

        let packs = scan_root(&root, "user", &InstalledModels::empty(&root));
        let ids: Vec<&str> = packs.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["good"]);
        let pack = &packs[0];
        // The listed default always fits the slider range.
        assert_eq!(pack.default_strength, 2.0);
        assert_eq!(pack.trigger_words, vec!["pack"]);
        // Each variant carries only its own words; empty means the pack's apply.
        assert!(pack.variants[0].trigger_words.is_empty());
        assert_eq!(pack.variants[1].trigger_words, vec!["k_word"]);

        // The broken ones are reported, so Storage won't treat their files as unused.
        let mut failed: Vec<String> = scan_manifests_with_failures(&root)
            .1
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        failed.sort();
        assert_eq!(
            failed,
            ["bad-hash", "empty", "not-json", "renamed", "upside-down"]
        );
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
                arches.push(v.arch.clone());
            }
        }
        assert!(count >= 3, "only {count} shipped LoRA packs");

        // Cinematic Shot's trigger word belongs to its Krea 2 file only.
        let m = read_manifest(&root.join("cinematic-shot"), "cinematic-shot").unwrap();
        assert!(m.trigger_words.is_empty());
        let krea2 = variant_for_arch(&m, "krea2").unwrap();
        assert_eq!(krea2.trigger_words, vec!["zy_cinematic"]);
        for arch in ["z-image", "sdxl", "flux"] {
            assert!(variant_for_arch(&m, arch).unwrap().trigger_words.is_empty());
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
