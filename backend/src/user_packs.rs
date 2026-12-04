//! Shared save rules for user-created packs (Blueprints and LoRAs).
//!
//! Pack ids double as folder names, so a new pack must never reuse an id that is
//! already taken - not even with different letter case, which is the same folder
//! on Windows and macOS.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

/// Longest id the Creator offers; matches the frontend `slugify` cap.
const MAX_ID_LEN: usize = 64;

/// Prefix that picks the Official copy of a pack (Blueprint or LoRA) whose id a Mine
/// pack also uses.
///
/// A plain id finds the Mine pack first (so history and saved selections made before an
/// app update added the Official one keep pointing at the user's pack). The list gives the
/// shadowed Official copy the id `official@<id>` so both can be shown, picked and run.
/// `@` is never part of a real id, and it is safe in file names (gallery images are
/// named after the Blueprint).
const OFFICIAL_REF_PREFIX: &str = "official@";

/// The reference that always means the Official copy of `id`.
pub(crate) fn official_ref(id: &str) -> String {
    format!("{OFFICIAL_REF_PREFIX}{id}")
}

/// Split a pack reference into the folder id and whether only the Official copy may be
/// used (`official@<id>`).
pub(crate) fn split_ref(pack_ref: &str) -> (&str, bool) {
    match pack_ref.strip_prefix(OFFICIAL_REF_PREFIX) {
        Some(id) => (id, true),
        None => (pack_ref, false),
    }
}

/// Check that `id` is a valid id for a brand-new pack: lowercase letters, numbers,
/// hyphen and underscore, starting with a letter or number, at most 64 characters.
///
/// Older packs may have ids outside these rules; they keep loading and saving in
/// place - this only applies when a new pack is created.
pub(crate) fn validate_new_id(kind: &str, id: &str) -> Result<(), String> {
    let starts_ok = id
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let chars_ok = id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !starts_ok || !chars_ok || id.len() > MAX_ID_LEN {
        return Err(format!(
            "invalid {kind} id '{id}' - use lowercase letters, numbers, hyphens and underscores (start with a letter or number, at most {MAX_ID_LEN} characters)"
        ));
    }
    Ok(())
}

/// Make sure a new pack can take `id`: it must be valid and not used by any pack in
/// `user_dir` or `official_dir`, ignoring letter case. The error names a free id
/// to use instead, such as `my-flux-2`. The Creator reads that id back out of the
/// message (`suggestedIdFromError` in `pack-id.ts`) to offer it as a one-click fix, so
/// keep the `such as '<id>'` wording.
pub(crate) fn ensure_new_id(
    kind: &str,
    id: &str,
    user_dir: &Path,
    official_dir: Option<&Path>,
) -> Result<(), String> {
    validate_new_id(kind, id)?;
    let dirs = search_dirs(user_dir, official_dir);
    let Some(existing) = find_pack(&dirs, id) else {
        return Ok(());
    };
    let suggestion = suggest_free_id(&dirs, id);
    let owner = if official_dir.is_some_and(|d| d == existing.dir) {
        format!("An Official {kind}")
    } else {
        format!("A {kind}")
    };
    Err(format!(
        "{owner} with the id '{}' already exists. Pick another id, such as '{suggestion}'.",
        existing.id
    ))
}

/// Write `manifest.json` for a pack in `dir`, creating the folder when needed.
///
/// With `create_new`, an existing manifest is never replaced (the write fails
/// instead), and any thumbnail left behind in the folder is dropped so the new
/// pack does not inherit it.
///
/// Without it (an edit), only the top-level keys in `manifest` replace the saved
/// ones: keys the Creator doesn't know about, such as hand-added fields, are kept.
pub(crate) fn write_manifest(
    kind: &str,
    dir: &Path,
    manifest: &serde_json::Value,
    create_new: bool,
) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("manifest.json");
    if !create_new {
        let merged = merge_over_saved(&path, manifest);
        let body = serde_json::to_string_pretty(&merged).map_err(|e| e.to_string())? + "\n";
        return fs::write(&path, body).map_err(|e| e.to_string());
    }
    let body = serde_json::to_string_pretty(manifest).map_err(|e| e.to_string())? + "\n";
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| {
            if e.kind() == ErrorKind::AlreadyExists {
                let id = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                format!("A {kind} with the id '{id}' already exists. Pick another id.")
            } else {
                e.to_string()
            }
        })?;
    if let Err(e) = file.write_all(body.as_bytes()) {
        // Don't leave a half-written manifest that would block this id.
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(e.to_string());
    }
    crate::thumbnails::clear_in_dir(dir)
}

