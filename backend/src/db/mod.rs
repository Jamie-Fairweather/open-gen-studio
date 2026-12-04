mod downloads;
mod gallery;
mod jobs;
mod migrate;
mod model_assets;
mod path_rewrite;
mod prompts;
mod runtimes;
mod settings;
mod types;

/// Throwaway job DBs for other modules' tests.
#[cfg(test)]
pub(crate) use jobs::tests as job_tests;
pub use jobs::Transition;
pub use model_assets::{asset_key, ModelAsset, BACKFILL_SETTING};
pub use path_rewrite::{remap_gallery_file, rewrite_data_root_paths_at};
pub use prompts::{PromptEntry, PromptList};
pub use settings::SettingKey;

use rusqlite::Connection;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use types::{
    DownloadJobRow, DownloadKind, DownloadStatus, DownloadStepKind, DownloadStepRow,
    GalleryBlueprint, GalleryFilter, GalleryItem, Job, JobKind, JobStatus, PageCursor,
    RuntimeInstall, RuntimeInstallState, RuntimeStatus,
};

pub struct Db {
    conn: Connection,
}

/// How long a statement waits for another connection's lock before failing with
/// `database is locked`. Set on the app connection and on the path-rewrite helper's.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Most rows one page of the gallery or History list may hold.
pub const PAGE_MAX: u32 = 500;

/// Rows a page query should fetch for `limit`: one extra, so [`finish_page`] can tell
/// whether another page follows without a second query.
fn page_fetch(limit: u32) -> i64 {
    i64::from(limit.clamp(1, PAGE_MAX)) + 1
}

/// Trim a [`page_fetch`]-sized result back to `limit` rows. The next page starts after the
/// last row kept, and only when the extra row came back.
fn finish_page<T>(mut rows: Vec<(T, PageCursor)>, limit: u32) -> (Vec<T>, Option<PageCursor>) {
    let limit = limit.clamp(1, PAGE_MAX) as usize;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next = if more {
        rows.last().map(|(_, cursor)| *cursor)
    } else {
        None
    };
    (rows.into_iter().map(|(row, _)| row).collect(), next)
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Db {
    /// Open `open-gen-studio.db` under `app_data_dir` (creating the folder) and upgrade it.
    /// Fails on a DB written by a newer app version instead of touching it.
    pub fn open(app_data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(app_data_dir).map_err(|e| e.to_string())?;
        let path = app_data_dir.join("open-gen-studio.db");
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        conn.busy_timeout(BUSY_TIMEOUT).map_err(|e| e.to_string())?;
        conn.pragma_update(None, "foreign_keys", true)
            .map_err(|e| e.to_string())?;
        let db = Self { conn };
        db.migrate()?;
        if let Err(e) = db.scrub_download_error_secrets() {
            log::warn!("could not scrub API keys from saved download errors: {e}");
        }
        Ok(db)
    }

    /// Release the on-disk SQLite handle (e.g. before relocating the data dir).
    /// Replaces the connection with an empty in-memory DB so callers can still
    /// hold `AppState` until process exit / relaunch. That memory DB has **no
    /// tables** — call [`Self::reopen`] if the process will keep serving commands.
    pub fn close_disk(&mut self) -> Result<(), String> {
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        let mem = Connection::open_in_memory().map_err(|e| e.to_string())?;
        self.conn = mem;
        Ok(())
    }

    /// Open (or re-migrate) the on-disk DB after [`Self::close_disk`].
    ///
    /// Unlike [`Self::open`] this never creates a database: the library being reopened
    /// always had one, so a missing file means the wrong folder (or a failed move), and
    /// a fresh empty DB there would look like the whole library was lost.
    pub fn reopen(&mut self, app_data_dir: &Path) -> Result<(), String> {
        let path = app_data_dir.join("open-gen-studio.db");
        if !path.is_file() {
            return Err(format!("library database not found: {}", path.display()));
        }
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        *self = Self::open(app_data_dir)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_dir() -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ogs-db-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn close_disk_drops_settings_until_reopen() {
        let dir = tmp_dir();
        let mut db = Db::open(&dir).unwrap();
        db.set_setting("gpu_vendor", "nvidia").unwrap();
        db.close_disk().unwrap();
        let err = db.set_setting("gpu_vendor", "amd").unwrap_err();
        assert!(
            err.contains("no such table: settings"),
            "empty memory DB should reject writes: {err}"
        );
        db.reopen(&dir).unwrap();
        db.set_setting("gpu_vendor", "amd").unwrap();
        assert_eq!(
            db.get_setting("gpu_vendor").unwrap().as_deref(),
            Some("amd")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reopen_never_creates_an_empty_db() {
        let dir = tmp_dir();
        let mut db = Db::open(&dir).unwrap();
        db.close_disk().unwrap();
        let empty = dir.join("moved-away");
        let err = db.reopen(&empty).unwrap_err();
        assert!(err.contains("not found"), "{err}");
        assert!(!empty.exists(), "must not create a folder or DB");
        db.reopen(&dir).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_sets_busy_timeout() {
        let dir = tmp_dir();
        let db = Db::open(&dir).unwrap();
        let ms: i64 = db
            .conn
            .pragma_query_value(None, "busy_timeout", |row| row.get(0))
            .unwrap();
        assert_eq!(ms, BUSY_TIMEOUT.as_millis() as i64);
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_refuses_db_from_newer_app() {
        let dir = tmp_dir();
        {
            let conn = Connection::open(dir.join("open-gen-studio.db")).unwrap();
            conn.pragma_update(None, "user_version", 999).unwrap();
        }
        let err = Db::open(&dir).err().expect("newer DB must be refused");
        assert!(err.contains("newer version of Open Gen Studio"), "{err}");
        let conn = Connection::open(dir.join("open-gen-studio.db")).unwrap();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 999, "refused DB must be left as it was");
        drop(conn);
        let _ = fs::remove_dir_all(&dir);
    }
}
