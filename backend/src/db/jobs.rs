use rusqlite::{params, OptionalExtension, Row};

use super::data_path::DataRoot;
use super::{
    finish_page, now_secs, page_fetch, Db, GalleryItem, Job, JobKind, JobStatus, PageCursor,
};

const JOB_COLUMNS: &str = "id, status, kind, params_json, error, created_at, updated_at";

/// The jobs History lists: finished ones, except chat replies (`JobKind::Chat`). Their
/// thread shows what the agent did; the pictures a chat asked for are ordinary jobs and stay.
const HISTORY_JOBS: &str = "status IN ('completed', 'failed', 'cancelled') AND kind != 'chat'";

/// The paths in `jobs.params_json` (JSON pointers), stored relative to the library folder:
/// an Upscale job's source image (`UpscaleImageParams::source_path`), an Image-to-Prompt
/// job's images (the list `RunImageToPromptArgs::image_paths`, or the one `imagePath` of a
/// job an older build queued), a chat model job's pictures (`ChatLlmParams::image_paths`),
/// and a generate's Vary start image, its
/// inpaint mask, ControlNet control image and style reference picture
/// (`GenerateParams::values`: `Img2ImgRequest::path` and `Img2ImgRequest::mask_path` under
/// `recipe::IMG2IMG_KEY`, `ControlNetRequest::path` under `recipe::CONTROLNET_KEY`,
/// `StyleReferenceRequest::path` under `recipe::STYLE_REFERENCE_KEY`).
pub(super) const JOB_PATH_FIELDS: &[&str] = &[
    "/sourcePath",
    "/imagePath",
    "/imagePaths",
    "/values/img2img/path",
    "/values/img2img/maskPath",
    "/values/controlnet/path",
    "/values/styleReference/path",
];