/// `update`'s top-level keys laid over the manifest saved at `path`. When there is no
/// readable JSON object there, `update` is used as is.
fn merge_over_saved(path: &Path, update: &serde_json::Value) -> serde_json::Value {
    let saved = fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
    match (saved, update) {
        (Some(serde_json::Value::Object(mut saved)), serde_json::Value::Object(update)) => {
            for (key, value) in update {
                saved.insert(key.clone(), value.clone());
            }
            serde_json::Value::Object(saved)
        }
        _ => update.clone(),
    }
}

struct ExistingPack<'a> {
    dir: &'a Path,
    id: String,
}

fn search_dirs<'a>(user_dir: &'a Path, official_dir: Option<&'a Path>) -> Vec<&'a Path> {
    std::iter::once(user_dir).chain(official_dir).collect()
}

/// First pack folder (one holding `manifest.json`) whose name matches `id`,
/// ignoring ASCII case. Folders without a manifest are not packs.
fn find_pack<'a>(dirs: &[&'a Path], id: &str) -> Option<ExistingPack<'a>> {
    dirs.iter().find_map(|dir| {
        fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (name.eq_ignore_ascii_case(id) && entry.path().join("manifest.json").is_file())
                .then_some(ExistingPack { dir, id: name })
        })
    })
}

/// `{base}-2`, `{base}-3`, … - the first one no pack uses. A trailing `-<n>` on
/// `id` is replaced rather than stacked (`my-flux-2` suggests `my-flux-3`).
/// The base is shortened when needed so the suggestion stays within the id limit.
fn suggest_free_id(dirs: &[&Path], id: &str) -> String {
    let (base, start) = match id.rsplit_once('-') {
        Some((base, n)) if !base.is_empty() && !n.is_empty() => match n.parse::<u32>() {
            Ok(n) if n < u32::MAX => (base, n + 1),
            _ => (id, 2),
        },
        _ => (id, 2),
    };
    (start..)
        .map(|n| with_suffix(base, n))
        .find(|candidate| find_pack(dirs, candidate).is_none())
        .unwrap_or_else(|| format!("{id}-new"))
}

