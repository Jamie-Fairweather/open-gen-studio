//! Rewrite absolute paths stored in SQLite after the data root moves.

use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};

/// Replace `from` path prefixes with `to` across tables that store absolute paths.
pub fn rewrite_data_root_paths(conn: &Connection, from: &Path, to: &Path) -> Result<u64, String> {
    let pairs = path_rewrite_pairs(from, to);
    if pairs.is_empty() {
        return Ok(0);
    }

    let statements = [
        "UPDATE gallery_items SET path = REPLACE(path, ?1, ?2) WHERE instr(path, ?1) = 1",
        "UPDATE gallery_items SET thumbnail_path = REPLACE(thumbnail_path, ?1, ?2) WHERE thumbnail_path IS NOT NULL AND instr(thumbnail_path, ?1) = 1",
        "UPDATE gallery_items SET metadata_json = REPLACE(metadata_json, ?1, ?2) WHERE metadata_json IS NOT NULL AND instr(metadata_json, ?1) > 0",
        "UPDATE runtime_installs SET install_path = REPLACE(install_path, ?1, ?2) WHERE instr(install_path, ?1) = 1",
        "UPDATE jobs SET params_json = REPLACE(params_json, ?1, ?2) WHERE instr(params_json, ?1) > 0",
        "UPDATE download_steps SET spec_json = REPLACE(spec_json, ?1, ?2) WHERE instr(spec_json, ?1) > 0",
    ];

    let mut changed = 0u64;
    for (old, new) in &pairs {
        if old == new {
            continue;
        }
        for sql in statements {
            let n = conn
                .execute(sql, params![old, new])
                .map_err(|e| e.to_string())? as u64;
            changed += n;
        }
    }
    Ok(changed)
}

/// Open the DB file at `db_path` and rewrite path prefixes.
pub fn rewrite_data_root_paths_at(db_path: &Path, from: &Path, to: &Path) -> Result<u64, String> {
    if !db_path.is_file() {
        return Ok(0);
    }
    let conn = Connection::open(db_path).map_err(|e| e.to_string())?;
    // Wait for the app's own connection instead of failing with `database is locked`.
    conn.busy_timeout(super::BUSY_TIMEOUT)
        .map_err(|e| e.to_string())?;
    rewrite_data_root_paths(&conn, from, to)
}

/// `(old, new)` prefixes to replace, in order.
///
/// Each prefix ends in a separator, so `C:\Old` never touches `C:\Older\…` and a value
/// already rewritten (`C:\A` → `C:\A2`) is never matched again by a later pair.
/// Saved paths come in two spellings (`\\?\C:\…` from canonicalized paths, `C:\…`
/// otherwise), so both are covered whichever spelling `from` / `to` use. The
/// `\\?\` form goes first: the plain form is a substring of it.
fn path_rewrite_pairs(from: &Path, to: &Path) -> Vec<(String, String)> {
    let from_plain = strip_verbatim(&from.to_string_lossy());
    let to_plain = strip_verbatim(&to.to_string_lossy());
    let mut pairs = Vec::new();
    if let (Some(from_v), Some(to_v)) = (verbatim(&from_plain), verbatim(&to_plain)) {
        push_spellings(&mut pairs, &from_v, &to_v);
    }
    push_spellings(&mut pairs, &from_plain, &to_plain);
    pairs
}

/// The same prefix as stored natively, with forward slashes, and JSON-escaped.
fn push_spellings(pairs: &mut Vec<(String, String)>, from: &str, to: &str) {
    let from = with_trailing_sep(from);
    let to = with_trailing_sep(to);
    push_pair(pairs, &from, &to);
    // JSON / YAML often use forward slashes even on Windows.
    push_pair(pairs, &from.replace('\\', "/"), &to.replace('\\', "/"));
    let from_back = from.replace('/', "\\");
    let to_back = to.replace('/', "\\");
    push_pair(pairs, &from_back, &to_back);
    // JSON strings escape backslashes (`C:\\Users\\…`).
    push_pair(
        pairs,
        &from_back.replace('\\', "\\\\"),
        &to_back.replace('\\', "\\\\"),
    );
}

fn with_trailing_sep(path: &str) -> String {
    let sep = if path.contains('\\') || !path.contains('/') {
        '\\'
    } else {
        '/'
    };
    let trimmed = path.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return String::new();
    }
    format!("{trimmed}{sep}")
}

