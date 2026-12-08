//! Paths the library stores relative to its data root.
//!
//! Every path the DB keeps (gallery files and thumbnails, the ComfyUI install, download
//! destinations, job inputs, the Studio session's Image-to-Prompt image) is stored relative
//! to the library folder when it lies inside it (`gallery/2026-01-01/a.png`), and turned back
//! into a full path when it is read. Moving the library folder then needs no rewrite: the
//! same rows resolve under the new folder. A path outside the library (an image picked from
//! elsewhere) is kept whole.
//!
//! The "inside the library" test is done on the text, so it holds for every spelling a path
//! is saved in: `\\?\`-prefixed or plain, `\` or `/`, any letter case on Windows. It stops at
//! folder boundaries (`C:\Lib` never claims `C:\Library\…`).

use crate::app_paths::strip_verbatim_prefix;
use serde_json::Value;
use std::path::Path;

/// The library folder stored paths are relative to.
#[derive(Debug, Clone)]
pub(crate) struct DataRoot {
    /// The folder as the app opened it; relative paths resolve under this spelling.
    root: String,
    /// Every spelling a saved path inside the library may start with: the folder as opened
    /// and, when it differs, as the OS resolves it (a `\\?\` path, MSIX redirection, a link).
    spellings: Vec<Anchored>,
}

impl DataRoot {
    /// The library at `root` (the folder holding `open-gen-studio.db`).
    pub(crate) fn new(root: &Path) -> Self {
        let mut spellings: Vec<Anchored> = Vec::new();
        let given = root.to_string_lossy().into_owned();
        let resolved = std::fs::canonicalize(root)
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        for spelling in std::iter::once(&given).chain(resolved.as_ref()) {
            if let Some(parsed) = Anchored::parse(spelling) {
                if !spellings.contains(&parsed) {
                    spellings.push(parsed);
                }
            }
        }
        Self {
            root: given,
            spellings,
        }
    }

    /// How `path` is stored: relative to the library with `/` separators when it lies inside
    /// it, unchanged otherwise (outside the library, empty, or already relative).
    pub(crate) fn store(&self, path: &str) -> String {
        let Some(full) = Anchored::parse(path) else {
            return path.to_string();
        };
        self.spellings
            .iter()
            .find_map(|root| full.relative_to(root))
            .unwrap_or_else(|| path.to_string())
    }

    /// The full path for a stored value: a relative one joined onto the library folder, any
    /// other (a full path, or empty) unchanged.
    pub(crate) fn resolve(&self, stored: &str) -> String {
        if !is_relative(stored) {
            return stored.to_string();
        }
        let sep = if self.root.contains('\\') || has_drive(&self.root) {
            '\\'
        } else {
            '/'
        };
        let mut out = self.root.trim_end_matches(['\\', '/']).to_string();
        for segment in segments(stored) {
            out.push(sep);
            out.push_str(segment);
        }
        out
    }

    /// [`Self::store`] for an optional column.
    pub(crate) fn store_opt(&self, path: Option<&str>) -> Option<String> {
        path.map(|p| self.store(p))
    }

    /// [`Self::resolve`] for an optional column.
    pub(crate) fn resolve_opt(&self, stored: Option<String>) -> Option<String> {
        stored.map(|s| self.resolve(&s))
    }

    /// `json` with the path at each of `fields` (JSON pointers) stored with [`Self::store`].
    pub(crate) fn store_json(&self, json: &str, fields: &[&str]) -> String {
        map_json_paths(json, fields, |p| self.store(p))
    }

    /// `json` with the path at each of `fields` (JSON pointers) resolved with
    /// [`Self::resolve`].
    pub(crate) fn resolve_json(&self, json: &str, fields: &[&str]) -> String {
        map_json_paths(json, fields, |p| self.resolve(p))
    }
}