/// `{base}-{n}`, cutting `base` (and any separator left at its end) so the
/// result is at most `MAX_ID_LEN` characters.
fn with_suffix(base: &str, n: u32) -> String {
    let suffix = format!("-{n}");
    let mut keep = MAX_ID_LEN.saturating_sub(suffix.len()).min(base.len());
    while !base.is_char_boundary(keep) {
        keep -= 1;
    }
    let head = base[..keep].trim_end_matches(['-', '_']);
    format!("{head}{suffix}")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Fresh empty temp folder unique to this test run.
    pub(crate) fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("ogs-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    /// Create `<root>/<id>/manifest.json` so the folder counts as a pack.
    pub(crate) fn add_pack(root: &Path, id: &str) {
        let dir = root.join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("manifest.json"), format!("{{\"id\":\"{id}\"}}")).unwrap();
    }

    #[test]
    fn new_ids_must_be_lowercase_folder_safe() {
        let too_long = "a".repeat(65);
        for ok in ["my-flux", "flux2", "a_b", "9lives"] {
            assert!(validate_new_id("Blueprint", ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "My-Flux",
            "-lead",
            "_hidden",
            "a b",
            "a/b",
            "..",
            "naïve",
            too_long.as_str(),
        ] {
            assert!(validate_new_id("Blueprint", bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn suggestion_skips_taken_ids_and_bumps_numeric_suffix() {
        let root = temp_root("user-packs-suggest");
        add_pack(&root, "my-flux");
        add_pack(&root, "my-flux-2");
        let dirs = [root.as_path()];
        assert_eq!(suggest_free_id(&dirs, "my-flux"), "my-flux-3");
        assert_eq!(suggest_free_id(&dirs, "my-flux-2"), "my-flux-3");
        assert_eq!(suggest_free_id(&dirs, "other"), "other-2");

        // A suggestion for a max-length id must itself be a valid new id.
        let long = "a".repeat(MAX_ID_LEN);
        add_pack(&root, &long);
        let suggestion = suggest_free_id(&dirs, &long);
        assert!(
            validate_new_id("Blueprint", &suggestion).is_ok(),
            "{suggestion}"
        );
        assert!(suggestion.ends_with("-2"), "{suggestion}");
        let cut = format!("{}-x", "a".repeat(MAX_ID_LEN - 3));
        let suggestion = suggest_free_id(&dirs, &cut);
        assert!(
            validate_new_id("Blueprint", &suggestion).is_ok(),
            "{suggestion}"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn folder_without_manifest_is_not_a_pack() {
        let root = temp_root("user-packs-orphan");
        fs::create_dir_all(root.join("orphan")).unwrap();
        assert!(ensure_new_id("LoRA", "orphan", &root, None).is_ok());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn create_new_write_refuses_existing_manifest_and_drops_stale_thumbnail() {
        let root = temp_root("user-packs-write");
        let dir = root.join("pack");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("thumbnail.png"), [1u8]).unwrap();

        let first = serde_json::json!({ "id": "pack", "name": "First" });
        write_manifest("LoRA", &dir, &first, true).unwrap();
        assert!(crate::thumbnails::find_in_dir(&dir).is_none());

        let second = serde_json::json!({ "id": "pack", "name": "Second" });
        let err = write_manifest("LoRA", &dir, &second, true).unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        let raw = fs::read_to_string(dir.join("manifest.json")).unwrap();
        assert!(raw.contains("First"));

        // Editing an existing pack still replaces it in place.
        write_manifest("LoRA", &dir, &second, false).unwrap();
        let raw = fs::read_to_string(dir.join("manifest.json")).unwrap();
        assert!(raw.contains("Second"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn edit_keeps_saved_keys_the_save_does_not_send() {
        let root = temp_root("user-packs-merge");
        let dir = root.join("pack");
        fs::create_dir_all(&dir).unwrap();
        let saved = serde_json::json!({
            "id": "pack",
            "name": "Old",
            "minimumVramGb": 12,
            "customNodes": [{ "name": "x", "url": "https://example.com/x.git" }],
            "defaults": { "width": 832, "steps": 20 },
        });
        fs::write(dir.join("manifest.json"), saved.to_string()).unwrap();

        let edit = serde_json::json!({
            "id": "pack",
            "name": "New",
            "defaults": { "steps": 30 },
        });
        write_manifest("Blueprint", &dir, &edit, false).unwrap();
        let raw = fs::read_to_string(dir.join("manifest.json")).unwrap();
        let written: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(written["name"], "New");
        assert_eq!(written["minimumVramGb"], 12);
        assert_eq!(written["customNodes"][0]["name"], "x");
        // Keys the save sends are replaced whole: the form owns them.
        assert_eq!(written["defaults"], serde_json::json!({ "steps": 30 }));

        // A broken saved file is simply replaced.
        fs::write(dir.join("manifest.json"), "not json").unwrap();
        write_manifest("Blueprint", &dir, &edit, false).unwrap();
        let raw = fs::read_to_string(dir.join("manifest.json")).unwrap();
        let written: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(written, edit);
        let _ = fs::remove_dir_all(&root);
    }
}
