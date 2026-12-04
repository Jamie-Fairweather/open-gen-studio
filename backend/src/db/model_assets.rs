//! The install ledger (`model_assets`): one row per model file that finished a verified
//! download. Rows are keyed by the file's path under the models folder, so they survive a
//! library move, and every write checks that path with [`safe_path::safe_relative_path`].

use rusqlite::params;

use super::Db;
use crate::safe_path;

/// One model file the app downloaded, checked and moved into place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelAsset {
    /// Path under the models folder, always `/`-separated (see [`asset_key`]).
    pub rel_path: String,
    /// Where it was downloaded from (no credentials).
    pub url: String,
    /// Size in bytes when it was recorded. A file on disk with another size is not this one.
    pub size: u64,
    /// SHA-256 the download was checked against, when it had one.
    pub sha256: Option<String>,
    /// Unix seconds when the download finished.
    pub completed_at: i64,
}

/// Settings key the v7 migration sets to `pending` so the one-time back-fill of files
/// installed before the ledger existed runs on the next launch (see `model_assets`).
pub const BACKFILL_SETTING: &str = "model_assets_backfill";

/// The ledger key for `rel` (a path under the models folder): checked with
/// [`safe_path::safe_relative_path`], then joined with `/` so `vae\a` and `vae/a` are one row.
///
/// # Errors
/// When `rel` could lead outside the models folder.
pub fn asset_key(rel: &str) -> Result<String, String> {
    let path = safe_path::safe_relative_path(rel)?;
    let parts: Vec<&str> = path
        .components()
        .map(|c| c.as_os_str().to_str().ok_or("path is not UTF-8"))
        .collect::<Result<_, _>>()?;
    Ok(parts.join("/"))
}

fn row_to_asset(row: &rusqlite::Row<'_>) -> rusqlite::Result<ModelAsset> {
    Ok(ModelAsset {
        rel_path: row.get(0)?,
        url: row.get(1)?,
        size: row.get::<_, i64>(2)?.max(0) as u64,
        sha256: row.get(3)?,
        completed_at: row.get(4)?,
    })
}

impl Db {
    /// Record a finished download, replacing any older row for the same path.
    ///
    /// # Errors
    /// When the path is unsafe, or on a DB error.
    pub fn record_model_asset(&self, asset: &ModelAsset) -> Result<(), String> {
        self.write_model_asset(asset, "INSERT OR REPLACE")
    }

    /// Record `asset` only when its path has no row yet (the back-fill never overwrites a
    /// real download). Returns whether a row was added.
    ///
    /// # Errors
    /// When the path is unsafe, or on a DB error.
    pub fn add_model_asset_if_missing(&self, asset: &ModelAsset) -> Result<bool, String> {
        let before = self.conn.total_changes();
        self.write_model_asset(asset, "INSERT OR IGNORE")?;
        Ok(self.conn.total_changes() > before)
    }

    fn write_model_asset(&self, asset: &ModelAsset, verb: &str) -> Result<(), String> {
        let key = asset_key(&asset.rel_path)?;
        self.conn
            .execute(
                &format!(
                    "{verb} INTO model_assets (rel_path, url, size, sha256, completed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)"
                ),
                params![
                    key,
                    asset.url,
                    asset.size as i64,
                    asset.sha256,
                    asset.completed_at
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Every recorded model file.
    ///
    /// # Errors
    /// On a DB error.
    pub fn list_model_assets(&self) -> Result<Vec<ModelAsset>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT rel_path, url, size, sha256, completed_at FROM model_assets
                 ORDER BY rel_path",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], row_to_asset)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// Forget the rows for files that were deleted. Unsafe paths are skipped (they can
    /// have no row).
    ///
    /// # Errors
    /// On a DB error.
    pub fn delete_model_assets<S: AsRef<str>>(&self, rel_paths: &[S]) -> Result<(), String> {
        for rel in rel_paths {
            let Ok(key) = asset_key(rel.as_ref()) else {
                continue;
            };
            self.conn
                .execute("DELETE FROM model_assets WHERE rel_path = ?1", params![key])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::temp_db;

    fn asset(rel: &str, size: u64) -> ModelAsset {
        ModelAsset {
            rel_path: rel.into(),
            url: "https://example.com/m.safetensors".into(),
            size,
            sha256: None,
            completed_at: 1,
        }
    }

    #[test]
    fn keys_are_checked_and_use_forward_slashes() {
        assert_eq!(
            asset_key("vae\\ae.safetensors").unwrap(),
            "vae/ae.safetensors"
        );
        assert_eq!(
            asset_key("loras/flux/x.safetensors").unwrap(),
            "loras/flux/x.safetensors"
        );
        for bad in ["", "../x", "C:x", "\\x", "a/../b", "a:b", "x."] {
            assert!(asset_key(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn record_replaces_and_backfill_never_overwrites() {
        let t = temp_db();
        t.db.record_model_asset(&asset("vae\\ae.safetensors", 10))
            .unwrap();
        t.db.record_model_asset(&asset("vae/ae.safetensors", 20))
            .unwrap();
        let rows = t.db.list_model_assets().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].rel_path, "vae/ae.safetensors");
        assert_eq!(rows[0].size, 20);

        assert!(!t
            .db
            .add_model_asset_if_missing(&asset("vae/ae.safetensors", 5))
            .unwrap());
        assert!(t
            .db
            .add_model_asset_if_missing(&asset("unet/b.safetensors", 5))
            .unwrap());
        let rows = t.db.list_model_assets().unwrap();
        assert_eq!(rows[0].size, 5, "unet/b sorts first");
        assert_eq!(rows[1].size, 20, "real download kept");
    }

    #[test]
    fn unsafe_paths_are_never_written() {
        let t = temp_db();
        for bad in ["../outside.safetensors", "C:\\x.safetensors", "vae/x:ads"] {
            assert!(t.db.record_model_asset(&asset(bad, 1)).is_err(), "{bad:?}");
        }
        assert!(t.db.list_model_assets().unwrap().is_empty());
    }

    #[test]
    fn delete_forgets_rows() {
        let t = temp_db();
        t.db.record_model_asset(&asset("vae/a.safetensors", 1))
            .unwrap();
        t.db.record_model_asset(&asset("vae/b.safetensors", 1))
            .unwrap();
        t.db.delete_model_assets(&["vae\\a.safetensors", "../nope"])
            .unwrap();
        let rows = t.db.list_model_assets().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].rel_path, "vae/b.safetensors");
    }
}