/// The values at `pointer` in `value`: a JSON pointer in which a `*` segment stands for
/// every item of a list or every value of an object (Chat's drafts, one per thread, each
/// with its pictures: `/drafts/*/pictures/*/path`). A pointer without `*` names at most one
/// value, as [`Value::pointer_mut`] does.
pub(crate) fn pointed_mut<'a>(value: &'a mut Value, pointer: &str) -> Vec<&'a mut Value> {
    let Some(rest) = pointer.strip_prefix('/') else {
        return if pointer.is_empty() {
            vec![value]
        } else {
            Vec::new()
        };
    };
    let segments: Vec<String> = rest
        .split('/')
        .map(|s| s.replace("~1", "/").replace("~0", "~"))
        .collect();
    let mut out = Vec::new();
    collect_pointed(value, &segments, &mut out);
    out
}

/// [`pointed_mut`]'s walk: each value `segments` lead to from `value`, into `out`.
fn collect_pointed<'a>(value: &'a mut Value, segments: &[String], out: &mut Vec<&'a mut Value>) {
    let Some((first, rest)) = segments.split_first() else {
        out.push(value);
        return;
    };
    if first == "*" {
        let items: Vec<&'a mut Value> = match value {
            Value::Array(items) => items.iter_mut().collect(),
            Value::Object(map) => map.values_mut().collect(),
            _ => Vec::new(),
        };
        for item in items {
            collect_pointed(item, rest, out);
        }
        return;
    }
    match value {
        Value::Object(map) => {
            if let Some(next) = map.get_mut(first) {
                collect_pointed(next, rest, out);
            }
        }
        Value::Array(items) => {
            if let Some(next) = first.parse::<usize>().ok().and_then(|i| items.get_mut(i)) {
                collect_pointed(next, rest, out);
            }
        }
        _ => {}
    }
}

