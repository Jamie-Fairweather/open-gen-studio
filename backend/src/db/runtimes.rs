use rusqlite::{params, OptionalExtension, Row};

use super::data_path::DataRoot;
use super::{now_secs, Db, RuntimeInstall, RuntimeInstallState, RuntimeStatus};

const RUNTIME_COLUMNS: &str = "id, engine, version, install_path, port, install_state, status, \
     error, last_start_error, created_at, updated_at";

/// A runtime row, its install folder resolved under the library folder `root`.
fn runtime_from_row(row: &Row<'_>, root: &DataRoot) -> rusqlite::Result<RuntimeInstall> {
    let install_state: String = row.get(5)?;
    let status: String = row.get(6)?;
    Ok(RuntimeInstall {
        id: row.get(0)?,
        engine: row.get(1)?,
        version: row.get(2)?,
        install_path: root.resolve(&row.get::<_, String>(3)?),
        port: row.get(4)?,
        install_state: RuntimeInstallState::parse(&install_state),
        status: RuntimeStatus::parse(&status),
        error: row.get(7)?,
        last_start_error: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

impl Db {
    pub fn list_runtimes(&self) -> Result<Vec<RuntimeInstall>, String> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {RUNTIME_COLUMNS} FROM runtime_installs ORDER BY created_at DESC"
            ))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| runtime_from_row(row, &self.root))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn get_runtime_by_engine(&self, engine: &str) -> Result<Option<RuntimeInstall>, String> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {RUNTIME_COLUMNS} FROM runtime_installs
                     WHERE engine = ?1 ORDER BY updated_at DESC LIMIT 1"
                ),
                params![engine],
                |row| runtime_from_row(row, &self.root),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    fn get_runtime(&self, id: &str) -> Result<RuntimeInstall, String> {
        self.conn
            .query_row(
                &format!("SELECT {RUNTIME_COLUMNS} FROM runtime_installs WHERE id = ?1"),
                params![id],
                |row| runtime_from_row(row, &self.root),
            )
            .map_err(|e| e.to_string())
    }

    /// Record where / which version is on disk. An existing row keeps its install state,
    /// process status and errors: those belong to the runtime job and the start path.
    pub fn upsert_runtime(&self, runtime: &RuntimeInstall) -> Result<(), String> {
        self.conn
            .execute(
                &format!(
                    "INSERT INTO runtime_installs ({RUNTIME_COLUMNS})
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                     ON CONFLICT(id) DO UPDATE SET
                       version = excluded.version,
                       install_path = excluded.install_path,
                       port = excluded.port,
                       updated_at = excluded.updated_at"
                ),
                params![
                    runtime.id,
                    runtime.engine,
                    runtime.version,
                    self.root.store(&runtime.install_path),
                    runtime.port,
                    runtime.install_state.as_str(),
                    runtime.status.as_str(),
                    runtime.error,
                    runtime.last_start_error,
                    runtime.created_at,
                    runtime.updated_at,
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Set the process status. `last_start_error` replaces the stored one (`None` clears it).
    pub fn update_runtime_status(
        &self,
        id: &str,
        status: RuntimeStatus,
        port: Option<i64>,
        last_start_error: Option<&str>,
    ) -> Result<RuntimeInstall, String> {
        let ts = now_secs();
        self.conn
            .execute(
                "UPDATE runtime_installs
                 SET status = ?1, port = COALESCE(?2, port), last_start_error = ?3, updated_at = ?4
                 WHERE id = ?5",
                params![status.as_str(), port, last_start_error, ts, id],
            )
            .map_err(|e| e.to_string())?;
        self.get_runtime(id)
    }

    /// Set the install state. `error` is the install failure (`None` clears it).
    pub fn set_runtime_install_state(
        &self,
        id: &str,
        install_state: RuntimeInstallState,
        error: Option<&str>,
    ) -> Result<RuntimeInstall, String> {
        let ts = now_secs();
        self.conn
            .execute(
                "UPDATE runtime_installs SET install_state = ?1, error = ?2, updated_at = ?3
                 WHERE id = ?4",
                params![install_state.as_str(), error, ts, id],
            )
            .map_err(|e| e.to_string())?;
        self.get_runtime(id)
    }

    /// Mark `engine` as installing for the length of a runtime job. First installs get a
    /// placeholder row (empty path) so every "is it installing?" check sees it. Its id is the
    /// engine name, the same id the configure step writes, so the screens never see two rows
    /// for one install.
    pub fn begin_runtime_install(
        &self,
        engine: &str,
        version: &str,
        port: Option<i64>,
    ) -> Result<RuntimeInstall, String> {
        if let Some(existing) = self.get_runtime_by_engine(engine)? {
            // A start error from before the reinstall says nothing about the new files.
            self.conn
                .execute(
                    "UPDATE runtime_installs SET last_start_error = NULL WHERE id = ?1",
                    params![existing.id],
                )
                .map_err(|e| e.to_string())?;
            return self.set_runtime_install_state(
                &existing.id,
                RuntimeInstallState::Installing,
                None,
            );
        }
        let ts = now_secs();
        let placeholder = RuntimeInstall {
            id: engine.into(),
            engine: engine.into(),
            version: version.into(),
            install_path: String::new(),
            port,
            install_state: RuntimeInstallState::Installing,
            status: RuntimeStatus::Stopped,
            error: None,
            last_start_error: None,
            created_at: ts,
            updated_at: ts,
        };
        self.upsert_runtime(&placeholder)?;
        self.get_runtime(&placeholder.id)
    }

    /// No ComfyUI process survives an app restart: clear stale process status and start errors.
    pub fn reset_runtime_processes_on_startup(&self) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE runtime_installs SET status = ?1, last_start_error = NULL
                 WHERE status != ?1 OR last_start_error IS NOT NULL",
                params![RuntimeStatus::Stopped.as_str()],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_db() -> (Db, std::path::PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ogs-runtimes-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        (Db::open(&dir).unwrap(), dir)
    }

    fn installed_row(db: &Db) -> RuntimeInstall {
        let rt = RuntimeInstall {
            id: "rt1".into(),
            engine: "comfyui".into(),
            version: "v1".into(),
            install_path: "C:/ogs/portable".into(),
            port: Some(8188),
            install_state: RuntimeInstallState::Installed,
            status: RuntimeStatus::Stopped,
            error: None,
            last_start_error: None,
            created_at: 1,
            updated_at: 1,
        };
        db.upsert_runtime(&rt).unwrap();
        rt
    }

    #[test]
    fn failed_start_keeps_install_usable() {
        let (db, dir) = tmp_db();
        let rt = installed_row(&db);
        db.update_runtime_status(&rt.id, RuntimeStatus::Starting, Some(8188), None)
            .unwrap();
        let after = db
            .update_runtime_status(
                &rt.id,
                RuntimeStatus::Stopped,
                Some(8188),
                Some("ComfyUI did not become healthy on port 8188 in time."),
            )
            .unwrap();
        assert_eq!(after.install_state, RuntimeInstallState::Installed);
        assert_eq!(after.status, RuntimeStatus::Stopped);
        assert!(after.error.is_none());
        assert!(after
            .last_start_error
            .as_deref()
            .unwrap_or_default()
            .contains("in time"));
        assert!(after.ensure_installed().is_ok());

        // The next start clears the old start error.
        let restarted = db
            .update_runtime_status(&rt.id, RuntimeStatus::Starting, None, None)
            .unwrap();
        assert!(restarted.last_start_error.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reinstall_marks_existing_row_installing() {
        let (db, dir) = tmp_db();
        let rt = installed_row(&db);
        db.update_runtime_status(&rt.id, RuntimeStatus::Stopped, None, Some("timed out"))
            .unwrap();
        let row = db
            .begin_runtime_install("comfyui", "v2", Some(8188))
            .unwrap();
        assert_eq!(row.id, rt.id);
        assert_eq!(row.install_state, RuntimeInstallState::Installing);
        // The old start error would otherwise bring the banner back once the reinstall ends.
        assert!(row.last_start_error.is_none());
        assert_eq!(row.install_path, rt.install_path);
        assert!(row.ensure_installed().is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_install_creates_installing_placeholder() {
        let (db, dir) = tmp_db();
        let row = db
            .begin_runtime_install("comfyui", "v1", Some(8188))
            .unwrap();
        assert_eq!(row.install_state, RuntimeInstallState::Installing);
        assert!(row.install_path.is_empty());
        // Stable id, not a random one: the screens key runtime rows by id.
        assert_eq!(row.id, "comfyui");
        assert_eq!(
            db.get_runtime_by_engine("comfyui").unwrap().unwrap().id,
            row.id
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn configure_upsert_does_not_end_the_install_early() {
        let (db, dir) = tmp_db();
        let placeholder = db
            .begin_runtime_install("comfyui", "v1", Some(8188))
            .unwrap();
        // What the configure step writes mid-job.
        let configured = RuntimeInstall {
            install_path: "C:/ogs/portable".into(),
            install_state: RuntimeInstallState::Installed,
            ..placeholder.clone()
        };
        db.upsert_runtime(&configured).unwrap();
        let row = db.get_runtime_by_engine("comfyui").unwrap().unwrap();
        assert_eq!(row.install_path, "C:/ogs/portable");
        assert_eq!(row.install_state, RuntimeInstallState::Installing);

        let done = db
            .set_runtime_install_state(&row.id, RuntimeInstallState::Installed, None)
            .unwrap();
        assert!(done.ensure_installed().is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_reset_clears_process_state_only() {
        let (db, dir) = tmp_db();
        let rt = installed_row(&db);
        db.update_runtime_status(&rt.id, RuntimeStatus::Running, None, None)
            .unwrap();
        db.set_runtime_install_state(&rt.id, RuntimeInstallState::Failed, Some("boom"))
            .unwrap();
        db.reset_runtime_processes_on_startup().unwrap();
        let row = db.get_runtime_by_engine("comfyui").unwrap().unwrap();
        assert_eq!(row.status, RuntimeStatus::Stopped);
        assert_eq!(row.install_state, RuntimeInstallState::Failed);
        assert_eq!(row.error.as_deref(), Some("boom"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn v5_migration_turns_legacy_start_error_into_start_error() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ogs-runtimes-v4-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        {
            let conn = rusqlite::Connection::open(dir.join("open-gen-studio.db")).unwrap();
            conn.execute_batch(
                "CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
                 CREATE TABLE jobs (id TEXT PRIMARY KEY NOT NULL, status TEXT NOT NULL,
                   kind TEXT NOT NULL DEFAULT 'generate', params_json TEXT NOT NULL DEFAULT '{}',
                   error TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                   queue_order INTEGER NOT NULL DEFAULT 0);
                 CREATE TABLE gallery_items (id TEXT PRIMARY KEY NOT NULL, job_id TEXT,
                   path TEXT NOT NULL, thumbnail_path TEXT,
                   metadata_json TEXT NOT NULL DEFAULT '{}', created_at INTEGER NOT NULL);
                 CREATE TABLE runtime_installs (id TEXT PRIMARY KEY NOT NULL, engine TEXT NOT NULL,
                   version TEXT NOT NULL, install_path TEXT NOT NULL, port INTEGER,
                   status TEXT NOT NULL, error TEXT, created_at INTEGER NOT NULL,
                   updated_at INTEGER NOT NULL);
                 CREATE TABLE download_jobs (id TEXT PRIMARY KEY NOT NULL,
                   job_key TEXT NOT NULL UNIQUE, title TEXT NOT NULL, kind TEXT NOT NULL,
                   status TEXT NOT NULL, error TEXT, sort_order INTEGER NOT NULL DEFAULT 0,
                   created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                   started_at INTEGER, finished_at INTEGER);
                 CREATE TABLE download_steps (id TEXT PRIMARY KEY NOT NULL,
                   job_id TEXT NOT NULL, idx INTEGER NOT NULL, step_kind TEXT NOT NULL,
                   label TEXT NOT NULL, spec_json TEXT NOT NULL DEFAULT '{}',
                   status TEXT NOT NULL, bytes_done INTEGER NOT NULL DEFAULT 0,
                   bytes_total INTEGER, error TEXT, updated_at INTEGER NOT NULL);
                 INSERT INTO runtime_installs VALUES
                   ('rt1', 'comfyui', 'v1', 'C:/ogs/portable', 8188, 'error',
                    'did not become healthy', 1, 1);
                 PRAGMA user_version = 4;",
            )
            .unwrap();
        }
        let db = Db::open(&dir).unwrap();
        let row = db.get_runtime_by_engine("comfyui").unwrap().unwrap();
        assert_eq!(row.install_state, RuntimeInstallState::Installed);
        assert_eq!(row.status, RuntimeStatus::Stopped);
        assert!(row.error.is_none());
        assert_eq!(
            row.last_start_error.as_deref(),
            Some("did not become healthy")
        );
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }
}