/// A job row, the paths in its params resolved under the library folder `root`.
fn job_from_row(row: &Row<'_>, root: &DataRoot) -> rusqlite::Result<Job> {
    let status: String = row.get(1)?;
    let params_json: String = row.get(3)?;
    Ok(Job {
        id: row.get(0)?,
        status: JobStatus::parse(&status),
        kind: row.get(2)?,
        params_json: root.resolve_json(&params_json, JOB_PATH_FIELDS),
        error: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

/// What [`Db::transition_job`] did.
#[derive(Debug)]
pub enum Transition {
    /// The status changed from `from`; `job` is the row after the change.
    Moved {
        /// Status before the change.
        from: JobStatus,
        /// The updated row.
        job: Job,
    },
    /// [`JobStatus::can_transition`] does not allow the change; `0` is the unchanged row.
    Refused(Job),
}

impl Db {
    fn query_jobs(&self, sql: &str) -> Result<Vec<Job>, String> {
        let mut stmt = self.conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| job_from_row(row, &self.root))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn list_jobs(&self) -> Result<Vec<Job>, String> {
        self.query_jobs(&format!(
            "SELECT {JOB_COLUMNS} FROM jobs ORDER BY created_at DESC"
        ))
    }

    /// Jobs still in the GPU queue (queued / running / paused), in `queue_order`.
    pub fn list_active_jobs(&self) -> Result<Vec<Job>, String> {
        self.query_jobs(&format!(
            "SELECT {JOB_COLUMNS} FROM jobs
             WHERE status IN ('queued', 'running', 'paused')
             ORDER BY queue_order ASC, created_at ASC"
        ))
    }

    /// Every job History lists ([`HISTORY_JOBS`]), last finished first.
    pub fn list_history_jobs(&self) -> Result<Vec<Job>, String> {
        self.query_jobs(&format!(
            "SELECT {JOB_COLUMNS} FROM jobs
             WHERE {HISTORY_JOBS}
             ORDER BY updated_at DESC, rowid DESC"
        ))
    }

    /// One page of History's jobs ([`HISTORY_JOBS`]), last finished first (same second: last
    /// created first).
    /// `before` is the previous page's `next` cursor; `None` starts at the newest. Returns
    /// the jobs and where the following page starts (`None` on the last page).
    pub fn list_history_page(
        &self,
        before: Option<PageCursor>,
        limit: u32,
    ) -> Result<(Vec<Job>, Option<PageCursor>), String> {
        let order = "ORDER BY updated_at DESC, rowid DESC";
        let fetch = page_fetch(limit);
        let page_row = |row: &Row<'_>| {
            let job = job_from_row(row, &self.root)?;
            let cursor = PageCursor {
                at: job.updated_at,
                seq: row.get(7)?,
            };
            Ok((job, cursor))
        };
        let rows = match before {
            Some(c) => {
                let sql = format!(
                    "SELECT {JOB_COLUMNS}, rowid FROM jobs
                     WHERE {HISTORY_JOBS} AND (updated_at, rowid) < (?1, ?2) {order} LIMIT ?3"
                );
                let mut stmt = self.conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![c.at, c.seq, fetch], page_row)
                    .map_err(|e| e.to_string())?;
                rows.collect::<Result<Vec<_>, _>>()
            }
            None => {
                let sql = format!(
                    "SELECT {JOB_COLUMNS}, rowid FROM jobs WHERE {HISTORY_JOBS} {order} LIMIT ?1"
                );
                let mut stmt = self.conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![fetch], page_row)
                    .map_err(|e| e.to_string())?;
                rows.collect::<Result<Vec<_>, _>>()
            }
        }
        .map_err(|e| e.to_string())?;
        Ok(finish_page(rows, limit))
    }

    /// How many jobs History lists ([`HISTORY_JOBS`]), and how many of them failed or were
    /// cancelled (what "Purge cancelled & failed" would remove), across every page.
    pub fn count_history(&self) -> Result<(u32, u32), String> {
        self.conn
            .query_row(
                &format!(
                    "SELECT COUNT(*), COALESCE(SUM(status IN ('failed', 'cancelled')), 0)
                     FROM jobs WHERE {HISTORY_JOBS}"
                ),
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| e.to_string())
    }

    pub fn get_job(&self, id: &str) -> Result<Option<Job>, String> {
        self.conn
            .query_row(
                &format!("SELECT {JOB_COLUMNS} FROM jobs WHERE id = ?1"),
                params![id],
                |row| job_from_row(row, &self.root),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Insert a `queued` job at the back of the GPU queue.
    pub fn create_job(&self, kind: JobKind, params_json: &str) -> Result<Job, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let ts = now_secs();
        let queue_order: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(queue_order), 0) + 1 FROM jobs
                 WHERE status IN ('queued', 'running', 'paused')",
                [],
                |row| row.get(0),
            )
            .unwrap_or(ts);
        self.conn
            .execute(
                "INSERT INTO jobs (id, status, kind, params_json, created_at, updated_at, queue_order)
                 VALUES (?1, 'queued', ?2, ?3, ?4, ?4, ?5)",
                params![
                    id,
                    kind,
                    self.root.store_json(params_json, JOB_PATH_FIELDS),
                    ts,
                    queue_order
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(Job {
            id,
            status: JobStatus::Queued,
            kind,
            params_json: params_json.into(),
            error: None,
            created_at: ts,
            updated_at: ts,
        })
    }

    /// Change a job's status, only when [`JobStatus::can_transition`] allows it. The update is
    /// conditional on the status it read (`WHERE status = from`), so it can never overwrite a
    /// change made in between. `error` is stored as given (cleared when `None`).
    ///
    /// Every job status change goes through here.
    pub fn transition_job(
        &self,
        id: &str,
        to: JobStatus,
        error: Option<&str>,
    ) -> Result<Transition, String> {
        let job = self
            .get_job(id)?
            .ok_or_else(|| format!("job not found: {id}"))?;
        if !job.status.can_transition(to) {
            return Ok(Transition::Refused(job));
        }
        let changed = self
            .conn
            .execute(
                "UPDATE jobs SET status = ?1, error = ?2, updated_at = ?3
                 WHERE id = ?4 AND status = ?5",
                params![to.as_str(), error, now_secs(), id, job.status.as_str()],
            )
            .map_err(|e| e.to_string())?;
        let after = self
            .get_job(id)?
            .ok_or_else(|| format!("job not found: {id}"))?;
        if changed == 0 {
            return Ok(Transition::Refused(after));
        }
        Ok(Transition::Moved {
            from: job.status,
            job: after,
        })
    }

    /// Mark the next queued job `running` and return it: the lowest `queue_order` first.
    /// Returns `None` when nothing is queued, or while a paused job holds the lane.
    pub fn start_next_job(&self) -> Result<Option<Job>, String> {
        let paused: bool = self
            .conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM jobs WHERE status = 'paused')",
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if paused {
            return Ok(None);
        }
        let next: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM jobs WHERE status = 'queued'
                 ORDER BY queue_order ASC, created_at ASC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(id) = next else {
            return Ok(None);
        };
        match self.transition_job(&id, JobStatus::Running, None)? {
            Transition::Moved { job, .. } => Ok(Some(job)),
            Transition::Refused(_) => Ok(None),
        }
    }

    pub fn update_job_params(&self, id: &str, params_json: &str) -> Result<Job, String> {
        let ts = now_secs();
        self.conn
            .execute(
                "UPDATE jobs SET params_json = ?1, updated_at = ?2 WHERE id = ?3",
                params![self.root.store_json(params_json, JOB_PATH_FIELDS), ts, id],
            )
            .map_err(|e| e.to_string())?;
        self.get_job(id)?
            .ok_or_else(|| format!("job not found: {id}"))
    }

    /// Store `ordered_ids` as the whole queue order (`0, 1, 2, …`), in one transaction.
    pub fn set_queue_orders(&self, ordered_ids: &[String]) -> Result<(), String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        for (i, id) in ordered_ids.iter().enumerate() {
            tx.execute(
                "UPDATE jobs SET queue_order = ?1 WHERE id = ?2",
                params![i as i64, id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    /// Resume: turn a paused job back into a queued job ahead of every other job, in one
    /// transaction. The caller holds the DB lock, so the worker can't take the job that waited
    /// behind it in between, and a crash can't leave it queued at the back. Refused unless the
    /// job is paused.
    pub fn requeue_at_front(&self, id: &str) -> Result<Transition, String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let moved = match self.transition_job(id, JobStatus::Queued, None)? {
            Transition::Moved { from, .. } => {
                self.move_job_to_front(id)?;
                let job = self
                    .get_job(id)?
                    .ok_or_else(|| format!("job not found: {id}"))?;
                Transition::Moved { from, job }
            }
            refused @ Transition::Refused(_) => return Ok(refused),
        };
        tx.commit().map_err(|e| e.to_string())?;
        Ok(moved)
    }

    /// Insert `queued` jobs first in line, ahead of every waiting job, in the order given and
    /// in one transaction, so all of them are queued or none (Chat's steps:
    /// `gpu_jobs::enqueue_next`; a chat batch: `gpu_jobs::enqueue_all_next`). The caller
    /// holds the DB lock, which the worker takes jobs under, so no waiting job can start
    /// between the inserts and the moves.
    ///
    /// The job holding the lane keeps it: only [`Self::start_next_job`] starts a queued job,
    /// and it never starts one while a job is paused, which goes first again on Resume
    /// ([`Self::requeue_at_front`]).
    pub fn create_jobs_next(
        &self,
        kind: JobKind,
        params_json: &[&str],
    ) -> Result<Vec<Job>, String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let jobs = params_json
            .iter()
            .map(|params| self.create_job(kind, params))
            .collect::<Result<Vec<Job>, String>>()?;
        // Each move goes ahead of the one before it, so move the last job first.
        for job in jobs.iter().rev() {
            self.move_job_to_front(&job.id)?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(jobs)
    }

    /// Put `id` ahead of every other job in the queue (a resumed job goes first).
    pub fn move_job_to_front(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE jobs SET queue_order = (
                   SELECT COALESCE(MIN(queue_order), 0) - 1 FROM jobs
                   WHERE status IN ('queued', 'running', 'paused') AND id != ?1
                 ) WHERE id = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Delete a finished job's history row in a single transaction.
    ///
    /// Checks first that the job exists and is finished; when it is not, returns
    /// `None` and touches nothing. Otherwise the job's gallery rows are deleted
    /// (`delete_gallery`) or kept with their job link cleared, then the job row is
    /// removed. Returns the deleted gallery rows (empty when they were kept).
    pub fn delete_history_job(
        &self,
        id: &str,
        delete_gallery: bool,
    ) -> Result<Option<Vec<GalleryItem>>, String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let is_history: bool = tx
            .query_row(
                "SELECT EXISTS (
                   SELECT 1 FROM jobs
                   WHERE id = ?1 AND status IN ('completed', 'failed', 'cancelled')
                 )",
                params![id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !is_history {
            return Ok(None);
        }
        let removed = if delete_gallery {
            let items = self.list_gallery_by_job(id)?;
            tx.execute("DELETE FROM gallery_items WHERE job_id = ?1", params![id])
                .map_err(|e| e.to_string())?;
            items
        } else {
            tx.execute(
                "UPDATE gallery_items SET job_id = NULL WHERE job_id = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
            Vec::new()
        };
        tx.execute("DELETE FROM jobs WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Some(removed))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A throwaway on-disk DB, removed on drop.
    pub(crate) struct TempDb {
        pub db: Db,
        dir: PathBuf,
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = self.db.close_disk();
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    impl TempDb {
        /// The library folder the DB lives in.
        pub(crate) fn dir(&self) -> &std::path::Path {
            &self.dir
        }
    }

    pub(crate) fn temp_db() -> TempDb {
        let dir = std::env::temp_dir().join(format!("ogs-jobs-db-{}", uuid::Uuid::new_v4()));
        let db = Db::open(&dir).unwrap();
        TempDb { db, dir }
    }

    /// Run `sql` on `db` as it is, for a test that sets up a row the API never writes (an old
    /// date, an archived thread).
    pub(crate) fn execute(db: &Db, sql: &str, params: impl rusqlite::Params) {
        db.conn.execute(sql, params).unwrap();
    }

    /// A throwaway DB behind a `Mutex`, the way `AppState` holds it. Removed on drop.
    pub(crate) struct SharedTempDb {
        pub db: std::sync::Mutex<Db>,
        dir: PathBuf,
    }

    impl SharedTempDb {
        /// The library folder the DB lives in.
        pub(crate) fn dir(&self) -> &std::path::Path {
            &self.dir
        }
    }

    impl Drop for SharedTempDb {
        fn drop(&mut self) {
            if let Ok(db) = self.db.get_mut() {
                let _ = db.close_disk();
            }
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    /// A [`SharedTempDb`] with one queued job per `kinds` entry; returns their ids in order.
    pub(crate) fn shared_db_with(kinds: &[JobKind]) -> (SharedTempDb, Vec<String>) {
        let dir = std::env::temp_dir().join(format!("ogs-jobs-db-{}", uuid::Uuid::new_v4()));
        let db = Db::open(&dir).unwrap();
        let ids = kinds
            .iter()
            .map(|k| db.create_job(*k, "{}").unwrap().id)
            .collect();
        (
            SharedTempDb {
                db: std::sync::Mutex::new(db),
                dir,
            },
            ids,
        )
    }

    /// Move a job along `path`, panicking if any step is refused.
    pub(crate) fn walk(db: &Db, id: &str, path: &[JobStatus]) {
        for to in path {
            match db.transition_job(id, *to, None).unwrap() {
                Transition::Moved { .. } => {}
                Transition::Refused(job) => panic!("{:?} -> {to:?} refused", job.status),
            }
        }
    }

    fn status(db: &Db, id: &str) -> JobStatus {
        db.get_job(id).unwrap().unwrap().status
    }

    /// The JSON pointer of each job input path, as the params types write it.
    #[test]
    fn job_path_fields_name_the_params_that_hold_paths() {
        let upscale = crate::ipc::UpscaleImageParams::parse(
            r#"{"sourceId":"g1","sourcePath":"C:/a.png","upscale":{"modelId":"x","usdu":false}}"#,
        )
        .unwrap()
        .to_json();
        let image_to_prompt = serde_json::to_string(&crate::prompt_tools::RunImageToPromptArgs {
            image_paths: vec!["C:/b.png".into(), "C:/f.png".into()],
            format: "general".into(),
            target: "auto".into(),
            arch: None,
            model: None,
            thinking: false,
            mode: Default::default(),
        })
        .unwrap();
        // Image to Prompt's list of images is one field holding every path.
        let value: serde_json::Value = serde_json::from_str(&image_to_prompt).unwrap();
        let found = JOB_PATH_FIELDS
            .iter()
            .filter_map(|field| value.pointer(field))
            .collect::<Vec<_>>();
        assert_eq!(found, vec![&serde_json::json!(["C:/b.png", "C:/f.png"])]);
        let mut values = std::collections::HashMap::new();
        values.insert(
            crate::recipe::IMG2IMG_KEY.into(),
            serde_json::to_value(crate::recipe::Img2ImgRequest {
                path: "C:/c.png".into(),
                denoise: Some(0.5),
                source_id: None,
                mask_path: None,
                outpaint: None,
                inpaint_area: None,
                edit: false,
            })
            .unwrap(),
        );
        let generate = |values: std::collections::HashMap<String, serde_json::Value>| {
            crate::ipc::GenerateParams {
                blueprint_id: "b".into(),
                values: values.into(),
                ..Default::default()
            }
            .to_json()
        };
        let vary = generate(values);
        let mut values = std::collections::HashMap::new();
        values.insert(
            crate::recipe::CONTROLNET_KEY.into(),
            serde_json::to_value(crate::recipe::ControlNetRequest {
                path: "C:/d.png".into(),
                control_type: crate::recipe::ControlType::Depth,
                model: "depth.safetensors".into(),
                strength: None,
                preprocess: true,
            })
            .unwrap(),
        );
        let controlnet = generate(values);
        let mut values = std::collections::HashMap::new();
        values.insert(
            crate::recipe::STYLE_REFERENCE_KEY.into(),
            serde_json::to_value(crate::recipe::StyleReferenceRequest {
                path: "C:/e.png".into(),
                strength: None,
                method: None,
            })
            .unwrap(),
        );
        let style = generate(values);
        for (json, want) in [
            (upscale, "C:/a.png"),
            (vary, "C:/c.png"),
            (controlnet, "C:/d.png"),
            (style, "C:/e.png"),
        ] {
            let value: serde_json::Value = serde_json::from_str(&json).unwrap();
            let found = JOB_PATH_FIELDS
                .iter()
                .filter_map(|field| value.pointer(field))
                .filter(|v| !v.is_null())
                .collect::<Vec<_>>();
            assert_eq!(found, vec![want], "{json}");
        }
        // An inpaint's mask is a path too.
        let mut values = std::collections::HashMap::new();
        values.insert(
            crate::recipe::IMG2IMG_KEY.into(),
            serde_json::to_value(crate::recipe::Img2ImgRequest {
                path: "C:/c.png".into(),
                denoise: None,
                source_id: None,
                mask_path: Some("C:/e.png".into()),
                outpaint: None,
                inpaint_area: None,
                edit: false,
            })
            .unwrap(),
        );
        let value: serde_json::Value = serde_json::from_str(&generate(values)).unwrap();
        let found = JOB_PATH_FIELDS
            .iter()
            .filter_map(|field| value.pointer(field)?.as_str())
            .collect::<Vec<_>>();
        assert_eq!(found, vec!["C:/c.png", "C:/e.png"]);
    }

    #[test]
    fn job_input_paths_are_stored_relative_and_read_back_whole() {
        let t = temp_db();
        let inside = t.dir.join("gallery").join("a.png");
        let inside = inside.to_string_lossy();
        let params = serde_json::json!({ "sourceId": "g1", "sourcePath": inside });
        let job =
            t.db.create_job(JobKind::Upscale, &params.to_string())
                .unwrap();
        let raw: String =
            t.db.conn
                .query_row("SELECT params_json FROM jobs", [], |r| r.get(0))
                .unwrap();
        assert!(raw.contains(r#""sourcePath":"gallery/a.png""#), "{raw}");
        let read: serde_json::Value =
            serde_json::from_str(&t.db.get_job(&job.id).unwrap().unwrap().params_json).unwrap();
        assert_eq!(read["sourcePath"], *inside);

        let moved = serde_json::json!({ "imagePath": inside, "result": { "prompt": "p" } });
        let updated = t.db.update_job_params(&job.id, &moved.to_string()).unwrap();
        let read: serde_json::Value = serde_json::from_str(&updated.params_json).unwrap();
        assert_eq!(read["imagePath"], *inside);
        assert_eq!(read["result"]["prompt"], "p");

        let vary = serde_json::json!({
            "blueprintId": "b",
            "values": {
                "img2img": { "path": inside, "denoise": 0.5 },
                "controlnet": { "path": inside, "controlType": "canny", "model": "c.safetensors" }
            },
        });
        let job =
            t.db.create_job(JobKind::Generate, &vary.to_string())
                .unwrap();
        let raw: String =
            t.db.conn
                .query_row(
                    "SELECT params_json FROM jobs WHERE id = ?1",
                    [&job.id],
                    |r| r.get(0),
                )
                .unwrap();
        assert_eq!(raw.matches(r#""path":"gallery/a.png""#).count(), 2, "{raw}");
        let read: serde_json::Value =
            serde_json::from_str(&t.db.get_job(&job.id).unwrap().unwrap().params_json).unwrap();
        assert_eq!(read["values"]["img2img"]["path"], *inside);
        assert_eq!(read["values"]["controlnet"]["path"], *inside);

        // Every image of an Image to Prompt set is stored relative and read back whole.
        let set = serde_json::json!({
            "imagePaths": [inside, r"D:\Photos\b.png"],
            "format": "general",
            "target": "auto",
            "mode": "each",
        });
        let job =
            t.db.create_job(JobKind::PromptTools, &set.to_string())
                .unwrap();
        let raw: String =
            t.db.conn
                .query_row(
                    "SELECT params_json FROM jobs WHERE id = ?1",
                    [&job.id],
                    |r| r.get(0),
                )
                .unwrap();
        assert!(raw.contains(r#""imagePaths":["gallery/a.png","#), "{raw}");
        let read: crate::prompt_tools::RunImageToPromptArgs =
            serde_json::from_str(&t.db.get_job(&job.id).unwrap().unwrap().params_json).unwrap();
        assert_eq!(
            read.image_paths,
            vec![inside.to_string(), r"D:\Photos\b.png".to_string()]
        );
    }

    #[test]
    fn a_chat_jobs_pictures_are_stored_relative_and_its_params_parse_back() {
        let t = temp_db();
        let input = t.dir.join("chat").join("t1").join("inputs").join("a.png");
        let input = input.to_string_lossy();
        let params = serde_json::json!({
            "chat": { "threadId": "t1", "messageId": "m1" },
            "model": "qwen3.5-4b",
            "thinking": false,
            "maxLength": 1024,
            "imagePaths": [input, r"D:\Photos\b.png"],
            "conversation": {
                "system": "You make pictures.",
                "tools": [{
                    "name": "edit_image",
                    "description": "Change a picture.",
                    "parameters": r#"{"type":"object","properties":{"prompt":{}}}"#,
                }],
                "turns": [{ "role": "user", "content": [
                    { "picture": { "handle": "img_1", "maxSide": 512 } },
                    { "picture": { "handle": "img_2" } },
                    { "text": "Blend them" },
                ] }],
            },
        });
        let job = t.db.create_job(JobKind::Chat, &params.to_string()).unwrap();
        let raw: String =
            t.db.conn
                .query_row(
                    "SELECT params_json FROM jobs WHERE id = ?1",
                    [&job.id],
                    |r| r.get(0),
                )
                .unwrap();
        assert!(
            raw.contains(r#""imagePaths":["chat/t1/inputs/a.png","#),
            "{raw}"
        );

        // What the runner reads: the paths whole again, the rest as queued.
        let read = crate::chat::job::ChatLlmParams::parse(
            &t.db.get_job(&job.id).unwrap().unwrap().params_json,
        )
        .unwrap();
        assert_eq!(
            read.image_paths,
            vec![input.to_string(), r"D:\Photos\b.png".to_string()]
        );
        assert_eq!(read.model, crate::prompt_tools::PromptToolsModelId::Qwen4B);
        assert_eq!(read.chat.message_id, "m1");
        assert_eq!(read.conversation.picture_handles(), ["img_1", "img_2"]);
        let sizes: Vec<_> = read
            .conversation
            .pictures()
            .iter()
            .map(|p| p.max_side)
            .collect();
        assert_eq!(
            sizes,
            [Some(512), None],
            "each picture keeps the size to send it at"
        );
        assert_eq!(
            read.conversation.tools[0].parameters(),
            r#"{"type":"object","properties":{"prompt":{}}}"#
        );
    }

    const ALL: [JobStatus; 6] = [
        JobStatus::Queued,
        JobStatus::Running,
        JobStatus::Paused,
        JobStatus::Completed,
        JobStatus::Failed,
        JobStatus::Cancelled,
    ];

    #[test]
    fn finished_jobs_never_change_again() {
        for from in [
            JobStatus::Completed,
            JobStatus::Failed,
            JobStatus::Cancelled,
        ] {
            for to in ALL {
                assert!(!from.can_transition(to), "{from:?} -> {to:?}");
            }
        }
    }

    #[test]
    fn status_text_round_trips() {
        for s in ALL {
            assert_eq!(JobStatus::parse(s.as_str()), s);
        }
        assert_eq!(JobStatus::parse("bogus"), JobStatus::Failed);
    }

    #[test]
    fn job_kind_is_stored_and_sent_as_the_same_text() {
        let t = temp_db();
        for kind in [
            JobKind::Generate,
            JobKind::PromptTools,
            JobKind::Upscale,
            JobKind::SelectMask,
            JobKind::RemoveBackground,
            JobKind::Chat,
        ] {
            let id = t.db.create_job(kind, "{}").unwrap().id;
            let stored: String =
                t.db.conn
                    .query_row("SELECT kind FROM jobs WHERE id = ?1", [&id], |r| r.get(0))
                    .unwrap();
            assert_eq!(stored, kind.as_str());
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
            assert_eq!(t.db.get_job(&id).unwrap().unwrap().kind, kind);
        }
        // A kind no build ever wrote is a read error, never a guess.
        let id = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        t.db.conn
            .execute("UPDATE jobs SET kind = 'gen' WHERE id = ?1", [&id])
            .unwrap();
        assert!(t.db.get_job(&id).is_err());
    }

    #[test]
    fn cancel_after_complete_and_complete_after_cancel_are_refused() {
        let t = temp_db();
        let done = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        walk(&t.db, &done, &[JobStatus::Running, JobStatus::Completed]);
        let refused =
            t.db.transition_job(&done, JobStatus::Cancelled, Some("Cancelled by user"))
                .unwrap();
        assert!(matches!(refused, Transition::Refused(ref j) if j.status == JobStatus::Completed));
        assert_eq!(status(&t.db, &done), JobStatus::Completed);
        assert_eq!(t.db.get_job(&done).unwrap().unwrap().error, None);

        // The worker finishes after the user cancelled.
        let cancelled = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        walk(
            &t.db,
            &cancelled,
            &[JobStatus::Running, JobStatus::Cancelled],
        );
        let late =
            t.db.transition_job(&cancelled, JobStatus::Completed, None)
                .unwrap();
        assert!(matches!(late, Transition::Refused(_)));
        assert_eq!(status(&t.db, &cancelled), JobStatus::Cancelled);
    }

    #[test]
    fn transition_reports_the_old_status() {
        let t = temp_db();
        let id = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        walk(&t.db, &id, &[JobStatus::Running]);
        match t
            .db
            .transition_job(&id, JobStatus::Failed, Some("boom"))
            .unwrap()
        {
            Transition::Moved { from, job } => {
                assert_eq!(from, JobStatus::Running);
                assert_eq!(job.status, JobStatus::Failed);
                assert_eq!(job.error.as_deref(), Some("boom"));
            }
            Transition::Refused(_) => panic!("running -> failed refused"),
        }
        assert!(t
            .db
            .transition_job("missing", JobStatus::Queued, None)
            .is_err());
    }

    #[test]
    fn the_queue_runs_in_queue_order_one_at_a_time_from_the_db() {
        let t = temp_db();
        let a = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let b = t.db.create_job(JobKind::PromptTools, "{}").unwrap().id;
        let c = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        // Waiting jobs reordered behind the head.
        t.db.set_queue_orders(&[c.clone(), a.clone(), b.clone()])
            .unwrap();

        let first = t.db.start_next_job().unwrap().unwrap();
        assert_eq!(first.id, c);
        assert_eq!(first.status, JobStatus::Running);
        walk(&t.db, &c, &[JobStatus::Completed]);
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, a);
        walk(&t.db, &a, &[JobStatus::Failed]);
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, b);
        walk(&t.db, &b, &[JobStatus::Completed]);
        assert!(t.db.start_next_job().unwrap().is_none());
    }

    #[test]
    fn a_paused_job_holds_the_lane_until_resumed_or_cancelled() {
        let t = temp_db();
        let paused = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let waiting = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, paused);
        walk(&t.db, &paused, &[JobStatus::Paused]);
        assert!(t.db.start_next_job().unwrap().is_none());

        // Resume goes to the front, ahead of the job that waited.
        assert!(matches!(
            t.db.requeue_at_front(&paused).unwrap(),
            Transition::Moved { from: JobStatus::Paused, ref job } if job.status == JobStatus::Queued
        ));
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, paused);
        walk(&t.db, &paused, &[JobStatus::Paused, JobStatus::Cancelled]);
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, waiting);
    }

    #[test]
    fn resume_puts_the_job_first_even_after_the_queue_was_reordered() {
        let t = temp_db();
        let a = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let b = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let c = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        walk(&t.db, &b, &[JobStatus::Running, JobStatus::Paused]);
        // The stored order has B last (e.g. an older order from before it was paused).
        t.db.set_queue_orders(&[c.clone(), a.clone(), b.clone()])
            .unwrap();

        t.db.requeue_at_front(&b).unwrap();
        let order: Vec<String> =
            t.db.list_active_jobs()
                .unwrap()
                .into_iter()
                .map(|j| j.id)
                .collect();
        assert_eq!(order, vec![b.clone(), c.clone(), a]);
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, b);
    }

    #[test]
    fn resume_refuses_a_job_that_is_not_paused_and_changes_nothing() {
        let t = temp_db();
        let waiting = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let running = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        t.db.set_queue_orders(&[running.clone(), waiting.clone()])
            .unwrap();
        walk(&t.db, &running, &[JobStatus::Running]);
        let done = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        walk(&t.db, &done, &[JobStatus::Running, JobStatus::Completed]);

        for id in [&waiting, &running, &done] {
            let before = t.db.get_job(id).unwrap().unwrap().status;
            assert!(matches!(
                t.db.requeue_at_front(id).unwrap(),
                Transition::Refused(_)
            ));
            assert_eq!(status(&t.db, id), before);
        }
        let order: Vec<String> =
            t.db.list_active_jobs()
                .unwrap()
                .into_iter()
                .map(|j| j.id)
                .collect();
        assert_eq!(order, vec![running, waiting], "the order is untouched");
    }

    #[test]
    fn the_stored_order_includes_the_running_job() {
        let t = temp_db();
        let a = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let b = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let c = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, a);
        t.db.set_queue_orders(&[a.clone(), c.clone(), b.clone()])
            .unwrap();
        let order: Vec<String> =
            t.db.list_active_jobs()
                .unwrap()
                .into_iter()
                .map(|j| j.id)
                .collect();
        assert_eq!(order, vec![a, c, b]);
    }

    /// A generate job walked to `status`, last updated at `updated_at`.
    fn finished(db: &Db, status: JobStatus, updated_at: i64) -> String {
        finished_job(db, JobKind::Generate, "{}", status, updated_at)
    }

    /// A `kind` job with `params_json`, walked to `status` and last updated at `updated_at`.
    fn finished_job(
        db: &Db,
        kind: JobKind,
        params_json: &str,
        status: JobStatus,
        updated_at: i64,
    ) -> String {
        let id = db.create_job(kind, params_json).unwrap().id;
        walk(db, &id, &[JobStatus::Running, status]);
        db.conn
            .execute(
                "UPDATE jobs SET updated_at = ?1 WHERE id = ?2",
                params![updated_at, id],
            )
            .unwrap();
        id
    }

    #[test]
    fn history_pages_newest_first_skip_active_jobs_and_count_every_page() {
        let t = temp_db();
        let done = finished(&t.db, JobStatus::Completed, 300);
        let failed = finished(&t.db, JobStatus::Failed, 200);
        // Same second as `failed`, written later: comes first.
        let cancelled = finished(&t.db, JobStatus::Cancelled, 200);
        let oldest = finished(&t.db, JobStatus::Completed, 100);
        t.db.create_job(JobKind::Generate, "{}").unwrap();

        let (first, next) = t.db.list_history_page(None, 2).unwrap();
        let ids: Vec<_> = first.into_iter().map(|j| j.id).collect();
        assert_eq!(ids, vec![done, cancelled]);

        let (second, next) = t.db.list_history_page(next, 2).unwrap();
        let ids: Vec<_> = second.into_iter().map(|j| j.id).collect();
        assert_eq!(ids, vec![failed, oldest]);
        assert!(next.is_none(), "the queued job is not history");

        assert_eq!(t.db.count_history().unwrap(), (4, 2));
    }

    #[test]
    fn history_leaves_out_chat_replies_but_keeps_the_pictures_a_chat_asked_for() {
        let t = temp_db();
        let chat = r#"{"chat":{"threadId":"t1","messageId":"m1"}}"#;
        let picture = finished_job(
            &t.db,
            JobKind::Generate,
            r#"{"blueprintId":"b","values":{},"chat":{"threadId":"t1","messageId":"m1"}}"#,
            JobStatus::Completed,
            300,
        );
        finished_job(&t.db, JobKind::Chat, chat, JobStatus::Completed, 250);
        let failed = finished(&t.db, JobStatus::Failed, 200);
        finished_job(&t.db, JobKind::Chat, chat, JobStatus::Failed, 150);
        finished_job(&t.db, JobKind::Chat, chat, JobStatus::Cancelled, 100);

        let ids = |jobs: Vec<Job>| jobs.into_iter().map(|j| j.id).collect::<Vec<_>>();
        let want = vec![picture, failed];
        let (page, next) = t.db.list_history_page(None, 10).unwrap();
        assert_eq!(ids(page), want);
        assert!(next.is_none());
        // Paging on from a cursor leaves them out too.
        let (first, next) = t.db.list_history_page(None, 1).unwrap();
        let (second, _) = t.db.list_history_page(next, 10).unwrap();
        assert_eq!([ids(first), ids(second)].concat(), want);
        assert_eq!(ids(t.db.list_history_jobs().unwrap()), want);
        // Not counted, so "Purge cancelled & failed" never names a chat reply.
        assert_eq!(t.db.count_history().unwrap(), (2, 1));
    }

    #[test]
    fn empty_history_counts_zero() {
        let t = temp_db();
        assert_eq!(t.db.count_history().unwrap(), (0, 0));
        let (items, next) = t.db.list_history_page(None, 10).unwrap();
        assert!(items.is_empty());
        assert!(next.is_none());
    }
}