/// `json` with the string at each of `fields` (JSON pointers, `*` allowed: see
/// [`pointed_mut`]) passed through `f`; a field holding a list (Image to Prompt's
/// `imagePaths`) has each string in it passed through. The text comes back as it was when
/// nothing changed, or when it isn't JSON.
fn map_json_paths(json: &str, fields: &[&str], f: impl Fn(&str) -> String) -> String {
    // Most rows hold none of the fields: skip parsing them.
    let mentioned = fields.iter().any(|field| {
        let key = field.rsplit('/').next().unwrap_or(field);
        json.contains(&format!("\"{key}\""))
    });
    if !mentioned {
        return json.to_string();
    }
    let Ok(mut value) = serde_json::from_str::<Value>(json) else {
        return json.to_string();
    };
    let mut changed = false;
    let mut map = |path: &mut String| {
        let next = f(path);
        if next != *path {
            *path = next;
            changed = true;
        }
    };
    for field in fields {
        for target in pointed_mut(&mut value, field) {
            match target {
                Value::String(path) => map(path),
                Value::Array(items) => {
                    for item in items {
                        if let Value::String(path) = item {
                            map(path);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if changed {
        value.to_string()
    } else {
        json.to_string()
    }
}

/// An absolute path split into its anchor (drive, share or `/`) and folder names.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Anchored {
    /// `c:`, `//server/share` or `/`, lower-cased on Windows.
    anchor: String,
    /// Folder and file names after the anchor, as written.
    segments: Vec<String>,
    /// Windows path: names compare ignoring letter case.
    windows: bool,
}

impl Anchored {
    /// Split `path`, or `None` when it is not an absolute path.
    fn parse(path: &str) -> Option<Self> {
        let plain = strip_verbatim_prefix(path);
        let bytes = plain.as_bytes();
        let unc = plain.starts_with(r"\\") || plain.starts_with("//");
        let (anchor, rest, windows) = if unc {
            let mut parts = segments(&plain);
            let server = parts.next()?;
            let share = parts.next()?;
            let anchor = format!("//{server}/{share}").to_lowercase();
            (anchor, parts.collect::<Vec<_>>(), true)
        } else if has_drive(&plain) && bytes.get(2).is_some_and(|b| *b == b'\\' || *b == b'/') {
            let anchor = plain[..2].to_ascii_lowercase();
            (anchor, segments(&plain[2..]).collect(), true)
        } else if plain.starts_with('/') {
            ("/".to_string(), segments(&plain).collect(), false)
        } else {
            return None;
        };
        Some(Self {
            anchor,
            segments: rest.into_iter().map(str::to_string).collect(),
            windows,
        })
    }

    /// `self` relative to `root` (`/`-separated), when it lies strictly inside it. A path
    /// with `.` or `..` past the root is never shortened: it might lead back out.
    fn relative_to(&self, root: &Self) -> Option<String> {
        if self.anchor != root.anchor || self.segments.len() <= root.segments.len() {
            return None;
        }
        let same = |a: &String, b: &String| {
            if self.windows {
                a.to_lowercase() == b.to_lowercase()
            } else {
                a == b
            }
        };
        let inside = root
            .segments
            .iter()
            .zip(&self.segments)
            .all(|(r, p)| same(r, p));
        let tail = &self.segments[root.segments.len()..];
        if !inside || tail.iter().any(|s| s == "." || s == "..") {
            return None;
        }
        Some(tail.join("/"))
    }
}

/// The non-empty names in `path`, split on `\` and `/`.
fn segments(path: &str) -> impl Iterator<Item = &str> {
    path.split(['\\', '/']).filter(|s| !s.is_empty())
}

/// `C:…`: starts with a drive letter.
fn has_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// A value [`DataRoot::store`] made relative: not empty, not rooted, no drive.
fn is_relative(stored: &str) -> bool {
    !stored.is_empty() && !stored.starts_with(['\\', '/']) && !has_drive(stored)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A library at `root` that is never looked up on disk (no canonical spelling).
    pub(crate) fn root_at(root: &str) -> DataRoot {
        DataRoot {
            root: root.to_string(),
            spellings: Anchored::parse(root).into_iter().collect(),
        }
    }

    #[test]
    fn paths_inside_the_library_are_stored_relative_in_every_spelling() {
        let lib = root_at(r"C:\Users\Me\Open Gen Studio");
        for path in [
            r"C:\Users\Me\Open Gen Studio\gallery\2026-01-01\a.png",
            r"\\?\C:\Users\Me\Open Gen Studio\gallery\2026-01-01\a.png",
            r"c:\users\me\OPEN GEN STUDIO\gallery\2026-01-01\a.png",
            r"\\?\c:\USERS\me\open gen studio\gallery\2026-01-01\a.png",
            "C:/Users/Me/Open Gen Studio/gallery/2026-01-01/a.png",
            r"C:\Users\Me\Open Gen Studio\\gallery/2026-01-01\a.png",
        ] {
            assert_eq!(lib.store(path), "gallery/2026-01-01/a.png", "{path}");
        }
    }

    #[test]
    fn a_verbatim_or_mixed_case_root_claims_plain_paths_too() {
        for root in [
            r"\\?\C:\Users\Me\Open Gen Studio",
            r"c:\users\me\open gen studio\",
        ] {
            let lib = root_at(root);
            assert_eq!(
                lib.store(r"C:\Users\Me\Open Gen Studio\runtimes\comfyui"),
                "runtimes/comfyui",
                "{root}"
            );
        }
    }

    #[test]
    fn unc_libraries_work_in_both_spellings() {
        let lib = root_at(r"\\nas\share\Open Gen Studio");
        assert_eq!(
            lib.store(r"\\?\UNC\NAS\Share\Open Gen Studio\models\x.safetensors"),
            "models/x.safetensors"
        );
        assert_eq!(
            lib.resolve("models/x.safetensors"),
            r"\\nas\share\Open Gen Studio\models\x.safetensors"
        );
    }

    #[test]
    fn paths_outside_the_library_are_kept_whole() {
        let lib = root_at(r"C:\Lib");
        for path in [
            r"C:\Library\gallery\a.png",
            r"C:\Lib",
            r"C:\Lib\",
            r"D:\Lib\gallery\a.png",
            r"C:\Lib\..\Other\a.png",
            r"C:\Lib\.\gallery\a.png",
            r"\\server\share\Lib\a.png",
            "gallery/a.png",
            "a prompt, not a path",
            "",
        ] {
            assert_eq!(lib.store(path), path, "{path}");
        }
    }

    #[test]
    fn unix_paths_compare_case_sensitively() {
        let lib = root_at("/home/me/ogs");
        assert_eq!(lib.store("/home/me/ogs/gallery/a.png"), "gallery/a.png");
        assert_eq!(
            lib.store("/home/me/OGS/gallery/a.png"),
            "/home/me/OGS/gallery/a.png"
        );
        assert_eq!(lib.resolve("gallery/a.png"), "/home/me/ogs/gallery/a.png");
    }

    #[test]
    fn relative_values_resolve_under_the_library_and_full_ones_are_kept() {
        let lib = root_at(r"D:\New Library\");
        assert_eq!(
            lib.resolve("gallery/2026-01-01/a.png"),
            r"D:\New Library\gallery\2026-01-01\a.png"
        );
        for kept in [r"C:\Elsewhere\a.png", r"\\?\C:\x", "/abs", ""] {
            assert_eq!(lib.resolve(kept), kept);
        }
        let verbatim = root_at(r"\\?\D:\New");
        assert_eq!(
            verbatim.resolve("runtimes/comfyui"),
            r"\\?\D:\New\runtimes\comfyui"
        );
    }

    #[test]
    fn a_stored_path_follows_the_library_to_a_new_folder() {
        let old = root_at(r"\\?\C:\Users\Me\AppData\Roaming\Open Gen Studio");
        let stored = old.store(r"C:\Users\Me\AppData\Roaming\Open Gen Studio\gallery\a.png");
        let moved = root_at(r"I:\OpenGenStudio");
        assert_eq!(moved.resolve(&stored), r"I:\OpenGenStudio\gallery\a.png");
    }

    #[test]
    fn json_fields_are_stored_and_resolved_and_nothing_else_changes() {
        let lib = root_at(r"C:\Lib");
        let fields = ["/sourcePath", "/inner/imagePath"];
        let raw = serde_json::json!({
            "sourcePath": r"\\?\C:\LIB\gallery\a.png",
            "inner": { "imagePath": r"C:\Elsewhere\b.png" },
            "prompt": r"C:\Lib\gallery\a.png",
        })
        .to_string();
        let stored: Value = serde_json::from_str(&lib.store_json(&raw, &fields)).unwrap();
        assert_eq!(stored["sourcePath"], "gallery/a.png");
        assert_eq!(stored["inner"]["imagePath"], r"C:\Elsewhere\b.png");
        assert_eq!(
            stored["prompt"], r"C:\Lib\gallery\a.png",
            "only the named fields"
        );

        let moved = root_at(r"E:\Lib2");
        let back: Value =
            serde_json::from_str(&moved.resolve_json(&stored.to_string(), &fields)).unwrap();
        assert_eq!(back["sourcePath"], r"E:\Lib2\gallery\a.png");
        assert_eq!(back["inner"]["imagePath"], r"C:\Elsewhere\b.png");
    }

    #[test]
    fn a_list_of_paths_is_stored_and_resolved_item_by_item() {
        let lib = root_at(r"C:\Lib");
        let fields = ["/imagePaths"];
        let raw = serde_json::json!({
            "imagePaths": [r"C:\Lib\gallery\a.png", r"D:\Photos\b.png", 7, r"c:\lib\gallery\c.png"],
        })
        .to_string();
        let stored: Value = serde_json::from_str(&lib.store_json(&raw, &fields)).unwrap();
        assert_eq!(
            stored["imagePaths"],
            serde_json::json!(["gallery/a.png", r"D:\Photos\b.png", 7, "gallery/c.png"])
        );
        let moved = root_at(r"E:\Lib2");
        let back: Value =
            serde_json::from_str(&moved.resolve_json(&stored.to_string(), &fields)).unwrap();
        assert_eq!(
            back["imagePaths"],
            serde_json::json!([
                r"E:\Lib2\gallery\a.png",
                r"D:\Photos\b.png",
                7,
                r"E:\Lib2\gallery\c.png"
            ])
        );
        // Nothing inside the library: the text comes back as it was.
        let outside = r#"{ "imagePaths": ["D:\\x.png"] }"#;
        assert_eq!(lib.store_json(outside, &fields), outside);
    }

    #[test]
    fn a_star_in_a_field_reaches_every_item_of_a_list_or_object() {
        let lib = root_at(r"C:\Lib");
        let fields = ["/drafts/*/pictures/*/path"];
        let raw = serde_json::json!({
            "drafts": {
                "t1": { "pictures": [
                    { "path": r"C:\Lib\prompt-tools\upload_a.png" },
                    { "path": r"D:\Photos\b.png" },
                    { "id": "g1" },
                ] },
                "new": { "pictures": [{ "path": r"c:\lib\gallery\c.png" }] },
                "t2": { "pictures": "not a list" },
            },
            "path": r"C:\Lib\untouched.png",
        })
        .to_string();
        let stored: Value = serde_json::from_str(&lib.store_json(&raw, &fields)).unwrap();
        assert_eq!(
            stored["drafts"]["t1"]["pictures"],
            serde_json::json!([
                { "path": "prompt-tools/upload_a.png" },
                { "path": r"D:\Photos\b.png" },
                { "id": "g1" },
            ])
        );
        assert_eq!(
            stored["drafts"]["new"]["pictures"][0]["path"],
            "gallery/c.png"
        );
        assert_eq!(
            stored["path"], r"C:\Lib\untouched.png",
            "only the named fields"
        );

        let moved = root_at(r"E:\Lib2");
        let back: Value =
            serde_json::from_str(&moved.resolve_json(&stored.to_string(), &fields)).unwrap();
        assert_eq!(
            back["drafts"]["t1"]["pictures"][0]["path"],
            r"E:\Lib2\prompt-tools\upload_a.png"
        );
        assert_eq!(
            back["drafts"]["new"]["pictures"][0]["path"],
            r"E:\Lib2\gallery\c.png"
        );
    }

    #[test]
    fn a_pointer_without_a_star_names_what_pointer_mut_names() {
        let mut value = serde_json::json!({ "a": [{ "b~/c": 1 }, 2], "d": null });
        for pointer in [
            "",
            "/a",
            "/a/0",
            "/a/1",
            "/a/0/b~0~1c",
            "/d",
            "/x",
            "/a/9",
            "a",
        ] {
            let ours: Vec<Value> = pointed_mut(&mut value.clone(), pointer)
                .into_iter()
                .map(|v| v.clone())
                .collect();
            let theirs: Vec<Value> = value
                .pointer_mut(pointer)
                .into_iter()
                .map(|v| v.clone())
                .collect();
            assert_eq!(ours, theirs, "{pointer}");
        }
    }

    #[test]
    fn json_without_the_fields_or_not_json_comes_back_as_it_was() {
        let lib = root_at(r"C:\Lib");
        let untouched = r#"{ "b": 1,  "a": "C:\\Lib\\x" }"#;
        assert_eq!(lib.store_json(untouched, &["/dest"]), untouched);
        assert_eq!(
            lib.store_json("{not json \"dest\"", &["/dest"]),
            "{not json \"dest\""
        );
        let outside = r#"{ "dest": "D:\\x", "z": 1 }"#;
        assert_eq!(lib.store_json(outside, &["/dest"]), outside);
    }

    #[test]
    fn the_resolved_spelling_of_the_library_counts_as_inside() {
        let dir = std::env::temp_dir().join(format!("ogs-data-root-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let lib = DataRoot::new(&dir);
        let canonical = std::fs::canonicalize(&dir)
            .unwrap()
            .join("gallery")
            .join("a.png");
        assert_eq!(lib.store(&canonical.to_string_lossy()), "gallery/a.png");
        let plain = dir.join("gallery").join("a.png");
        assert_eq!(lib.store(&plain.to_string_lossy()), "gallery/a.png");
        assert_eq!(lib.resolve("gallery/a.png"), plain.to_string_lossy());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