/// `\\?\C:\x` → `C:\x`, `\\?\UNC\srv\share` → `\\srv\share`.
fn strip_verbatim(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        path.to_string()
    }
}

/// The `\\?\` spelling of a plain Windows path; `None` for non-Windows paths.
fn verbatim(plain: &str) -> Option<String> {
    if let Some(rest) = plain.strip_prefix(r"\\") {
        return Some(format!(r"\\?\UNC\{rest}"));
    }
    let bytes = plain.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    drive.then(|| format!(r"\\?\{plain}"))
}

fn push_pair(out: &mut Vec<(String, String)>, from: &str, to: &str) {
    if from.is_empty() || from == to {
        return;
    }
    if out.iter().any(|(a, b)| a == from && b == to) {
        return;
    }
    out.push((from.to_string(), to.to_string()));
}

/// If `stored` is missing, try the same relative path under `gallery_root`.
pub fn remap_gallery_file(stored: &str, gallery_root: &Path) -> Option<PathBuf> {
    let stored_path = PathBuf::from(stored);
    if stored_path.is_file() {
        return None;
    }
    let normalized = stored.replace('\\', "/");
    if let Some(idx) = normalized.rfind("/gallery/") {
        let rel = &normalized[idx + "/gallery/".len()..];
        if !rel.is_empty() {
            let candidate = gallery_root.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(name) = stored_path.file_name() {
        let candidate = gallery_root.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::path::PathBuf;

    fn test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE gallery_items (
                id TEXT PRIMARY KEY, job_id TEXT, path TEXT NOT NULL,
                thumbnail_path TEXT, metadata_json TEXT, created_at INTEGER
             );
             CREATE TABLE runtime_installs (
                id TEXT PRIMARY KEY, engine TEXT, version TEXT,
                install_path TEXT NOT NULL, port INTEGER, status TEXT,
                error TEXT, created_at INTEGER, updated_at INTEGER
             );
             CREATE TABLE jobs (
                id TEXT PRIMARY KEY, status TEXT, kind TEXT,
                params_json TEXT NOT NULL, error TEXT,
                created_at INTEGER, updated_at INTEGER, queue_order INTEGER
             );
             CREATE TABLE download_steps (
                id TEXT PRIMARY KEY, job_id TEXT, idx INTEGER,
                step_kind TEXT, label TEXT, spec_json TEXT NOT NULL,
                status TEXT, bytes_done INTEGER, bytes_total INTEGER,
                error TEXT, updated_at INTEGER
             );",
        )
        .unwrap();
        conn
    }

    fn one(conn: &Connection, sql: &str) -> String {
        conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn rewrites_gallery_and_runtime_paths() {
        let conn = test_db();
        let from = PathBuf::from(r"C:\Old\Open Gen Studio");
        let to = PathBuf::from(r"I:\OpenGenStudio");
        conn.execute(
            "INSERT INTO gallery_items VALUES ('g1', NULL, ?1, ?2, '{}', 0)",
            params![
                r"C:\Old\Open Gen Studio\gallery\a.png",
                r"C:\Old\Open Gen Studio\gallery\thumbs\a.png"
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO runtime_installs VALUES ('r1', 'comfyui', 'v1', ?1, 8188, 'ready', NULL, 0, 0)",
            params![r"C:\Old\Open Gen Studio\runtimes\comfyui"],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO jobs VALUES ('j1', 'done', 'generate', ?1, NULL, 0, 0, 0)",
            params![r#"{"imagePath":"C:\\Old\\Open Gen Studio\\gallery\\a.png"}"#],
        )
        .unwrap();

        let n = rewrite_data_root_paths(&conn, &from, &to).unwrap();
        assert!(n >= 4);

        let path: String = conn
            .query_row("SELECT path FROM gallery_items WHERE id='g1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(path.starts_with(r"I:\OpenGenStudio"), "{path}");
        let install: String = conn
            .query_row(
                "SELECT install_path FROM runtime_installs WHERE id='r1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(install.contains(r"I:\OpenGenStudio"), "{install}");
        let params: String = conn
            .query_row("SELECT params_json FROM jobs WHERE id='j1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(
            params.contains(r"I:\\OpenGenStudio") || params.contains(r"I:\OpenGenStudio"),
            "{params}"
        );
    }

    /// Saved paths in both spellings: `\\?\`-prefixed (canonicalized) and plain.
    fn seed_mixed_spellings(conn: &Connection) {
        conn.execute(
            "INSERT INTO gallery_items VALUES ('g1', NULL, ?1, ?2, NULL, 0)",
            params![
                r"\\?\C:\Old\Open Gen Studio\gallery\a.png",
                r"C:\Old\Open Gen Studio\gallery\thumbs\a.png"
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO runtime_installs VALUES ('r1', 'comfyui', 'v1', ?1, 8188, 'ready', NULL, 0, 0)",
            params![r"\\?\C:\Old\Open Gen Studio\runtimes\comfyui"],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO jobs VALUES ('j1', 'done', 'generate', ?1, NULL, 0, 0, 0)",
            params![
                r#"{"a":"\\\\?\\C:\\Old\\Open Gen Studio\\gallery\\a.png","b":"C:/Old/Open Gen Studio/loras/x.safetensors"}"#
            ],
        )
        .unwrap();
    }

    #[test]
    fn rewrites_verbatim_prefixed_paths() {
        // Production roots are often `\\?\`-prefixed; either spelling of the roots
        // must rewrite both spellings of saved paths, keeping each row's spelling.
        for (from, to) in [
            (r"\\?\C:\Old\Open Gen Studio", r"\\?\D:\New"),
            (r"C:\Old\Open Gen Studio", r"D:\New"),
            (r"\\?\C:\Old\Open Gen Studio", r"D:\New\"),
        ] {
            let conn = test_db();
            seed_mixed_spellings(&conn);
            rewrite_data_root_paths(&conn, Path::new(from), Path::new(to)).unwrap();
            assert_eq!(
                one(&conn, "SELECT path FROM gallery_items"),
                r"\\?\D:\New\gallery\a.png",
                "{from} -> {to}"
            );
            assert_eq!(
                one(&conn, "SELECT thumbnail_path FROM gallery_items"),
                r"D:\New\gallery\thumbs\a.png",
                "{from} -> {to}"
            );
            assert_eq!(
                one(&conn, "SELECT install_path FROM runtime_installs"),
                r"\\?\D:\New\runtimes\comfyui",
                "{from} -> {to}"
            );
            assert_eq!(
                one(&conn, "SELECT params_json FROM jobs"),
                r#"{"a":"\\\\?\\D:\\New\\gallery\\a.png","b":"D:/New/loras/x.safetensors"}"#,
                "{from} -> {to}"
            );
        }
    }

    #[test]
    fn rewrite_stops_at_folder_boundaries() {
        // `C:\A` must not touch `C:\AB\…`, and `C:\A` → `C:\A2` must not apply twice.
        let conn = test_db();
        conn.execute(
            "INSERT INTO gallery_items VALUES ('g1', NULL, ?1, NULL, ?2, 0)",
            params![r"C:\A\gallery\a.png", r#"{"p":"C:\\AB\\x.png"}"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO gallery_items VALUES ('g2', NULL, ?1, NULL, NULL, 0)",
            params![r"C:\AB\gallery\b.png"],
        )
        .unwrap();
        rewrite_data_root_paths(&conn, Path::new(r"C:\A"), Path::new(r"C:\A2")).unwrap();
        assert_eq!(
            one(&conn, "SELECT path FROM gallery_items WHERE id='g1'"),
            r"C:\A2\gallery\a.png"
        );
        assert_eq!(
            one(
                &conn,
                "SELECT metadata_json FROM gallery_items WHERE id='g1'"
            ),
            r#"{"p":"C:\\AB\\x.png"}"#
        );
        assert_eq!(
            one(&conn, "SELECT path FROM gallery_items WHERE id='g2'"),
            r"C:\AB\gallery\b.png"
        );
    }

    #[test]
    fn remaps_missing_gallery_file_under_new_root() {
        let gallery =
            std::env::temp_dir().join(format!("oga-gallery-remap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&gallery);
        let day = gallery.join("2026-01-01");
        std::fs::create_dir_all(&day).unwrap();
        let file = day.join("car.png");
        std::fs::write(&file, b"x").unwrap();

        let stale = r"C:\Users\jamie\AppData\Roaming\test\gallery\2026-01-01\car.png";
        let remapped = remap_gallery_file(stale, &gallery).unwrap();
        assert_eq!(remapped, file);
        assert!(remap_gallery_file(file.to_str().unwrap(), &gallery).is_none());
        let _ = std::fs::remove_dir_all(&gallery);
    }
}
