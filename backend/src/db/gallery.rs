use std::collections::HashSet;

use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, OptionalExtension, Row};

use super::data_path::DataRoot;
use super::{
    finish_page, now_secs, page_fetch, Db, GalleryBlueprint, GalleryChatFilter, GalleryFilter,
    GalleryItem, PageCursor,
};
use crate::media::MediaCategory;

const GALLERY_COLUMNS: &str =
    "id, job_id, path, thumbnail_path, metadata_json, created_at, favorite, category, thumbnail_rev";

/// Ids bound per `IN (...)` list: well under SQLite's bound-parameter limit.
const ID_CHUNK: usize = 500;

/// A gallery row, its file and thumbnail resolved under the library folder `root`.
fn gallery_from_row(row: &Row<'_>, root: &DataRoot) -> rusqlite::Result<GalleryItem> {
    let path: String = row.get(2)?;
    Ok(GalleryItem {
        id: row.get(0)?,
        job_id: row.get(1)?,
        path: root.resolve(&path),
        thumbnail_path: root.resolve_opt(row.get(3)?),
        metadata_json: row.get(4)?,
        created_at: row.get(5)?,
        favorite: row.get(6)?,
        category: MediaCategory::parse(&row.get::<_, String>(7)?),
        thumbnail_rev: row.get(8)?,
    })
}

/// A gallery row plus its page cursor; the query selects `rowid` as column 9.
fn gallery_page_row(row: &Row<'_>, root: &DataRoot) -> rusqlite::Result<(GalleryItem, PageCursor)> {
    let item = gallery_from_row(row, root)?;
    let cursor = PageCursor {
        at: item.created_at,
        seq: row.get(9)?,
    };
    Ok((item, cursor))
}

/// A file in the gallery folder that has no row, ready to be recorded with
/// [`Db::add_found_gallery_items`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundGalleryFile {
    /// The file's full path.
    pub path: String,
    /// Its thumbnail under `previews/`, when one could be written.
    pub thumbnail_path: Option<String>,
    /// The record read back from the file (`GalleryMetadata`), or `{}` when it holds none.
    pub metadata_json: String,
    /// When it was saved (unix seconds): the file's modified time.
    pub created_at: i64,
}

/// How a stored gallery path is compared with a file found on disk: `/` separators, and on
/// Windows (whose paths ignore case) lower case.
fn path_key(stored: &str) -> String {
    let key = stored.replace('\\', "/");
    if cfg!(windows) {
        key.to_lowercase()
    } else {
        key
    }
}

/// The files the gallery rows point at, read once: tells whether a file on disk has a row
/// without holding the DB while a whole folder is walked.
#[derive(Debug, Clone)]
pub struct ListedGalleryFiles {
    keys: HashSet<String>,
    root: DataRoot,
}

impl ListedGalleryFiles {
    /// True when a gallery row points at `path`, under any spelling of the library folder.
    pub fn contains(&self, path: &str) -> bool {
        self.keys.contains(&self.key(path))
    }

    fn key(&self, path: &str) -> String {
        path_key(&self.root.store(path))
    }
}

