mod chat;
mod data_path;
mod downloads;
mod gallery;
mod jobs;
mod migrate;
mod model_assets;
mod prompts;
mod runtimes;
mod settings;
mod types;

pub use chat::{
    AssetRole, ChatAsset, ChatMessage, ChatMessageUpdate, ChatRole, ChatStatus, ChatThread,
    NewChatMessage,
};
pub use gallery::FoundGalleryFile;
/// Throwaway job DBs for other modules' tests.
#[cfg(test)]
pub(crate) use jobs::tests as job_tests;
pub use jobs::Transition;
pub use model_assets::{asset_key, ModelAsset, BACKFILL_SETTING};
pub use prompts::{PromptEntry, PromptList};
pub use settings::SettingKey;

use data_path::DataRoot;
use rusqlite::Connection;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use types::{
    DownloadJobRow, DownloadKind, DownloadStatus, DownloadStepKind, DownloadStepRow,
    GalleryBlueprint, GalleryChatFilter, GalleryFilter, GalleryItem, Job, JobKind, JobStatus,
    PageCursor, RuntimeInstall, RuntimeInstallState, RuntimeStatus,
};

pub struct Db {
    conn: Connection,
    /// The library folder this DB lives in. Saved paths inside it are stored relative to
    /// it and resolved against it when read (see [`data_path`]).
    root: DataRoot,
}

