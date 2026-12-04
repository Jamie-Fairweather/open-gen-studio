use rusqlite::{params, params_from_iter, OptionalExtension, Row};

use super::{finish_page, now_secs, page_fetch, Db, GalleryItem, PageCursor};

const GALLERY_COLUMNS: &str = "id, job_id, path, thumbnail_path, metadata_json, created_at";

fn gallery_from_row(row: &Row<'_>) -> rusqlite::Result<GalleryItem> {
    Ok(GalleryItem {
        id: row.get(0)?,
        job_id: row.get(1)?,
        path: row.get(2)?,
        thumbnail_path: row.get(3)?,
        metadata_json: row.get(4)?,
        created_at: row.get(5)?,
    })
}

/// A gallery row plus its page cursor; the query selects `rowid` as column 6.
fn gallery_page_row(row: &Row<'_>) -> rusqlite::Result<(GalleryItem, PageCursor)> {
    let item = gallery_from_row(row)?;
    let cursor = PageCursor {
        at: item.created_at,
        seq: row.get(6)?,
    };
    Ok((item, cursor))
}

impl Db {
    fn query_gallery<P: rusqlite::Params>(
        &self,
        sql: &str,
        params: P,
    ) -> Result<Vec<GalleryItem>, String> {
        let mut stmt = self.conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params, gallery_from_row)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// One page of the gallery, newest first (rows from the same second: last written
    /// first). `before` is the previous page's `next` cursor; `None` starts at the newest
    /// row. Returns the rows and where the following page starts (`None` on the last page).
    pub fn list_gallery_page(
        &self,
        before: Option<PageCursor>,
        limit: u32,
    ) -> Result<(Vec<GalleryItem>, Option<PageCursor>), String> {
        let order = "ORDER BY created_at DESC, rowid DESC";
        let fetch = page_fetch(limit);
        let rows = match before {
            Some(c) => {
                let sql = format!(
                    "SELECT {GALLERY_COLUMNS}, rowid FROM gallery_items
                     WHERE (created_at, rowid) < (?1, ?2) {order} LIMIT ?3"
                );
                let mut stmt = self.conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![c.at, c.seq, fetch], gallery_page_row)
                    .map_err(|e| e.to_string())?;
                rows.collect::<Result<Vec<_>, _>>()
            }
            None => {
                let sql =
                    format!("SELECT {GALLERY_COLUMNS}, rowid FROM gallery_items {order} LIMIT ?1");
                let mut stmt = self.conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![fetch], gallery_page_row)
                    .map_err(|e| e.to_string())?;
                rows.collect::<Result<Vec<_>, _>>()
            }
        }
        .map_err(|e| e.to_string())?;
        Ok(finish_page(rows, limit))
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
                &format!("SELECT {GALLERY_COLUMNS} FROM gallery_items WHERE id = ?1"),
                params![id],
                gallery_from_row,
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
        self.query_gallery(
            &format!(
                "SELECT {GALLERY_COLUMNS} FROM gallery_items
                 WHERE job_id = ?1 ORDER BY created_at DESC, rowid DESC"
            ),
            params![job_id],
        )
    }

    /// Gallery rows that point at any of `job_ids`, newest first: only the rows one
    /// History page shows, never the whole gallery.
    pub fn list_gallery_for_jobs(&self, job_ids: &[String]) -> Result<Vec<GalleryItem>, String> {
        let mut out = Vec::new();
        // Stays well under SQLite's bound-parameter limit whatever the page size.
        for chunk in job_ids.chunks(500) {
            let marks = vec!["?"; chunk.len()].join(", ");
            out.extend(self.query_gallery(
                &format!(
                    "SELECT {GALLERY_COLUMNS} FROM gallery_items
                     WHERE job_id IN ({marks}) ORDER BY created_at DESC, rowid DESC"
                ),
                params_from_iter(chunk),
            )?);
        }
        Ok(out)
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
    use crate::db::{JobKind, JobStatus};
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
        let job = db.create_job(JobKind::Generate, "{}").unwrap();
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

    fn set_created(db: &Db, id: &str, at: i64) {
        db.conn
            .execute(
                "UPDATE gallery_items SET created_at = ?1 WHERE id = ?2",
                params![at, id],
            )
            .unwrap();
    }

    /// Every page from the newest, `limit` rows at a time, as id lists.
    fn all_pages(db: &Db, limit: u32) -> Vec<Vec<String>> {
        let mut pages = Vec::new();
        let mut before = None;
        loop {
            let (items, next) = db.list_gallery_page(before, limit).unwrap();
            pages.push(items.into_iter().map(|i| i.id).collect());
            match next {
                Some(c) => before = Some(c),
                None => return pages,
            }
        }
    }

    #[test]
    fn gallery_pages_newest_first_and_break_same_second_ties_by_write_order() {
        let t = temp_db();
        // a, b, c share one second; d is older; e is newest.
        let a = image(&t.db, None, "a");
        let b = image(&t.db, None, "b");
        let c = image(&t.db, None, "c");
        let d = image(&t.db, None, "d");
        let e = image(&t.db, None, "e");
        for id in [&a, &b, &c] {
            set_created(&t.db, id, 100);
        }
        set_created(&t.db, &d, 50);
        set_created(&t.db, &e, 200);

        assert_eq!(
            all_pages(&t.db, 2),
            vec![
                vec![e.clone(), c.clone()],
                vec![b.clone(), a.clone()],
                vec![d.clone()]
            ]
        );
        // Exactly one full page: no empty trailing page.
        assert_eq!(all_pages(&t.db, 5), vec![vec![e, c, b, a, d]]);
    }

    #[test]
    fn gallery_page_cursor_ignores_rows_added_after_the_first_page() {
        let t = temp_db();
        let old = image(&t.db, None, "old");
        let older = image(&t.db, None, "older");
        set_created(&t.db, &old, 20);
        set_created(&t.db, &older, 10);

        let (first, next) = t.db.list_gallery_page(None, 1).unwrap();
        assert_eq!(first[0].id, old);
        // A new image lands while the user scrolls: the next page neither repeats nor skips.
        image(&t.db, None, "new");
        let (second, next) = t.db.list_gallery_page(next, 1).unwrap();
        assert_eq!(second[0].id, older);
        assert!(next.is_none());
    }

    #[test]
    fn gallery_page_limit_is_clamped() {
        let t = temp_db();
        image(&t.db, None, "a");
        image(&t.db, None, "b");
        let (items, next) = t.db.list_gallery_page(None, 0).unwrap();
        assert_eq!(items.len(), 1, "a zero limit still returns one row");
        assert!(next.is_some());
        let (items, _) = t.db.list_gallery_page(None, u32::MAX).unwrap();
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn list_gallery_for_jobs_returns_only_those_jobs_rows() {
        let t = temp_db();
        let j1 = job(&t.db, JobStatus::Completed);
        let j2 = job(&t.db, JobStatus::Completed);
        let j3 = job(&t.db, JobStatus::Completed);
        let a = image(&t.db, Some(&j1), "a");
        let b = image(&t.db, Some(&j2), "b");
        image(&t.db, Some(&j3), "c");
        image(&t.db, None, "loose");

        let mut ids: Vec<_> =
            t.db.list_gallery_for_jobs(&[j1, j2])
                .unwrap()
                .into_iter()
                .map(|i| i.id)
                .collect();
        ids.sort();
        let mut want = vec![a, b];
        want.sort();
        assert_eq!(ids, want);
        assert!(t.db.list_gallery_for_jobs(&[]).unwrap().is_empty());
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