/// The FTS5 query for a gallery search box: every word must start a word of the prompt,
/// in any order. Each word is quoted, so FTS syntax (`AND`, `NOT`, `-`, `:` …) is matched
/// as text, never run. `None` when nothing searchable was typed (blank, or only symbols).
fn prompt_match(query: &str) -> Option<String> {
    let terms: Vec<String> = query
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// The `WHERE` clause (empty when nothing narrows) and its bound values for the rows
/// `filter` keeps, from `before` on when given. Every clause is answered from an index (see
/// migrations V9, V13 and V18); `favorite = 1` and `chat_thread_id IS NOT NULL` are literals
/// so the partial favourites and chat indexes apply. Hiding chat pictures has no index of its
/// own: it reads the date (or tab) index in order and skips them.
fn gallery_where(before: Option<PageCursor>, filter: &GalleryFilter) -> (String, Vec<Value>) {
    let mut clauses: Vec<&str> = Vec::new();
    let mut args: Vec<Value> = Vec::new();
    if let Some(c) = before {
        clauses.push("(created_at, rowid) < (?, ?)");
        args.extend([Value::Integer(c.at), Value::Integer(c.seq)]);
    }
    if let Some(category) = filter.category {
        clauses.push("category = ?");
        args.push(Value::Text(category.as_str().to_string()));
    }
    if filter.favorites_only {
        clauses.push("favorite = 1");
    }
    match filter.chat.unwrap_or_default() {
        GalleryChatFilter::All => {}
        GalleryChatFilter::Only => clauses.push("chat_thread_id IS NOT NULL"),
        GalleryChatFilter::Hide => clauses.push("chat_thread_id IS NULL"),
    }
    if let Some(id) = filter.blueprint_id.as_deref().filter(|id| !id.is_empty()) {
        clauses.push("blueprint_id = ?");
        args.push(Value::Text(id.to_string()));
    }
    if let Some(since) = filter.since {
        clauses.push("created_at >= ?");
        args.push(Value::Integer(since));
    }
    if let Some(until) = filter.until {
        clauses.push("created_at < ?");
        args.push(Value::Integer(until));
    }
    if let Some(m) = filter.query.as_deref().and_then(prompt_match) {
        clauses.push("rowid IN (SELECT rowid FROM gallery_search WHERE gallery_search MATCH ?)");
        args.push(Value::Text(m));
    }
    let filter_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    (filter_sql, args)
}

/// The SQL for one gallery page and its bound values (the last is the row limit).
fn gallery_page_query(
    before: Option<PageCursor>,
    limit: u32,
    filter: &GalleryFilter,
) -> (String, Vec<Value>) {
    let (filter_sql, mut args) = gallery_where(before, filter);
    args.push(Value::Integer(page_fetch(limit)));
    let sql = format!(
        "SELECT {GALLERY_COLUMNS}, rowid FROM gallery_items {filter_sql}
         ORDER BY created_at DESC, rowid DESC LIMIT ?"
    );
    (sql, args)
}

impl Db {
    fn query_gallery<P: rusqlite::Params>(
        &self,
        sql: &str,
        params: P,
    ) -> Result<Vec<GalleryItem>, String> {
        let mut stmt = self.conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params, |row| gallery_from_row(row, &self.root))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// One page of the gallery rows `filter` keeps, newest first (rows from the same
    /// second: last written first). `before` is the previous page's `next` cursor, from
    /// the same filter; `None` starts at the newest row. Returns the rows and where the
    /// following page starts (`None` on the last page).
    pub fn list_gallery_page(
        &self,
        before: Option<PageCursor>,
        limit: u32,
        filter: &GalleryFilter,
    ) -> Result<(Vec<GalleryItem>, Option<PageCursor>), String> {
        let (sql, args) = gallery_page_query(before, limit, filter);
        let mut stmt = self.conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params_from_iter(args), |row| {
                gallery_page_row(row, &self.root)
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(finish_page(rows, limit))
    }

    /// How many gallery rows `filter` keeps, across every page.
    pub fn count_gallery(&self, filter: &GalleryFilter) -> Result<u32, String> {
        let (filter_sql, args) = gallery_where(None, filter);
        self.conn
            .query_row(
                &format!("SELECT count(*) FROM gallery_items {filter_sql}"),
                params_from_iter(args),
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())
    }

    /// Every Blueprint the gallery holds images from, with the name saved on its newest image
    /// and that row's category, sorted by name. Read from the `blueprint_id` index.
    pub fn list_gallery_blueprints(&self) -> Result<Vec<GalleryBlueprint>, String> {
        // With `max()`, SQLite reads the other columns from the row holding the max.
        let mut stmt = self
            .conn
            .prepare(
                "SELECT blueprint_id,
                   CASE json_type(metadata_json, '$.blueprintName')
                     WHEN 'text' THEN json_extract(metadata_json, '$.blueprintName') END,
                   category,
                   max(created_at),
                   count(*)
                 FROM gallery_items
                 WHERE blueprint_id IS NOT NULL
                 GROUP BY blueprint_id",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let name: Option<String> = row.get(1)?;
                Ok(GalleryBlueprint {
                    name: name
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| id.clone()),
                    id,
                    category: MediaCategory::parse(&row.get::<_, String>(2)?),
                    count: row.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        out.sort_by_cached_key(|bp| (bp.name.to_lowercase(), bp.id.clone()));
        Ok(out)
    }

    /// Star (or unstar) the rows in `ids`, in one transaction. Ids that no longer exist
    /// are skipped. Returns how many rows changed.
    pub fn set_gallery_favorite(&self, ids: &[String], favorite: bool) -> Result<usize, String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let mut changed = 0;
        for chunk in ids.chunks(ID_CHUNK) {
            let marks = vec!["?"; chunk.len()].join(", ");
            let args = std::iter::once(Value::Integer(i64::from(favorite)))
                .chain(chunk.iter().map(|id| Value::Text(id.clone())));
            changed += tx
                .execute(
                    &format!(
                        "UPDATE gallery_items SET favorite = ?
                         WHERE id IN ({marks}) AND favorite != ?1"
                    ),
                    params_from_iter(args),
                )
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(changed)
    }

    /// Record a newly saved file as a gallery row, dated now.
    pub fn add_gallery_item(
        &self,
        job_id: Option<&str>,
        path: &str,
        thumbnail_path: Option<&str>,
        metadata_json: &str,
    ) -> Result<GalleryItem, String> {
        self.insert_gallery_item(job_id, path, thumbnail_path, metadata_json, now_secs())
    }

    /// Record files found in the gallery folder with no row (put back from the Recycle Bin,
    /// say), in one transaction. Each is dated by its own `created_at`, so it sorts where it
    /// was, and has no job. A file that has a row by now (or is listed twice) is skipped, so
    /// a scan never lists one file twice. Returns the rows added.
    pub fn add_found_gallery_items(
        &self,
        found: &[FoundGalleryFile],
    ) -> Result<Vec<GalleryItem>, String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let mut listed = self.listed_gallery_files()?;
        let mut added = Vec::new();
        for file in found {
            let key = listed.key(&file.path);
            if !listed.keys.insert(key) {
                continue;
            }
            added.push(self.insert_gallery_item(
                None,
                &file.path,
                file.thumbnail_path.as_deref(),
                &file.metadata_json,
                file.created_at,
            )?);
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(added)
    }

    fn insert_gallery_item(
        &self,
        job_id: Option<&str>,
        path: &str,
        thumbnail_path: Option<&str>,
        metadata_json: &str,
        created_at: i64,
    ) -> Result<GalleryItem, String> {
        let id = uuid::Uuid::new_v4().to_string();
        // The DB works the category out (a generated column): read it back.
        let category: String = self
            .conn
            .query_row(
                "INSERT INTO gallery_items (id, job_id, path, thumbnail_path, metadata_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 RETURNING category",
                params![
                    id,
                    job_id,
                    self.root.store(path),
                    self.root.store_opt(thumbnail_path),
                    metadata_json,
                    created_at
                ],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(GalleryItem {
            id,
            job_id: job_id.map(str::to_string),
            path: path.into(),
            thumbnail_path: thumbnail_path.map(str::to_string),
            thumbnail_rev: 0,
            metadata_json: metadata_json.into(),
            created_at,
            favorite: false,
            category: MediaCategory::parse(&category),
        })
    }

    /// Every file a gallery row points at, to tell which files in the gallery folder have
    /// no row.
    pub fn listed_gallery_files(&self) -> Result<ListedGalleryFiles, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT path FROM gallery_items")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut keys = HashSet::new();
        for path in rows {
            let key = path_key(&path.map_err(|e| e.to_string())?);
            // A row still naming a folder the library has left (moved by hand, and not yet
            // repaired by a gallery page) means the same file below `gallery/` here, as
            // `repair_stale_gallery_paths` finds it: a scan must not list that file twice.
            if !key.starts_with("gallery/") {
                if let Some(at) = key.rfind("/gallery/") {
                    keys.insert(key[at + 1..].to_string());
                }
            }
            keys.insert(key);
        }
        Ok(ListedGalleryFiles {
            keys,
            root: self.root.clone(),
        })
    }

    pub fn get_gallery_item(&self, id: &str) -> Result<Option<GalleryItem>, String> {
        self.conn
            .query_row(
                &format!("SELECT {GALLERY_COLUMNS} FROM gallery_items WHERE id = ?1"),
                params![id],
                |row| gallery_from_row(row, &self.root),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Delete the gallery rows in `ids`, all in one transaction.
    ///
    /// A linked job's history row goes too, but only when the job is finished and
    /// no other gallery row still points at it: deleting some images of a batch
    /// keeps the job until its last image is gone. Returns the rows that were
    /// deleted; ids that did not exist are skipped.
    pub fn delete_gallery_items(&self, ids: &[String]) -> Result<Vec<GalleryItem>, String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let mut deleted = Vec::new();
        for id in ids {
            let Some(item) = self.get_gallery_item(id)? else {
                continue;
            };
            tx.execute("DELETE FROM gallery_items WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
            deleted.push(item);
        }
        let mut job_ids: Vec<&str> = deleted
            .iter()
            .filter_map(|item| item.job_id.as_deref())
            .collect();
        job_ids.sort_unstable();
        job_ids.dedup();
        for job_id in job_ids {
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
        Ok(deleted)
    }

    /// Gallery row `id` and the rows it came from, nearest first: the row its `source_id`
    /// names (the generated V18 column), that row's source, and so on, in one query. The list
    /// stops at a row with no source, at a source no longer in the gallery, or after `limit`
    /// rows (a guard against a loop in the links). Empty when `id` is gone.
    pub fn gallery_lineage(&self, id: &str, limit: u32) -> Result<Vec<GalleryItem>, String> {
        self.query_gallery(
            &format!(
                "WITH RECURSIVE chain(link, depth) AS (
                     SELECT ?1, 0
                     UNION ALL
                     SELECT g.source_id, chain.depth + 1
                       FROM chain JOIN gallery_items g ON g.id = chain.link
                      WHERE g.source_id IS NOT NULL AND chain.depth + 1 < ?2
                 )
                 SELECT {GALLERY_COLUMNS} FROM chain JOIN gallery_items ON id = chain.link
                 ORDER BY chain.depth"
            ),
            params![id, limit],
        )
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

    /// Point row `id` at a thumbnail file that was just written (made again, or moved), and
    /// bump its `thumbnail_rev` so every screen loads the new file. Returns the updated row,
    /// or `None` when it is gone.
    pub fn set_gallery_thumbnail(
        &self,
        id: &str,
        thumbnail_path: &str,
    ) -> Result<Option<GalleryItem>, String> {
        let changed = self
            .conn
            .execute(
                "UPDATE gallery_items
                 SET thumbnail_path = ?1, thumbnail_rev = thumbnail_rev + 1
                 WHERE id = ?2",
                params![self.root.store(thumbnail_path), id],
            )
            .map_err(|e| e.to_string())?;
        if changed == 0 {
            return Ok(None);
        }
        self.get_gallery_item(id)
    }

    /// Hand out the next gallery file number for `prefix` in the day folder `folder`: one
    /// past the highest ever handed out there, and at least `at_least` (one past the highest
    /// already on disk). A number is never handed out twice, even after its image is deleted,
    /// so a new image never takes a deleted one's file name. The counter lives in the DB, so
    /// it survives a restart.
    pub fn next_gallery_number(
        &self,
        folder: &str,
        prefix: &str,
        at_least: u32,
    ) -> Result<u32, String> {
        self.conn
            .query_row(
                "INSERT INTO gallery_name_counters (folder, prefix, last) VALUES (?1, ?2, ?3)
                 ON CONFLICT (folder, prefix) DO UPDATE SET last = max(last + 1, excluded.last)
                 RETURNING last",
                params![folder, prefix, at_least.max(1)],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())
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
                params![
                    self.root.store(path),
                    self.root.store_opt(thumbnail_path),
                    id
                ],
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
            let (items, next) = db
                .list_gallery_page(before, limit, &GalleryFilter::default())
                .unwrap();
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

        let (first, next) =
            t.db.list_gallery_page(None, 1, &GalleryFilter::default())
                .unwrap();
        assert_eq!(first[0].id, old);
        // A new image lands while the user scrolls: the next page neither repeats nor skips.
        image(&t.db, None, "new");
        let (second, next) =
            t.db.list_gallery_page(next, 1, &GalleryFilter::default())
                .unwrap();
        assert_eq!(second[0].id, older);
        assert!(next.is_none());
    }

    #[test]
    fn gallery_page_limit_is_clamped() {
        let t = temp_db();
        image(&t.db, None, "a");
        image(&t.db, None, "b");
        let (items, next) =
            t.db.list_gallery_page(None, 0, &GalleryFilter::default())
                .unwrap();
        assert_eq!(items.len(), 1, "a zero limit still returns one row");
        assert!(next.is_some());
        let (items, _) =
            t.db.list_gallery_page(None, u32::MAX, &GalleryFilter::default())
                .unwrap();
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

    fn ids_of(items: Vec<GalleryItem>) -> Vec<String> {
        items.into_iter().map(|i| i.id).collect()
    }

    #[test]
    fn delete_gallery_items_keeps_batch_job_until_last_image() {
        let t = temp_db();
        let job_id = job(&t.db, JobStatus::Completed);
        let first = image(&t.db, Some(&job_id), "a");
        let second = image(&t.db, Some(&job_id), "b");

        let deleted =
            t.db.delete_gallery_items(std::slice::from_ref(&first))
                .unwrap();
        assert_eq!(ids_of(deleted), vec![first.clone()]);
        assert!(
            t.db.get_job(&job_id).unwrap().is_some(),
            "job still has another image"
        );
        assert!(t.db.get_gallery_item(&first).unwrap().is_none());
        assert!(t.db.get_gallery_item(&second).unwrap().is_some());

        t.db.delete_gallery_items(&[second]).unwrap();
        assert!(
            t.db.get_job(&job_id).unwrap().is_none(),
            "last image takes the job row with it"
        );
    }

    #[test]
    fn delete_gallery_items_removes_a_whole_selection_at_once() {
        let t = temp_db();
        let done = job(&t.db, JobStatus::Completed);
        let other = job(&t.db, JobStatus::Completed);
        let a = image(&t.db, Some(&done), "a");
        let b = image(&t.db, Some(&done), "b");
        let c = image(&t.db, Some(&other), "c");
        let kept = image(&t.db, Some(&other), "kept");
        let loose = image(&t.db, None, "loose");

        let deleted =
            t.db.delete_gallery_items(&[
                a.clone(),
                "missing".into(),
                b.clone(),
                c.clone(),
                loose.clone(),
            ])
            .unwrap();

        assert_eq!(
            ids_of(deleted),
            vec![a, b, c, loose],
            "missing ids are skipped"
        );
        assert!(
            t.db.get_job(&done).unwrap().is_none(),
            "a job whose every image went in one call goes too"
        );
        assert!(
            t.db.get_job(&other).unwrap().is_some(),
            "a job with an image left stays"
        );
        assert!(t.db.get_gallery_item(&kept).unwrap().is_some());
    }

    #[test]
    fn delete_gallery_items_never_removes_an_active_job() {
        let t = temp_db();
        let job_id = job(&t.db, JobStatus::Running);
        let only = image(&t.db, Some(&job_id), "a");

        assert_eq!(t.db.delete_gallery_items(&[only]).unwrap().len(), 1);
        assert_eq!(
            t.db.get_job(&job_id).unwrap().unwrap().status,
            JobStatus::Running
        );
    }

    #[test]
    fn delete_gallery_items_missing_or_unlinked() {
        let t = temp_db();
        assert!(t
            .db
            .delete_gallery_items(&["nope".into()])
            .unwrap()
            .is_empty());
        assert!(t.db.delete_gallery_items(&[]).unwrap().is_empty());

        let loose = image(&t.db, None, "loose");
        let deleted =
            t.db.delete_gallery_items(std::slice::from_ref(&loose))
                .unwrap();
        assert_eq!(deleted[0].job_id, None);
        assert!(t.db.get_gallery_item(&loose).unwrap().is_none());
    }

    /// A saved image with this metadata (as the generate worker writes it).
    fn made(db: &Db, meta: serde_json::Value) -> String {
        db.add_gallery_item(None, "x.png", None, &meta.to_string())
            .unwrap()
            .id
    }

    fn by_prompt(db: &Db, prompt: &str) -> String {
        made(db, serde_json::json!({ "prompt": prompt }))
    }

    /// Every id `filter` keeps, newest first (one big page).
    fn matching(db: &Db, filter: GalleryFilter) -> Vec<String> {
        ids_of(db.list_gallery_page(None, 500, &filter).unwrap().0)
    }

    fn search(db: &Db, query: &str) -> Vec<String> {
        matching(
            db,
            GalleryFilter {
                query: Some(query.into()),
                ..GalleryFilter::default()
            },
        )
    }

    #[test]
    fn search_matches_word_starts_in_any_order_and_any_case() {
        let t = temp_db();
        let car = by_prompt(&t.db, "A red sports CAR at dusk");
        let cat = by_prompt(&t.db, "a sleepy cat, red collar");
        let cafe = by_prompt(&t.db, "Café terrace");
        set_created(&t.db, &car, 30);
        set_created(&t.db, &cat, 20);
        set_created(&t.db, &cafe, 10);

        assert_eq!(search(&t.db, "red"), vec![car.clone(), cat.clone()]);
        assert_eq!(
            search(&t.db, "ca"),
            vec![car.clone(), cat.clone(), cafe.clone()]
        );
        assert_eq!(
            search(&t.db, "car red"),
            vec![car.clone()],
            "every word, any order"
        );
        assert_eq!(search(&t.db, "CAT"), vec![cat.clone()]);
        assert_eq!(
            search(&t.db, "cafe"),
            vec![cafe.clone()],
            "accents don't matter"
        );
        assert!(
            search(&t.db, "ed").is_empty(),
            "words match from their start"
        );
        assert!(search(&t.db, "dog").is_empty());
        // Blank or symbol-only text searches nothing, so it filters nothing.
        assert_eq!(search(&t.db, "  ").len(), 3);
        assert_eq!(search(&t.db, "!! ?").len(), 3);
    }

    #[test]
    fn search_text_is_never_run_as_fts_syntax() {
        let t = temp_db();
        let quoted = by_prompt(&t.db, r#"sign that says "NOT open""#);
        by_prompt(&t.db, "open field");
        for query in [
            r#""not"#,
            "NOT",
            "open: NOT",
            "(not",
            "not)",
            "not*",
            "-not",
            "^not",
        ] {
            assert_eq!(search(&t.db, query), vec![quoted.clone()], "{query}");
        }
    }

    #[test]
    fn search_reads_the_prompt_where_older_rows_kept_it() {
        let t = temp_db();
        let in_values = made(
            &t.db,
            serde_json::json!({ "values": { "prompt": "misty forest" } }),
        );
        // The top-level prompt wins, as the screens read it.
        let both = made(
            &t.db,
            serde_json::json!({ "prompt": "harbour", "values": { "prompt": "forest" } }),
        );
        let broken =
            t.db.add_gallery_item(None, "b.png", None, "{not json")
                .unwrap()
                .id;
        let odd = made(&t.db, serde_json::json!({ "prompt": 42, "blueprintId": 7 }));

        assert_eq!(search(&t.db, "forest"), vec![in_values]);
        assert_eq!(search(&t.db, "harbour"), vec![both]);
        // Rows the search can't read still list.
        let all = matching(&t.db, GalleryFilter::default());
        assert!(all.contains(&broken) && all.contains(&odd));
    }

    #[test]
    fn search_index_follows_deletes_and_metadata_rewrites() {
        let t = temp_db();
        let a = by_prompt(&t.db, "lighthouse at night");
        let b = by_prompt(&t.db, "lighthouse in fog");
        t.db.delete_gallery_items(&[a]).unwrap();
        assert_eq!(search(&t.db, "lighthouse"), vec![b.clone()]);

        // Metadata rewritten in place.
        t.db.conn
            .execute(
                "UPDATE gallery_items SET metadata_json = ?1 WHERE id = ?2",
                params![serde_json::json!({ "prompt": "windmill" }).to_string(), b],
            )
            .unwrap();
        assert!(search(&t.db, "lighthouse").is_empty());
        assert_eq!(search(&t.db, "windmill"), vec![b.clone()]);

        // A History delete with images removes rows by job, not by id.
        let job_id = job(&t.db, JobStatus::Completed);
        let c =
            t.db.add_gallery_item(Some(&job_id), "c.png", None, r#"{"prompt":"windmill"}"#)
                .unwrap()
                .id;
        assert_eq!(search(&t.db, "windmill").len(), 2);
        t.db.delete_history_job(&job_id, true).unwrap();
        assert_eq!(search(&t.db, "windmill"), vec![b]);
        assert!(!search(&t.db, "windmill").contains(&c));
        t.db.conn
            .execute(
                "INSERT INTO gallery_search (gallery_search, rank) VALUES ('integrity-check', 1)",
                [],
            )
            .expect("the search index matches the gallery");
    }

    #[test]
    fn favourites_star_unstar_and_filter() {
        let t = temp_db();
        let a = by_prompt(&t.db, "a");
        let b = by_prompt(&t.db, "b");
        let c = by_prompt(&t.db, "c");
        set_created(&t.db, &a, 30);
        set_created(&t.db, &b, 20);
        set_created(&t.db, &c, 10);
        let favourites = || {
            matching(
                &t.db,
                GalleryFilter {
                    favorites_only: true,
                    ..GalleryFilter::default()
                },
            )
        };
        assert!(favourites().is_empty());
        assert!(!t.db.get_gallery_item(&a).unwrap().unwrap().favorite);

        let changed =
            t.db.set_gallery_favorite(&[c.clone(), a.clone(), "gone".into()], true)
                .unwrap();
        assert_eq!(changed, 2);
        assert_eq!(favourites(), vec![a.clone(), c.clone()]);
        assert!(t.db.get_gallery_item(&a).unwrap().unwrap().favorite);
        // Starring again changes nothing.
        assert_eq!(
            t.db.set_gallery_favorite(std::slice::from_ref(&a), true)
                .unwrap(),
            0
        );

        t.db.set_gallery_favorite(&[a], false).unwrap();
        assert_eq!(favourites(), vec![c]);
    }

    #[test]
    fn filters_by_blueprint_and_date_and_combine() {
        let t = temp_db();
        let bp = |id: &str, prompt: &str| {
            made(
                &t.db,
                serde_json::json!({ "blueprintId": id, "prompt": prompt }),
            )
        };
        let old_flux = bp("flux", "castle");
        let new_flux = bp("flux", "castle at dawn");
        let sdxl = bp("sdxl", "castle");
        let none = by_prompt(&t.db, "castle");
        set_created(&t.db, &old_flux, 100);
        set_created(&t.db, &new_flux, 300);
        set_created(&t.db, &sdxl, 200);
        set_created(&t.db, &none, 250);

        let flux = GalleryFilter {
            blueprint_id: Some("flux".into()),
            ..GalleryFilter::default()
        };
        assert_eq!(
            matching(&t.db, flux.clone()),
            vec![new_flux.clone(), old_flux.clone()]
        );
        // `since` is inclusive, `until` exclusive.
        let window = GalleryFilter {
            since: Some(200),
            until: Some(300),
            ..GalleryFilter::default()
        };
        assert_eq!(matching(&t.db, window), vec![none, sdxl]);
        let combined = GalleryFilter {
            query: Some("dawn".into()),
            since: Some(150),
            ..flux.clone()
        };
        assert_eq!(matching(&t.db, combined), vec![new_flux]);
        // An empty Blueprint id filters nothing.
        let blank = GalleryFilter {
            blueprint_id: Some(String::new()),
            ..GalleryFilter::default()
        };
        assert_eq!(matching(&t.db, blank).len(), 4);
    }

    /// A gallery of two chat pictures (newest first: `chat_new`, `chat_old`) and two
    /// ordinary ones, one of which names a chat with a blank thread id (not a chat picture).
    struct ChatGallery {
        t: TempDb,
        chat_new: String,
        chat_old: String,
        plain: String,
        blank_thread: String,
    }

    fn chat_gallery() -> ChatGallery {
        let t = temp_db();
        let chat = |thread: &str, prompt: &str| {
            made(
                &t.db,
                serde_json::json!({
                    "prompt": prompt,
                    "chat": { "threadId": thread, "messageId": "m" },
                }),
            )
        };
        let chat_old = chat("t1", "fox");
        let chat_new = chat("t2", "fox in the rain");
        let plain = by_prompt(&t.db, "fox");
        let blank_thread = chat("", "fox");
        set_created(&t.db, &chat_old, 100);
        set_created(&t.db, &plain, 200);
        set_created(&t.db, &chat_new, 300);
        set_created(&t.db, &blank_thread, 50);
        ChatGallery {
            t,
            chat_new,
            chat_old,
            plain,
            blank_thread,
        }
    }

    /// The rows `filter` lists, checked against what [`Db::count_gallery`] says.
    fn listed_and_counted(db: &Db, filter: GalleryFilter) -> Vec<String> {
        let ids = matching(db, filter.clone());
        assert_eq!(
            db.count_gallery(&filter).unwrap() as usize,
            ids.len(),
            "{filter:?}: the count disagrees with the list"
        );
        ids
    }

    fn chat_filter(chat: GalleryChatFilter) -> GalleryFilter {
        GalleryFilter {
            chat: Some(chat),
            ..GalleryFilter::default()
        }
    }

    #[test]
    fn gallery_filter_chat_only() {
        let g = chat_gallery();
        assert_eq!(
            listed_and_counted(&g.t.db, chat_filter(GalleryChatFilter::Only)),
            vec![g.chat_new.clone(), g.chat_old.clone()]
        );
        // Every other filter still narrows it.
        let rain = GalleryFilter {
            query: Some("rain".into()),
            ..chat_filter(GalleryChatFilter::Only)
        };
        assert_eq!(listed_and_counted(&g.t.db, rain), vec![g.chat_new.clone()]);
        // All, or no choice at all, lists every row.
        let everything = vec![g.chat_new, g.plain, g.chat_old, g.blank_thread];
        assert_eq!(
            listed_and_counted(&g.t.db, chat_filter(GalleryChatFilter::All)),
            everything
        );
        assert_eq!(
            listed_and_counted(&g.t.db, GalleryFilter::default()),
            everything
        );
    }

    #[test]
    fn gallery_filter_chat_hide() {
        let g = chat_gallery();
        assert_eq!(
            listed_and_counted(&g.t.db, chat_filter(GalleryChatFilter::Hide)),
            vec![g.plain.clone(), g.blank_thread.clone()]
        );
        // Pages chain their cursor past the hidden rows.
        let (first, next) =
            g.t.db
                .list_gallery_page(None, 1, &chat_filter(GalleryChatFilter::Hide))
                .unwrap();
        assert_eq!(ids_of(first), vec![g.plain]);
        let (second, next) =
            g.t.db
                .list_gallery_page(next, 1, &chat_filter(GalleryChatFilter::Hide))
                .unwrap();
        assert_eq!(ids_of(second), vec![g.blank_thread]);
        assert_eq!(next, None);
    }

    #[test]
    fn gallery_filter_chat_with_favourites() {
        let g = chat_gallery();
        g.t.db
            .set_gallery_favorite(&[g.chat_old.clone(), g.plain.clone()], true)
            .unwrap();
        let favourites = |chat| GalleryFilter {
            favorites_only: true,
            ..chat_filter(chat)
        };
        assert_eq!(
            listed_and_counted(&g.t.db, favourites(GalleryChatFilter::Only)),
            vec![g.chat_old.clone()]
        );
        assert_eq!(
            listed_and_counted(&g.t.db, favourites(GalleryChatFilter::Hide)),
            vec![g.plain.clone()]
        );
        assert_eq!(
            listed_and_counted(&g.t.db, favourites(GalleryChatFilter::All)),
            vec![g.plain, g.chat_old]
        );
    }

    #[test]
    fn filtered_pages_chain_their_cursor() {
        let t = temp_db();
        let mut want = Vec::new();
        for i in 0..7 {
            let id = by_prompt(&t.db, &format!("tree {i}"));
            set_created(&t.db, &id, 100 - i);
            want.push(id);
            by_prompt(&t.db, "rock");
        }
        let filter = GalleryFilter {
            query: Some("tree".into()),
            ..GalleryFilter::default()
        };
        let mut got = Vec::new();
        let mut before = None;
        loop {
            let (items, next) = t.db.list_gallery_page(before, 3, &filter).unwrap();
            assert!(items.len() <= 3);
            got.extend(ids_of(items));
            match next {
                Some(c) => before = Some(c),
                None => break,
            }
        }
        assert_eq!(got, want);
    }

    #[test]
    fn each_tab_pages_and_counts_on_its_own() {
        let t = temp_db();
        let mut images = Vec::new();
        for i in 0..5 {
            let id = made(
                &t.db,
                serde_json::json!({ "category": "image", "prompt": "fox" }),
            );
            set_created(&t.db, &id, 100 - i);
            images.push(id);
            // Newer rows of another tab between them never use up an image page.
            let clip = made(
                &t.db,
                serde_json::json!({ "category": "video", "prompt": "fox" }),
            );
            set_created(&t.db, &clip, 200 - i);
        }
        let song =
            t.db.add_gallery_item(None, "gallery/a.MP3", None, "{}")
                .unwrap();
        assert_eq!(song.category, MediaCategory::Audio, "read back on insert");

        let tab = |category| GalleryFilter {
            category: Some(category),
            ..GalleryFilter::default()
        };
        let mut got = Vec::new();
        let mut before = None;
        loop {
            let (items, next) =
                t.db.list_gallery_page(before, 2, &tab(MediaCategory::Image))
                    .unwrap();
            assert!(items.iter().all(|i| i.category == MediaCategory::Image));
            got.extend(ids_of(items));
            match next {
                Some(c) => before = Some(c),
                None => break,
            }
        }
        assert_eq!(got, images);

        assert_eq!(t.db.count_gallery(&tab(MediaCategory::Image)).unwrap(), 5);
        assert_eq!(t.db.count_gallery(&tab(MediaCategory::Video)).unwrap(), 5);
        assert_eq!(t.db.count_gallery(&tab(MediaCategory::Audio)).unwrap(), 1);
        assert_eq!(t.db.count_gallery(&GalleryFilter::default()).unwrap(), 11);
        // The count follows every other filter too, and never the page cursor.
        let narrowed = GalleryFilter {
            query: Some("fox".into()),
            since: Some(98),
            ..tab(MediaCategory::Image)
        };
        assert_eq!(t.db.count_gallery(&narrowed).unwrap(), 3);
        t.db.set_gallery_favorite(&images[..2], true).unwrap();
        let favourites = GalleryFilter {
            favorites_only: true,
            ..tab(MediaCategory::Image)
        };
        assert_eq!(t.db.count_gallery(&favourites).unwrap(), 2);
        assert_eq!(
            t.db.get_gallery_item(&song.id).unwrap().unwrap().category,
            MediaCategory::Audio
        );
    }

    #[test]
    fn found_files_are_added_once_and_dated_by_their_file() {
        let t = temp_db();
        let root = t.dir.to_string_lossy().into_owned();
        let listed_path = format!("{root}/gallery/2026-01-01/listed.png");
        t.db.add_gallery_item(None, &listed_path, None, "{}")
            .unwrap();
        let file = |name: &str, meta: &str, at: i64| FoundGalleryFile {
            path: format!("{root}/gallery/2026-01-01/{name}"),
            thumbnail_path: Some(format!("{root}/previews/2026-01-01/{name}.thumb.jpg")),
            metadata_json: meta.into(),
            created_at: at,
        };
        let back = file(
            "back.png",
            r#"{"prompt":"a fox","blueprintId":"flux","category":"image"}"#,
            50,
        );
        let clip = file("clip.mp4", "{}", 40);

        let added =
            t.db.add_found_gallery_items(&[
                back.clone(),
                file("listed.png", "{}", 1),
                clip.clone(),
                back.clone(),
            ])
            .unwrap();
        assert_eq!(added.len(), 2, "a listed file and a repeat are skipped");
        assert_eq!(added[0].path, back.path);
        assert_eq!(added[0].created_at, 50);
        assert_eq!(added[0].job_id, None);
        assert_eq!(added[1].category, MediaCategory::Video);

        let row = t.db.get_gallery_item(&added[0].id).unwrap().unwrap();
        assert_eq!(row.metadata_json, back.metadata_json);
        let slashes = |p: Option<String>| p.map(|p| p.replace('\\', "/"));
        assert_eq!(
            slashes(row.thumbnail_path),
            slashes(back.thumbnail_path.clone())
        );
        assert_eq!(search(&t.db, "fox"), vec![added[0].id.clone()]);
        assert_eq!(
            matching(
                &t.db,
                GalleryFilter {
                    blueprint_id: Some("flux".into()),
                    ..GalleryFilter::default()
                }
            ),
            vec![added[0].id.clone()]
        );

        // Scanning again finds them listed, under any spelling of the library folder.
        let listed = t.db.listed_gallery_files().unwrap();
        assert!(listed.contains(&back.path));
        assert!(listed.contains(&back.path.replace('/', "\\")));
        assert!(listed.contains(&listed_path));
        assert!(!listed.contains(&format!("{root}/gallery/new.png")));

        // A row left naming the library's old folder still counts for its file here.
        t.db.add_gallery_item(
            None,
            "D:/old-library/gallery/2026-01-01/moved.png",
            None,
            "{}",
        )
        .unwrap();
        let listed = t.db.listed_gallery_files().unwrap();
        assert!(listed.contains(&format!("{root}/gallery/2026-01-01/moved.png")));
        assert!(!listed.contains(&format!("{root}/gallery/moved.png")));
        assert!(t
            .db
            .add_found_gallery_items(&[back, clip])
            .unwrap()
            .is_empty());
    }

    /// `EXPLAIN QUERY PLAN` detail lines for one gallery page query.
    fn plan(db: &Db, before: Option<PageCursor>, filter: &GalleryFilter) -> Vec<String> {
        let (sql, args) = gallery_page_query(before, 200, filter);
        let mut stmt = db
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        stmt.query_map(params_from_iter(args), |row| row.get::<_, String>(3))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    /// `EXPLAIN QUERY PLAN` detail lines for [`Db::count_gallery`] under `filter`.
    fn count_plan(db: &Db, filter: &GalleryFilter) -> Vec<String> {
        let (filter_sql, args) = gallery_where(None, filter);
        let mut stmt = db
            .conn
            .prepare(&format!(
                "EXPLAIN QUERY PLAN SELECT count(*) FROM gallery_items {filter_sql}"
            ))
            .unwrap();
        stmt.query_map(params_from_iter(args), |row| row.get::<_, String>(3))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    #[test]
    fn every_filter_is_answered_from_an_index() {
        let t = temp_db();
        let cursor = Some(PageCursor { at: 10, seq: 3 });
        let cases = [
            GalleryFilter::default(),
            GalleryFilter {
                query: Some("red car".into()),
                ..GalleryFilter::default()
            },
            GalleryFilter {
                blueprint_id: Some("flux".into()),
                ..GalleryFilter::default()
            },
            GalleryFilter {
                favorites_only: true,
                ..GalleryFilter::default()
            },
            GalleryFilter {
                since: Some(1),
                until: Some(2),
                ..GalleryFilter::default()
            },
            GalleryFilter {
                chat: Some(GalleryChatFilter::Only),
                ..GalleryFilter::default()
            },
            GalleryFilter {
                chat: Some(GalleryChatFilter::Hide),
                ..GalleryFilter::default()
            },
            GalleryFilter {
                chat: Some(GalleryChatFilter::Only),
                favorites_only: true,
                ..GalleryFilter::default()
            },
            GalleryFilter {
                chat: Some(GalleryChatFilter::Hide),
                favorites_only: true,
                ..GalleryFilter::default()
            },
        ];
        // The rail always asks for one tab, so every filter is also checked with one.
        let per_tab = cases.iter().map(|f| GalleryFilter {
            category: Some(MediaCategory::Video),
            ..f.clone()
        });
        let cases: Vec<GalleryFilter> = cases.iter().cloned().chain(per_tab).collect();
        for filter in &cases {
            for before in [None, cursor] {
                let lines = plan(&t.db, before, filter);
                let scans: Vec<_> = lines
                    .iter()
                    .filter(|l| l.starts_with("SCAN gallery_items") && !l.contains("INDEX"))
                    .collect();
                assert!(scans.is_empty(), "{filter:?}: full table scan in {lines:?}");
                // A text search looks its matches up by rowid and sorts just those,
                // which is the cheap way round; every other filter reads in order.
                if filter.query.is_none() {
                    assert!(
                        !lines.iter().any(|l| l.contains("TEMP B-TREE")),
                        "{filter:?}: sorts outside an index in {lines:?}"
                    );
                }
            }
            if filter.category.is_some() {
                let lines = count_plan(&t.db, filter);
                assert!(
                    !lines
                        .iter()
                        .any(|l| l.starts_with("SCAN gallery_items") && !l.contains("INDEX")),
                    "{filter:?}: the count scans the table in {lines:?}"
                );
            }
        }
        let tab = plan(
            &t.db,
            None,
            &GalleryFilter {
                category: Some(MediaCategory::Audio),
                ..GalleryFilter::default()
            },
        );
        assert!(
            tab.iter().any(|l| l.contains("gallery_items_category_idx")),
            "{tab:?}"
        );
        let fav = plan(
            &t.db,
            None,
            &GalleryFilter {
                favorites_only: true,
                ..GalleryFilter::default()
            },
        );
        assert!(
            fav.iter().any(|l| l.contains("gallery_items_favorite_idx")),
            "{fav:?}"
        );
        let from_chat = plan(&t.db, None, &chat_filter(GalleryChatFilter::Only));
        assert!(
            from_chat
                .iter()
                .any(|l| l.contains("gallery_items_chat_idx")),
            "{from_chat:?}"
        );
        let bp = plan(
            &t.db,
            None,
            &GalleryFilter {
                blueprint_id: Some("flux".into()),
                ..GalleryFilter::default()
            },
        );
        assert!(
            bp.iter().any(|l| l.contains("gallery_items_blueprint_idx")),
            "{bp:?}"
        );
        let text = plan(
            &t.db,
            None,
            &GalleryFilter {
                query: Some("red".into()),
                ..GalleryFilter::default()
            },
        );
        assert!(
            text.iter().any(|l| l.contains("gallery_search")),
            "{text:?}"
        );
    }

    #[test]
    fn prompt_match_quotes_every_word() {
        assert_eq!(prompt_match("red car").as_deref(), Some(r#""red"* "car"*"#));
        assert_eq!(
            prompt_match(r#"say "hi""#).as_deref(),
            Some(r#""say"* """hi"""*"#)
        );
        assert_eq!(prompt_match(" \t"), None);
        assert_eq!(prompt_match("!! --"), None);
    }

    #[test]
    fn gallery_blueprints_lists_each_once_with_its_newest_name() {
        let t = temp_db();
        let old = made(
            &t.db,
            serde_json::json!({ "blueprintId": "flux", "blueprintName": "Flux (old)", "category": "image" }),
        );
        let new = made(
            &t.db,
            serde_json::json!({ "blueprintId": "flux", "blueprintName": "Flux", "category": "image" }),
        );
        made(
            &t.db,
            // Read through the column, so any spelling of a category counts.
            serde_json::json!({ "blueprintId": "wan", "blueprintName": "Animate", "category": "Video" }),
        );
        made(&t.db, serde_json::json!({ "blueprintId": "nameless" }));
        made(&t.db, serde_json::json!({ "prompt": "no blueprint" }));
        set_created(&t.db, &old, 10);
        set_created(&t.db, &new, 20);

        let got = t.db.list_gallery_blueprints().unwrap();
        assert_eq!(
            got,
            vec![
                GalleryBlueprint {
                    id: "wan".into(),
                    name: "Animate".into(),
                    category: MediaCategory::Video,
                    count: 1,
                },
                GalleryBlueprint {
                    id: "flux".into(),
                    name: "Flux".into(),
                    category: MediaCategory::Image,
                    count: 2,
                },
                GalleryBlueprint {
                    id: "nameless".into(),
                    name: "nameless".into(),
                    category: MediaCategory::Image,
                    count: 1,
                },
            ]
        );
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

    #[test]
    fn gallery_numbers_are_never_handed_out_twice() {
        let t = temp_db();
        let day = "2026-12-04";
        assert_eq!(t.db.next_gallery_number(day, "krea2-turbo", 1).unwrap(), 1);
        assert_eq!(t.db.next_gallery_number(day, "krea2-turbo", 1).unwrap(), 2);
        // The highest file on disk is 1 again (2 was deleted): 2 is not handed out again.
        assert_eq!(t.db.next_gallery_number(day, "krea2-turbo", 2).unwrap(), 3);
        // Files already on disk past the counter (an older library) are skipped.
        assert_eq!(
            t.db.next_gallery_number(day, "krea2-turbo", 40).unwrap(),
            40
        );
        // Each prefix and each day folder counts on its own.
        assert_eq!(t.db.next_gallery_number(day, "flux", 1).unwrap(), 1);
        assert_eq!(
            t.db.next_gallery_number("2026-12-05", "krea2-turbo", 1)
                .unwrap(),
            1
        );
    }

    #[test]
    fn gallery_numbers_survive_a_restart() {
        let mut t = temp_db();
        assert_eq!(t.db.next_gallery_number("d", "img", 1).unwrap(), 1);
        assert_eq!(t.db.next_gallery_number("d", "img", 1).unwrap(), 2);
        t.db.close_disk().unwrap();
        t.db = Db::open(&t.dir).unwrap();
        assert_eq!(t.db.next_gallery_number("d", "img", 1).unwrap(), 3);
    }

    #[test]
    fn writing_a_thumbnail_again_bumps_its_rev() {
        let t = temp_db();
        let id = image(&t.db, None, "a");
        assert_eq!(
            t.db.get_gallery_item(&id).unwrap().unwrap().thumbnail_rev,
            0
        );
        let thumb = t.dir.join("previews").join("a.thumb.jpg");
        let thumb = thumb.to_string_lossy();
        let row = t.db.set_gallery_thumbnail(&id, &thumb).unwrap().unwrap();
        assert_eq!(row.thumbnail_rev, 1);
        assert_eq!(row.thumbnail_path.as_deref(), Some(&*thumb));
        // The same path written again is a new file: a new rev.
        let row = t.db.set_gallery_thumbnail(&id, &thumb).unwrap().unwrap();
        assert_eq!(row.thumbnail_rev, 2);
        assert!(t
            .db
            .set_gallery_thumbnail("gone", "x.jpg")
            .unwrap()
            .is_none());
    }
}