/// How long a statement waits for another connection's lock before failing with
/// `database is locked`.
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
        // Tests open hundreds of throwaway file DBs. With SQLite's safe defaults every
        // commit writes a journal file and waits for the disk to confirm it, which makes
        // the DB tests 20-40x slower on CI runners. Only crash safety is lost, which
        // doesn't matter for temp files; the app keeps the defaults.
        #[cfg(test)]
        conn.execute_batch("PRAGMA journal_mode = MEMORY; PRAGMA synchronous = OFF;")
            .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "foreign_keys", true)
            .map_err(|e| e.to_string())?;
        let db = Self {
            conn,
            root: DataRoot::new(app_data_dir),
        };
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

    /// What a library saves, all under `root` (plus one image from outside it).
    fn save_library_rows(db: &Db, root: &Path) -> String {
        let at = |rel: &str| root.join(rel).to_string_lossy().into_owned();
        let item = db
            .add_gallery_item(
                None,
                &at(r"gallery\2026-01-01\a.png"),
                Some(&at(r"previews\a.webp")),
                "{}",
            )
            .unwrap();
        db.upsert_runtime(&RuntimeInstall {
            id: "comfyui".into(),
            engine: "comfyui".into(),
            version: "v1".into(),
            install_path: at(r"runtimes\comfyui"),
            port: None,
            install_state: RuntimeInstallState::Installed,
            status: RuntimeStatus::Stopped,
            error: None,
            last_start_error: None,
            created_at: 0,
            updated_at: 0,
        })
        .unwrap();
        let params = serde_json::json!({ "sourceId": item.id, "sourcePath": at(r"gallery\2026-01-01\a.png") });
        db.create_job(JobKind::Upscale, &params.to_string())
            .unwrap();
        db.insert_download_job(&DownloadJobRow {
            id: "d1".into(),
            job_key: "upscale:x".into(),
            title: "x".into(),
            spec: crate::download_manager::DownloadSpec::Upscale { id: "x".into() },
            status: DownloadStatus::Done,
            error: None,
            sort_order: 0,
            created_at: 0,
            updated_at: 0,
            started_at: None,
            finished_at: None,
        })
        .unwrap();
        db.insert_download_step(&DownloadStepRow {
            id: "s1".into(),
            job_id: "d1".into(),
            idx: 0,
            step_kind: DownloadStepKind::Http,
            label: "x".into(),
            spec_json: serde_json::json!({ "url": "https://x", "dest": at(r"models\x.pth") })
                .to_string(),
            status: DownloadStatus::Done,
            bytes_done: 0,
            bytes_total: None,
            error: None,
            updated_at: 0,
        })
        .unwrap();
        let session = serde_json::json!({
            "v": 1,
            "imageToPrompt": { "imagePaths": [at(r"gallery\2026-01-01\a.png")] },
            "startImage": {
                "path": at(r"prompt-tools\upload_start.png"),
                "maskPath": at(r"prompt-tools\upload_mask.png"),
            },
        });
        db.set_setting(SettingKey::StudioSession.as_str(), &session.to_string())
            .unwrap();
        let chat = serde_json::json!({
            "v": 1,
            "threadId": "t1",
            "drafts": { "t1": { "text": "this one", "pictures": [{
                "input": { "kind": "file", "path": at(r"prompt-tools\upload_chat.png") },
                "path": at(r"prompt-tools\upload_chat.png"),
            }] } },
        });
        db.set_setting(SettingKey::ChatSession.as_str(), &chat.to_string())
            .unwrap();
        item.id
    }

    #[test]
    fn saved_paths_follow_the_library_to_a_new_folder() {
        let parent = tmp_dir();
        let old = parent.join("Old Library");
        let new = parent.join("NEW");
        let id = {
            let db = Db::open(&old).unwrap();
            let id = save_library_rows(&db, &old);
            // Stored relative: nothing in the file names the folder.
            let raw: String = db
                .conn
                .query_row("SELECT path FROM gallery_items", [], |r| r.get(0))
                .unwrap();
            assert_eq!(raw, "gallery/2026-01-01/a.png");
            id
        };
        fs::rename(&old, &new).unwrap();

        let db = Db::open(&new).unwrap();
        let at = |rel: &str| new.join(rel).to_string_lossy().into_owned();
        let item = db.get_gallery_item(&id).unwrap().unwrap();
        assert_eq!(item.path, at(r"gallery\2026-01-01\a.png"));
        assert_eq!(item.thumbnail_path, Some(at(r"previews\a.webp")));
        assert_eq!(
            db.get_runtime_by_engine("comfyui")
                .unwrap()
                .unwrap()
                .install_path,
            at(r"runtimes\comfyui")
        );
        let job = &db.list_jobs().unwrap()[0];
        let params: serde_json::Value = serde_json::from_str(&job.params_json).unwrap();
        assert_eq!(params["sourcePath"], at(r"gallery\2026-01-01\a.png"));
        let step = &db.list_download_steps("d1").unwrap()[0];
        let spec: serde_json::Value = serde_json::from_str(&step.spec_json).unwrap();
        assert_eq!(spec["dest"], at(r"models\x.pth"));
        let session: serde_json::Value = serde_json::from_str(
            &db.get_setting(SettingKey::StudioSession.as_str())
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            session["imageToPrompt"]["imagePaths"],
            serde_json::json!([at(r"gallery\2026-01-01\a.png")])
        );
        // The Vary start image and its mask follow too, and the upload sweep keeps them.
        assert_eq!(
            session["startImage"]["path"],
            at(r"prompt-tools\upload_start.png")
        );
        // A picture waiting in a Chat draft follows too, and the sweep keeps it.
        let chat: serde_json::Value = serde_json::from_str(
            &db.get_setting(SettingKey::ChatSession.as_str())
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            chat["drafts"]["t1"]["pictures"][0]["input"]["path"],
            at(r"prompt-tools\upload_chat.png")
        );
        assert_eq!(
            db.session_paths().unwrap(),
            vec![
                at(r"gallery\2026-01-01\a.png"),
                at(r"prompt-tools\upload_start.png"),
                at(r"prompt-tools\upload_mask.png"),
                at(r"prompt-tools\upload_chat.png"),
                at(r"prompt-tools\upload_chat.png"),
            ]
        );
        let listed: std::collections::HashMap<_, _> =
            db.list_settings().unwrap().into_iter().collect();
        assert_eq!(
            listed[SettingKey::StudioSession.as_str()],
            session.to_string()
        );
        drop(db);
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn paths_outside_the_library_are_saved_whole() {
        let dir = tmp_dir();
        let db = Db::open(&dir).unwrap();
        let outside = dir
            .parent()
            .unwrap()
            .join("elsewhere")
            .join("photo.png")
            .to_string_lossy()
            .into_owned();
        let item = db.add_gallery_item(None, &outside, None, "{}").unwrap();
        let raw: String = db
            .conn
            .query_row("SELECT path FROM gallery_items", [], |r| r.get(0))
            .unwrap();
        assert_eq!(raw, outside);
        assert_eq!(
            db.get_gallery_item(&item.id).unwrap().unwrap().path,
            outside
        );
        drop(db);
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

    /// Test DBs skip the journal file and the disk syncs (see [`Db::open`]).
    #[test]
    fn test_dbs_skip_the_journal_file_and_disk_syncs() {
        let dir = tmp_dir();
        let db = Db::open(&dir).unwrap();
        let journal: String = db
            .conn
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(journal, "memory");
        let synchronous: i64 = db
            .conn
            .pragma_query_value(None, "synchronous", |row| row.get(0))
            .unwrap();
        assert_eq!(synchronous, 0, "synchronous should be OFF");
        db.set_setting("gpu_vendor", "nvidia").unwrap();
        assert!(
            !dir.join("open-gen-studio.db-journal").exists(),
            "no journal file should be left on disk"
        );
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
