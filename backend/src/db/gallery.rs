use rusqlite::{params, OptionalExtension};

use super::{now_secs, Db, GalleryItem};

impl Db {
    pub fn list_gallery(&self) -> Result<Vec<GalleryItem>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, job_id, path, thumbnail_path, metadata_json, created_at
                 FROM gallery_items ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(GalleryItem {
                    id: row.get(0)?,
                    job_id: row.get(1)?,
                    path: row.get(2)?,
                    thumbnail_path: row.get(3)?,
                    metadata_json: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn add_gallery_item(
        &self,
        job_id: Option<&str>,
        path: &str,
        thumbnail_path: Option<&str>,
        metadata_json: &str,
    ) -> Result<GalleryItem, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let ts = now_secs();
        self.conn
            .execute(
                "INSERT INTO gallery_items (id, job_id, path, thumbnail_path, metadata_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, job_id, path, thumbnail_path, metadata_json, ts],
            )
            .map_err(|e| e.to_string())?;
        Ok(GalleryItem {
            id,
            job_id: job_id.map(str::to_string),
            path: path.into(),
            thumbnail_path: thumbnail_path.map(str::to_string),
            metadata_json: metadata_json.into(),
            created_at: ts,
        })
    }

    pub fn get_gallery_item(&self, id: &str) -> Result<Option<GalleryItem>, String> {
        self.conn
            .query_row(
                "SELECT id, job_id, path, thumbnail_path, metadata_json, created_at
                 FROM gallery_items WHERE id = ?1",
                params![id],
                |row| {
                    Ok(GalleryItem {
                        id: row.get(0)?,
                        job_id: row.get(1)?,
                        path: row.get(2)?,
                        thumbnail_path: row.get(3)?,
                        metadata_json: row.get(4)?,
                        created_at: row.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Delete one gallery row in a single transaction.
    ///
    /// The linked job's history row goes too, but only when the job is finished
    /// and no other gallery row still points at it: deleting one image of a batch
    /// keeps the job until its last image is gone. Returns `None` when the row
    /// did not exist.
    pub fn delete_gallery_item(&self, id: &str) -> Result<Option<GalleryItem>, String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let Some(item) = self.get_gallery_item(id)? else {
            return Ok(None);
        };
        tx.execute("DELETE FROM gallery_items WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        if let Some(job_id) = item.job_id.as_deref() {
            tx.execute(
                "DELETE FROM jobs
                 WHERE id = ?1
                   AND status IN ('completed', 'failed', 'cancelled')
                   AND NOT EXISTS (SELECT 1 FROM gallery_items WHERE job_id = ?1)",
                params![job_id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Some(item))
    }

    pub fn list_gallery_by_job(&self, job_id: &str) -> Result<Vec<GalleryItem>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, job_id, path, thumbnail_path, metadata_json, created_at
                 FROM gallery_items WHERE job_id = ?1 ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![job_id], |row| {
                Ok(GalleryItem {
                    id: row.get(0)?,
                    job_id: row.get(1)?,
                    path: row.get(2)?,
                    thumbnail_path: row.get(3)?,
                    metadata_json: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// All gallery rows that still point at a job (for history list join).
    pub fn list_gallery_with_job(&self) -> Result<Vec<GalleryItem>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, job_id, path, thumbnail_path, metadata_json, created_at
                 FROM gallery_items
                 WHERE job_id IS NOT NULL
                 ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(GalleryItem {
                    id: row.get(0)?,
                    job_id: row.get(1)?,
                    path: row.get(2)?,
                    thumbnail_path: row.get(3)?,
                    metadata_json: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn set_gallery_thumbnail(&self, id: &str, thumbnail_path: &str) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE gallery_items SET thumbnail_path = ?1 WHERE id = ?2",
                params![thumbnail_path, id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_gallery_paths(
        &self,
        id: &str,
        path: &str,
        thumbnail_path: Option<&str>,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE gallery_items SET path = ?1, thumbnail_path = ?2 WHERE id = ?3",
                params![path, thumbnail_path, id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::JobStatus;
    use std::fs;
    use std::path::PathBuf;

    /// A throwaway on-disk DB (foreign keys on, real migrations) removed on drop.
    struct TempDb {
        db: Db,
        dir: PathBuf,
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = self.db.close_disk();
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn temp_db() -> TempDb {
        let dir = std::env::temp_dir().join(format!("ogs-gallery-db-{}", uuid::Uuid::new_v4()));
        let db = Db::open(&dir).unwrap();
        TempDb { db, dir }
    }

    /// A job the worker has taken, then moved on to `status`.
    fn job(db: &Db, status: JobStatus) -> String {
        let job = db.create_job("generate", "{}").unwrap();
        let mut path = vec![JobStatus::Running];
        if status != JobStatus::Running {
            path.push(status);
        }
        crate::db::job_tests::walk(db, &job.id, &path);
        job.id
    }

    fn image(db: &Db, job_id: Option<&str>, name: &str) -> String {
        db.add_gallery_item(job_id, &format!("{name}.png"), None, "{}")
            .unwrap()
            .id
    }

    #[test]
    fn delete_gallery_item_keeps_batch_job_until_last_image() {
        let t = temp_db();
        let job_id = job(&t.db, JobStatus::Completed);
        let first = image(&t.db, Some(&job_id), "a");
        let second = image(&t.db, Some(&job_id), "b");

        let deleted = t.db.delete_gallery_item(&first).unwrap().unwrap();
        assert_eq!(deleted.id, first);
        assert!(
            t.db.get_job(&job_id).unwrap().is_some(),
            "job still has another image"
        );
        assert!(t.db.get_gallery_item(&first).unwrap().is_none());
        assert!(t.db.get_gallery_item(&second).unwrap().is_some());

        t.db.delete_gallery_item(&second).unwrap().unwrap();
        assert!(
            t.db.get_job(&job_id).unwrap().is_none(),
            "last image takes the job row with it"
        );
    }

    #[test]
    fn delete_gallery_item_never_removes_an_active_job() {
        let t = temp_db();
        let job_id = job(&t.db, JobStatus::Running);
        let only = image(&t.db, Some(&job_id), "a");

        t.db.delete_gallery_item(&only).unwrap().unwrap();
        assert_eq!(
            t.db.get_job(&job_id).unwrap().unwrap().status,
            JobStatus::Running
        );
    }

    #[test]
    fn delete_gallery_item_missing_or_unlinked() {
        let t = temp_db();
        assert!(t.db.delete_gallery_item("nope").unwrap().is_none());

        let loose = image(&t.db, None, "loose");
        let deleted = t.db.delete_gallery_item(&loose).unwrap().unwrap();
        assert_eq!(deleted.job_id, None);
        assert!(t.db.get_gallery_item(&loose).unwrap().is_none());
    }

    #[test]
    fn delete_history_job_refuses_active_job_without_touching_gallery() {
        let t = temp_db();
        let job_id = job(&t.db, JobStatus::Running);
        let img = image(&t.db, Some(&job_id), "a");

        assert!(t.db.delete_history_job(&job_id, true).unwrap().is_none());
        assert!(t.db.delete_history_job("missing", true).unwrap().is_none());

        let kept = t.db.get_gallery_item(&img).unwrap().unwrap();
        assert_eq!(kept.job_id.as_deref(), Some(job_id.as_str()));
        assert!(t.db.get_job(&job_id).unwrap().is_some());
    }

    #[test]
    fn delete_history_job_can_keep_images() {
        let t = temp_db();
        let job_id = job(&t.db, JobStatus::Completed);
        let img = image(&t.db, Some(&job_id), "a");

        let removed = t.db.delete_history_job(&job_id, false).unwrap().unwrap();
        assert!(removed.is_empty());
        assert!(t.db.get_job(&job_id).unwrap().is_none());
        let kept = t.db.get_gallery_item(&img).unwrap().unwrap();
        assert_eq!(kept.job_id, None, "image stays, unlinked from the job");
    }

    #[test]
    fn delete_history_job_with_images() {
        let t = temp_db();
        let job_id = job(&t.db, JobStatus::Cancelled);
        let a = image(&t.db, Some(&job_id), "a");
        let b = image(&t.db, Some(&job_id), "b");
        let other = image(&t.db, None, "other");

        let removed = t.db.delete_history_job(&job_id, true).unwrap().unwrap();
        let mut ids: Vec<_> = removed.into_iter().map(|i| i.id).collect();
        ids.sort();
        let mut want = vec![a.clone(), b];
        want.sort();
        assert_eq!(ids, want);
        assert!(t.db.get_job(&job_id).unwrap().is_none());
        assert!(t.db.get_gallery_item(&a).unwrap().is_none());
        assert!(t.db.get_gallery_item(&other).unwrap().is_some());
    }
}
