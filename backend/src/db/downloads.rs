use rusqlite::{params, OptionalExtension};
use std::collections::HashMap;

use super::data_path::DataRoot;
use super::{now_secs, Db, DownloadJobRow, DownloadStatus, DownloadStepRow};

/// The paths in `download_steps.spec_json` (JSON pointers), stored relative to the library
/// folder: where an http step writes its file.
pub(super) const STEP_PATH_FIELDS: &[&str] = &["/dest"];

impl Db {
    fn map_download_job(row: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadJobRow> {
        Ok(DownloadJobRow {
            id: row.get(0)?,
            job_key: row.get(1)?,
            title: row.get(2)?,
            spec: row.get(3)?,
            status: row.get(4)?,
            error: row.get(5)?,
            sort_order: row.get(6)?,
            created_at: row.get(7)?,
            updated_at: row.get(8)?,
            started_at: row.get(9)?,
            finished_at: row.get(10)?,
        })
    }

    /// A step row, the paths in its spec resolved under the library folder `root`.
    fn map_download_step(
        row: &rusqlite::Row<'_>,
        root: &DataRoot,
    ) -> rusqlite::Result<DownloadStepRow> {
        let spec_json: String = row.get(5)?;
        Ok(DownloadStepRow {
            id: row.get(0)?,
            job_id: row.get(1)?,
            idx: row.get(2)?,
            step_kind: row.get(3)?,
            label: row.get(4)?,
            spec_json: root.resolve_json(&spec_json, STEP_PATH_FIELDS),
            status: row.get(6)?,
            bytes_done: row.get(7)?,
            bytes_total: row.get(8)?,
            error: row.get(9)?,
            updated_at: row.get(10)?,
        })
    }

    pub fn get_download_job_by_key(&self, job_key: &str) -> Result<Option<DownloadJobRow>, String> {
        self.conn
            .query_row(
                "SELECT id, job_key, title, spec_json, status, error, sort_order,
                        created_at, updated_at, started_at, finished_at
                 FROM download_jobs WHERE job_key = ?1",
                params![job_key],
                Self::map_download_job,
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn get_download_job(&self, id: &str) -> Result<Option<DownloadJobRow>, String> {
        self.conn
            .query_row(
                "SELECT id, job_key, title, spec_json, status, error, sort_order,
                        created_at, updated_at, started_at, finished_at
                 FROM download_jobs WHERE id = ?1",
                params![id],
                Self::map_download_job,
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn list_download_jobs_by_status(
        &self,
        statuses: &[DownloadStatus],
    ) -> Result<Vec<DownloadJobRow>, String> {
        if statuses.is_empty() {
            return Ok(vec![]);
        }
        let placeholders = statuses
            .iter()
            .enumerate()
            .map(|(i, _)| format!("?{}", i + 1))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT id, job_key, title, spec_json, status, error, sort_order,
                    created_at, updated_at, started_at, finished_at
             FROM download_jobs WHERE status IN ({placeholders})
             ORDER BY sort_order ASC, created_at ASC"
        );
        let mut stmt = self.conn.prepare(&sql).map_err(|e| e.to_string())?;
        let params = statuses
            .iter()
            .map(|s| s as &dyn rusqlite::ToSql)
            .collect::<Vec<_>>();
        let rows = stmt
            .query_map(params.as_slice(), Self::map_download_job)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn list_download_history(&self, limit: i64) -> Result<Vec<DownloadJobRow>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, job_key, title, spec_json, status, error, sort_order,
                        created_at, updated_at, started_at, finished_at
                 FROM download_jobs
                 WHERE status IN ('done', 'error', 'cancelled')
                 ORDER BY COALESCE(finished_at, updated_at) DESC
                 LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit], Self::map_download_job)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn next_download_sort_order(&self) -> Result<i64, String> {
        let max: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), 0) FROM download_jobs
                 WHERE status IN ('queued', 'running', 'paused')",
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(max + 1)
    }

    pub fn insert_download_job(&self, job: &DownloadJobRow) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO download_jobs
                 (id, job_key, title, kind, spec_json, status, error, sort_order,
                  created_at, updated_at, started_at, finished_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    job.id,
                    job.job_key,
                    job.title,
                    job.spec.kind(),
                    job.spec,
                    job.status,
                    job.error,
                    job.sort_order,
                    job.created_at,
                    job.updated_at,
                    job.started_at,
                    job.finished_at
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn insert_download_step(&self, step: &DownloadStepRow) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO download_steps
                 (id, job_id, idx, step_kind, label, spec_json, status,
                  bytes_done, bytes_total, error, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    step.id,
                    step.job_id,
                    step.idx,
                    step.step_kind,
                    step.label,
                    self.root.store_json(&step.spec_json, STEP_PATH_FIELDS),
                    step.status,
                    step.bytes_done,
                    step.bytes_total,
                    step.error,
                    step.updated_at
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_download_steps(&self, job_id: &str) -> Result<Vec<DownloadStepRow>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, job_id, idx, step_kind, label, spec_json, status,
                        bytes_done, bytes_total, error, updated_at
                 FROM download_steps WHERE job_id = ?1 ORDER BY idx ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![job_id], |row| {
                Self::map_download_step(row, &self.root)
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// The steps of every job in `job_ids`, by job id and in step order, read in one query
    /// (the download snapshot lists dozens of jobs). A job with no steps is left out.
    pub fn list_download_steps_for_jobs(
        &self,
        job_ids: &[&str],
    ) -> Result<HashMap<String, Vec<DownloadStepRow>>, String> {
        let mut out: HashMap<String, Vec<DownloadStepRow>> = HashMap::new();
        if job_ids.is_empty() {
            return Ok(out);
        }
        let placeholders = (1..=job_ids.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT id, job_id, idx, step_kind, label, spec_json, status,
                    bytes_done, bytes_total, error, updated_at
             FROM download_steps WHERE job_id IN ({placeholders})
             ORDER BY job_id, idx ASC"
        );
        let mut stmt = self.conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(job_ids.iter()), |row| {
                Self::map_download_step(row, &self.root)
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let step = row.map_err(|e| e.to_string())?;
            out.entry(step.job_id.clone()).or_default().push(step);
        }
        Ok(out)
    }

    pub fn update_download_job_status(
        &self,
        id: &str,
        status: DownloadStatus,
        error: Option<&str>,
    ) -> Result<(), String> {
        let ts = now_secs();
        let finished = status.is_finished();
        let started = status == DownloadStatus::Running;
        self.conn
            .execute(
                "UPDATE download_jobs SET
                   status = ?1,
                   error = ?2,
                   updated_at = ?3,
                   started_at = CASE WHEN ?4 THEN COALESCE(started_at, ?3) ELSE started_at END,
                   finished_at = CASE WHEN ?5 THEN ?3 ELSE finished_at END
                 WHERE id = ?6",
                params![status, error, ts, started, finished, id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Mark a queued job `running` for the worker. Only a row that still reads `queued`
    /// changes, so a pause or cancel that landed first wins; returns whether this call
    /// claimed the job.
    pub fn claim_download_job(&self, id: &str) -> Result<bool, String> {
        let ts = now_secs();
        let changed = self
            .conn
            .execute(
                "UPDATE download_jobs SET
                   status = 'running',
                   error = NULL,
                   updated_at = ?1,
                   started_at = COALESCE(started_at, ?1)
                 WHERE id = ?2 AND status = 'queued'",
                params![ts, id],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed == 1)
    }

    pub fn update_download_step_status(
        &self,
        id: &str,
        status: DownloadStatus,
        error: Option<&str>,
        bytes_done: Option<i64>,
        bytes_total: Option<i64>,
    ) -> Result<(), String> {
        let ts = now_secs();
        self.conn
            .execute(
                "UPDATE download_steps SET
                   status = ?1,
                   error = ?2,
                   bytes_done = COALESCE(?3, bytes_done),
                   bytes_total = COALESCE(?4, bytes_total),
                   updated_at = ?5
                 WHERE id = ?6",
                params![status, error, bytes_done, bytes_total, ts, id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn reset_running_downloads_on_startup(&self) -> Result<(), String> {
        let ts = now_secs();
        self.conn
            .execute(
                "UPDATE download_jobs SET status = 'queued', updated_at = ?1
                 WHERE status = 'running'",
                params![ts],
            )
            .map_err(|e| e.to_string())?;
        self.conn
            .execute(
                "UPDATE download_steps SET status = 'queued', updated_at = ?1
                 WHERE status = 'running'",
                params![ts],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Remove CivitAI `token=` query params from saved download errors. Rows written
    /// before errors were redacted can hold the API key. Idempotent: runs on every open
    /// and only rewrites rows that still contain a token.
    pub(super) fn scrub_download_error_secrets(&self) -> Result<(), String> {
        for table in ["download_jobs", "download_steps"] {
            let dirty = {
                let mut stmt = self
                    .conn
                    .prepare(&format!(
                        "SELECT id, error FROM {table} WHERE error LIKE '%token=%'"
                    ))
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .map_err(|e| e.to_string())?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())?
            };
            for (id, error) in dirty {
                let clean = crate::providers::redact(&error);
                if clean != error {
                    self.conn
                        .execute(
                            &format!("UPDATE {table} SET error = ?1 WHERE id = ?2"),
                            params![clean, id],
                        )
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(())
    }

    pub fn prune_download_history(&self, keep: i64) -> Result<(), String> {
        self.conn
            .execute(
                "DELETE FROM download_jobs WHERE id IN (
                   SELECT id FROM download_jobs
                   WHERE status IN ('done', 'error', 'cancelled')
                   ORDER BY COALESCE(finished_at, updated_at) DESC
                   LIMIT -1 OFFSET ?1
                 )",
                params![keep],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Delete every finished job (done, failed or cancelled) and its steps; returns how many
    /// jobs went. Queued, running and paused jobs stay.
    pub fn clear_download_history(&self) -> Result<usize, String> {
        self.conn
            .execute(
                "DELETE FROM download_jobs WHERE status IN ('done', 'error', 'cancelled')",
                [],
            )
            .map_err(|e| e.to_string())
    }

    pub fn delete_download_job(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM download_steps WHERE job_id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        self.conn
            .execute("DELETE FROM download_jobs WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{DownloadKind, DownloadStepKind};
    use crate::download_manager::DownloadSpec;
    use crate::recipe::RecipeArch;
    use std::fs;

    fn job(id: &str, error: Option<&str>) -> DownloadJobRow {
        DownloadJobRow {
            id: id.into(),
            job_key: format!("lora:{id}:flux"),
            title: id.into(),
            spec: DownloadSpec::Lora {
                id: id.into(),
                arch: RecipeArch::Flux,
            },
            status: DownloadStatus::Error,
            error: error.map(str::to_string),
            sort_order: 0,
            created_at: 0,
            updated_at: 0,
            started_at: None,
            finished_at: Some(0),
        }
    }

    fn step(id: &str, job_id: &str, error: Option<&str>) -> DownloadStepRow {
        DownloadStepRow {
            id: id.into(),
            job_id: job_id.into(),
            idx: 0,
            step_kind: DownloadStepKind::Action,
            label: "Download".into(),
            spec_json: "{}".into(),
            status: DownloadStatus::Error,
            bytes_done: 0,
            bytes_total: None,
            error: error.map(str::to_string),
            updated_at: 0,
        }
    }

    #[test]
    fn statuses_kinds_and_specs_round_trip_through_their_stored_text() {
        let dir = std::env::temp_dir().join(format!("ogs-dl-db-{}", uuid::Uuid::new_v4()));
        let mut db = Db::open(&dir).unwrap();
        let mut row = job("j", None);
        row.spec = DownloadSpec::PromptTools {
            provider: "qwenvl".into(),
        };
        row.status = DownloadStatus::Queued;
        db.insert_download_job(&row).unwrap();
        let mut s = step("s", "j", None);
        s.step_kind = DownloadStepKind::GitNode;
        s.status = DownloadStatus::Paused;
        db.insert_download_step(&s).unwrap();

        // The columns hold the same text the screens get.
        let (kind, status, spec): (String, String, String) = db
            .conn
            .query_row(
                "SELECT kind, status, spec_json FROM download_jobs WHERE id = 'j'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((kind.as_str(), status.as_str()), ("prompt-tools", "queued"));
        assert_eq!(spec, r#"{"kind":"prompt-tools","provider":"qwenvl"}"#);
        assert_eq!(
            serde_json::to_value(DownloadKind::PromptTools).unwrap(),
            "prompt-tools"
        );
        assert_eq!(
            serde_json::to_value(DownloadStepKind::GitNode).unwrap(),
            "git_node"
        );

        let read = db.get_download_job("j").unwrap().unwrap();
        assert_eq!(read.spec, row.spec);
        assert_eq!(read.spec.kind(), DownloadKind::PromptTools);
        assert_eq!(read.status, DownloadStatus::Queued);
        assert_eq!(
            db.list_download_jobs_by_status(&[DownloadStatus::Queued])
                .unwrap()
                .len(),
            1
        );
        let read = &db.list_download_steps("j").unwrap()[0];
        assert_eq!(read.step_kind, DownloadStepKind::GitNode);
        assert_eq!(read.status, DownloadStatus::Paused);

        // An unknown status never runs; an unknown spec is a read error, not a guess.
        db.conn
            .execute(
                "UPDATE download_jobs SET status = 'weird' WHERE id = 'j'",
                [],
            )
            .unwrap();
        assert_eq!(
            db.get_download_job("j").unwrap().unwrap().status,
            DownloadStatus::Error
        );
        db.conn
            .execute(
                r#"UPDATE download_jobs SET spec_json = '{"kind":"weird"}' WHERE id = 'j'"#,
                [],
            )
            .unwrap();
        assert!(db.get_download_job("j").is_err());

        let _ = db.close_disk();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn opening_the_db_scrubs_saved_civitai_keys_from_errors() {
        let dir = std::env::temp_dir().join(format!("ogs-dl-db-{}", uuid::Uuid::new_v4()));
        let leaked = "download failed: HTTP 401 - CivitAI API key required or invalid. \
URL: https://civitai.com/api/download/models/7?type=Model&token=abc123";
        let clean = "download failed: HTTP 401 - CivitAI API key required or invalid. \
URL: https://civitai.com/api/download/models/7?type=Model";
        let other = "checksum mismatch: expected aa, got bb";

        let mut db = Db::open(&dir).unwrap();
        db.insert_download_job(&job("leaky", Some(leaked))).unwrap();
        db.insert_download_job(&job("fine", Some(other))).unwrap();
        db.insert_download_job(&job("none", None)).unwrap();
        db.insert_download_step(&step("leaky-step", "leaky", Some(leaked)))
            .unwrap();

        // Reopening runs the scrub; doing it twice must change nothing more.
        for _ in 0..2 {
            db.reopen(&dir).unwrap();
            let error = |id: &str| db.get_download_job(id).unwrap().unwrap().error;
            assert_eq!(error("leaky").as_deref(), Some(clean));
            assert_eq!(error("fine").as_deref(), Some(other));
            assert_eq!(error("none"), None);
            let steps = db.list_download_steps("leaky").unwrap();
            assert_eq!(steps[0].error.as_deref(), Some(clean));
        }

        let _ = db.close_disk();
        let _ = fs::remove_dir_all(&dir);
    }
}
