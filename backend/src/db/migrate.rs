//! Schema upgrades. Each step (its DDL plus the `user_version` bump) commits as one
//! transaction, so a crash mid-upgrade leaves the DB at the previous version and the
//! next launch simply re-runs that step.

use super::data_path::DataRoot;
use super::downloads::STEP_PATH_FIELDS;
use super::jobs::JOB_PATH_FIELDS;
use super::settings::setting_path_fields;
use super::Db;
use rusqlite::{params, Connection};

/// One schema upgrade.
#[derive(Clone, Copy)]
enum Step<'a> {
    /// SQL run as one batch.
    Sql(&'a str),
    /// Rust code, for a step that needs the library folder the DB lives in.
    Code(fn(&Connection, &DataRoot) -> Result<(), String>),
}

/// `user_version` 1: settings, jobs and gallery.
const V1: &str = r#"
    CREATE TABLE settings (
      key TEXT PRIMARY KEY NOT NULL,
      value TEXT NOT NULL
    );

    CREATE TABLE jobs (
      id TEXT PRIMARY KEY NOT NULL,
      status TEXT NOT NULL,
      kind TEXT NOT NULL DEFAULT 'generate',
      params_json TEXT NOT NULL DEFAULT '{}',
      error TEXT,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL
    );

    CREATE TABLE gallery_items (
      id TEXT PRIMARY KEY NOT NULL,
      job_id TEXT,
      path TEXT NOT NULL,
      thumbnail_path TEXT,
      metadata_json TEXT NOT NULL DEFAULT '{}',
      created_at INTEGER NOT NULL,
      FOREIGN KEY (job_id) REFERENCES jobs(id)
    );

    INSERT INTO settings (key, value) VALUES
      ('catalog_repo', 'https://github.com/Jamie-Fairweather/open-gen-studio'),
      ('gpu_preference', 'auto');
"#;

/// `user_version` 2: runtime installs.
const V2: &str = r#"
    CREATE TABLE runtime_installs (
      id TEXT PRIMARY KEY NOT NULL,
      engine TEXT NOT NULL,
      version TEXT NOT NULL,
      install_path TEXT NOT NULL,
      port INTEGER,
      status TEXT NOT NULL,
      error TEXT,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL
    );
"#;

/// `user_version` 3: download queue.
const V3: &str = r#"
    CREATE TABLE download_jobs (
      id TEXT PRIMARY KEY NOT NULL,
      job_key TEXT NOT NULL UNIQUE,
      title TEXT NOT NULL,
      kind TEXT NOT NULL,
      status TEXT NOT NULL,
      error TEXT,
      sort_order INTEGER NOT NULL DEFAULT 0,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL,
      started_at INTEGER,
      finished_at INTEGER
    );

    CREATE TABLE download_steps (
      id TEXT PRIMARY KEY NOT NULL,
      job_id TEXT NOT NULL,
      idx INTEGER NOT NULL,
      step_kind TEXT NOT NULL,
      label TEXT NOT NULL,
      spec_json TEXT NOT NULL DEFAULT '{}',
      status TEXT NOT NULL,
      bytes_done INTEGER NOT NULL DEFAULT 0,
      bytes_total INTEGER,
      error TEXT,
      updated_at INTEGER NOT NULL,
      FOREIGN KEY (job_id) REFERENCES download_jobs(id) ON DELETE CASCADE
    );

    CREATE INDEX download_jobs_status_idx ON download_jobs(status, sort_order);
    CREATE INDEX download_steps_job_idx ON download_steps(job_id, idx);
"#;

/// `user_version` 4: studio queue order.
const V4: &str = r#"
    ALTER TABLE jobs ADD COLUMN queue_order INTEGER NOT NULL DEFAULT 0;
"#;

/// `user_version` 5: split install state from process state. Before v5 only a failed
/// *start* wrote status 'error' (install failures lived on the download job), so it
/// becomes a start error on an installed runtime, not a broken install.
const V5: &str = r#"
    ALTER TABLE runtime_installs
      ADD COLUMN install_state TEXT NOT NULL DEFAULT 'installed';
    ALTER TABLE runtime_installs ADD COLUMN last_start_error TEXT;
    UPDATE runtime_installs SET install_state = 'installing'
      WHERE status = 'installing';
    UPDATE runtime_installs SET last_start_error = error, error = NULL
      WHERE status = 'error';
    UPDATE runtime_installs SET status = 'stopped'
      WHERE status NOT IN ('starting', 'running');
"#;

/// `user_version` 6: indexes for the paged gallery and History lists, and for loading
/// one page's gallery rows by job. Both lists page newest first, ties broken by `rowid`;
/// an ascending index read backwards gives exactly that order (an index ends in `rowid`).
const V6: &str = r#"
    CREATE INDEX gallery_items_created_idx ON gallery_items(created_at);
    CREATE INDEX gallery_items_job_idx ON gallery_items(job_id);
    CREATE INDEX jobs_updated_idx ON jobs(updated_at);
"#;

/// `user_version` 7: the install ledger. A row is written only after a download passed its
/// checks and was renamed into place, keyed by the file's path under the models folder.
/// Files installed before this table existed are back-filled once on the next launch
/// (`model_assets::backfill_once`), which this step schedules with the `pending` marker
/// (key `model_assets::BACKFILL_SETTING`).
const V7: &str = r#"
    CREATE TABLE model_assets (
      rel_path TEXT PRIMARY KEY NOT NULL,
      url TEXT NOT NULL,
      size INTEGER NOT NULL,
      sha256 TEXT,
      completed_at INTEGER NOT NULL
    );

    INSERT INTO settings (key, value) VALUES ('model_assets_backfill', 'pending')
      ON CONFLICT(key) DO UPDATE SET value = excluded.value;
"#;

/// `user_version` 8: each download job keeps the typed `DownloadSpec` it installs, so
/// nothing reads a job's identity back out of its `job_key` text. Existing jobs get theirs
/// from the key they were written with (`blueprint:{id}`, `lora:{id}:{arch}` where the id
/// may hold colons, `upscale:{id}`, `prompt-tools:{model}`, `runtime:{engine}`); a job whose
/// key doesn't match its kind (no build wrote one) is dropped with its steps.
const V8: &str = r#"
    ALTER TABLE download_jobs ADD COLUMN spec_json TEXT NOT NULL DEFAULT '';

    UPDATE download_jobs
      SET spec_json = json_object('kind', 'blueprint', 'id', substr(job_key, 11))
      WHERE kind = 'blueprint' AND job_key LIKE 'blueprint:_%';
    UPDATE download_jobs
      SET spec_json = json_object('kind', 'upscale', 'id', substr(job_key, 9))
      WHERE kind = 'upscale' AND job_key LIKE 'upscale:_%';
    UPDATE download_jobs
      SET spec_json = json_object('kind', 'runtime', 'engine', substr(job_key, 9))
      WHERE kind = 'runtime' AND job_key LIKE 'runtime:_%';
    UPDATE download_jobs
      SET spec_json = json_object('kind', 'promptTools', 'provider', 'qwenvl')
      WHERE kind = 'promptTools' AND job_key LIKE 'prompt-tools:_%';
    -- rtrim(key, <every character but ':'>) keeps the key up to its last colon.
    UPDATE download_jobs
      SET spec_json = json_object(
        'kind', 'lora',
        'id', substr(job_key, 6,
          length(rtrim(job_key, replace(job_key, ':', ''))) - 6),
        'arch', substr(job_key,
          length(rtrim(job_key, replace(job_key, ':', ''))) + 1))
      WHERE kind = 'lora' AND job_key LIKE 'lora:_%:_%'
        -- Only an arch `RecipeArch` reads back: one bad spec would fail the whole queue.
        AND substr(job_key, length(rtrim(job_key, replace(job_key, ':', ''))) + 1) IN (
          'z-image', 'krea2', 'flux', 'flux2', 'ideogram4', 'sdxl', 'sd15', 'pony',
          'qwen-image', 'illustrious', 'sd3.5', 'chroma');

    DELETE FROM download_steps
      WHERE job_id IN (SELECT id FROM download_jobs WHERE spec_json = '');
    DELETE FROM download_jobs WHERE spec_json = '';
"#;

/// `user_version` 9: gallery search, favourites and filters, each answered from an index.
///
/// - `favorite`: starred by the user; a partial index keeps "favourites only" ordered.
/// - `blueprint_id` / `prompt`: read out of `metadata_json` by generated columns, so they
///   can never drift from the JSON (`prompt` falls back to `values.prompt`, as the screens
///   read it). Rows whose JSON is broken get no Blueprint and an empty prompt.
/// - `gallery_search`: an FTS5 index over `prompt`, keyed by the gallery row's `rowid`
///   (nothing renumbers rowids: the app never runs `VACUUM`). The triggers keep it in step
///   with every insert, delete and metadata rewrite; `rebuild` indexes the rows already there.
const V9: &str = r#"
    ALTER TABLE gallery_items ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE gallery_items ADD COLUMN blueprint_id TEXT GENERATED ALWAYS AS (
      CASE WHEN json_valid(metadata_json) THEN
        CASE json_type(metadata_json, '$.blueprintId')
          WHEN 'text' THEN nullif(json_extract(metadata_json, '$.blueprintId'), '')
        END
      END
    ) VIRTUAL;
    ALTER TABLE gallery_items ADD COLUMN prompt TEXT GENERATED ALWAYS AS (
      CASE WHEN json_valid(metadata_json) THEN coalesce(
        CASE json_type(metadata_json, '$.prompt')
          WHEN 'text' THEN json_extract(metadata_json, '$.prompt')
        END,
        CASE json_type(metadata_json, '$.values.prompt')
          WHEN 'text' THEN json_extract(metadata_json, '$.values.prompt')
        END,
        '')
      ELSE '' END
    ) VIRTUAL;

    CREATE INDEX gallery_items_blueprint_idx ON gallery_items(blueprint_id, created_at);
    CREATE INDEX gallery_items_favorite_idx ON gallery_items(created_at) WHERE favorite = 1;

    CREATE VIRTUAL TABLE gallery_search USING fts5(
      prompt,
      content = 'gallery_items',
      content_rowid = 'rowid',
      tokenize = 'unicode61 remove_diacritics 2'
    );
    INSERT INTO gallery_search (gallery_search) VALUES ('rebuild');

    CREATE TRIGGER gallery_search_insert AFTER INSERT ON gallery_items BEGIN
      INSERT INTO gallery_search (rowid, prompt) VALUES (new.rowid, new.prompt);
    END;
    CREATE TRIGGER gallery_search_delete AFTER DELETE ON gallery_items BEGIN
      INSERT INTO gallery_search (gallery_search, rowid, prompt)
        VALUES ('delete', old.rowid, old.prompt);
    END;
    CREATE TRIGGER gallery_search_update AFTER UPDATE OF metadata_json ON gallery_items BEGIN
      INSERT INTO gallery_search (gallery_search, rowid, prompt)
        VALUES ('delete', old.rowid, old.prompt);
      INSERT INTO gallery_search (rowid, prompt) VALUES (new.rowid, new.prompt);
    END;
"#;

/// `user_version` 10: drop the two rows V1 seeded that nothing ever read (`catalog_repo`,
/// `gpu_preference`). `set_setting` can't write them back: it takes only `SettingKey`s.
const V10: &str = r#"
    DELETE FROM settings WHERE key IN ('catalog_repo', 'gpu_preference');
"#;

/// `user_version` 11: the prompt library (`db::prompts`). One row per prompt and negative
/// pair: `used_at` is set while it is on the recent list, `saved_at` while it is saved. The
/// recent list starts with the prompts already in History and the gallery, newest first,
/// capped like the live list (`prompts::PROMPT_HISTORY_MAX`).
const V11: &str = r#"
    CREATE TABLE prompts (
      id TEXT PRIMARY KEY NOT NULL,
      prompt TEXT NOT NULL,
      negative TEXT NOT NULL DEFAULT '',
      used_at INTEGER,
      saved_at INTEGER,
      UNIQUE (prompt, negative)
    );
    CREATE INDEX prompts_used_idx ON prompts(used_at) WHERE used_at IS NOT NULL;
    CREATE INDEX prompts_saved_idx ON prompts(saved_at) WHERE saved_at IS NOT NULL;

    INSERT INTO prompts (id, prompt, negative, used_at)
      SELECT lower(hex(randomblob(16))), prompt, negative, max(at) FROM (
        SELECT
          trim(json_extract(params_json, '$.values.prompt')) AS prompt,
          CASE json_type(params_json, '$.values.negative')
            WHEN 'text' THEN trim(json_extract(params_json, '$.values.negative'))
            ELSE ''
          END AS negative,
          updated_at AS at
        FROM jobs
        WHERE kind = 'generate' AND json_valid(params_json)
          AND json_type(params_json, '$.values.prompt') = 'text'
        UNION ALL
        SELECT
          trim(prompt),
          CASE json_type(metadata_json, '$.values.negative')
            WHEN 'text' THEN trim(json_extract(metadata_json, '$.values.negative'))
            ELSE ''
          END,
          created_at
        FROM gallery_items
        WHERE json_valid(metadata_json)
      )
      WHERE prompt != ''
      GROUP BY prompt, negative
      ORDER BY max(at) DESC
      LIMIT 200;
"#;

/// `user_version` 12: store the paths inside the library relative to it ([`DataRoot`]).
/// Rows written before held full paths, so moving the library meant rewriting every one of
/// them; now the same rows resolve under whichever folder the library is opened from. Paths
/// outside the library stay whole.
///
/// It reads the same field lists the live code stores through, so a path field added later
/// that older rows already held in full needs a step of its own.
fn v12(conn: &Connection, root: &DataRoot) -> Result<(), String> {
    store_column(conn, "gallery_items", "path", |p| root.store(p))?;
    store_column(conn, "gallery_items", "thumbnail_path", |p| root.store(p))?;
    store_column(conn, "runtime_installs", "install_path", |p| root.store(p))?;
    store_column(conn, "jobs", "params_json", |json| {
        root.store_json(json, JOB_PATH_FIELDS)
    })?;
    store_column(conn, "download_steps", "spec_json", |json| {
        root.store_json(json, STEP_PATH_FIELDS)
    })?;
    let rows: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare("SELECT key, value FROM settings")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
    };
    for (key, value) in rows {
        let stored = root.store_json(&value, setting_path_fields(&key));
        if stored != value {
            conn.execute(
                "UPDATE settings SET value = ?1 WHERE key = ?2",
                params![stored, key],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// `user_version` 13: each gallery row's studio tab, so the gallery pages and counts one tab
/// at a time from an index ([`crate::media::MediaCategory`]).
///
/// `category` is a generated column, so it can never drift from the row: the category the
/// metadata names (`image`, `video` or `audio`, any case), else the one the file's type
/// implies, else `image`. Every screen reads it from here instead of working it out again.
const V13: &str = r#"
    ALTER TABLE gallery_items ADD COLUMN category TEXT GENERATED ALWAYS AS (
      coalesce(
        CASE WHEN json_valid(metadata_json) THEN
          CASE json_type(metadata_json, '$.category') WHEN 'text' THEN
            CASE lower(json_extract(metadata_json, '$.category'))
              WHEN 'image' THEN 'image'
              WHEN 'video' THEN 'video'
              WHEN 'audio' THEN 'audio'
            END
          END
        END,
        CASE
          WHEN path LIKE '%.mp4' OR path LIKE '%.webm' OR path LIKE '%.mov'
            OR path LIKE '%.mkv' THEN 'video'
          WHEN path LIKE '%.mp3' OR path LIKE '%.wav' OR path LIKE '%.flac'
            OR path LIKE '%.ogg' OR path LIKE '%.m4a' OR path LIKE '%.aac' THEN 'audio'
          ELSE 'image'
        END)
    ) VIRTUAL;

    CREATE INDEX gallery_items_category_idx ON gallery_items(category, created_at);
"#;

/// `user_version` 14: Prompt Tools has one spelling in stored kinds, `prompt-tools`, as its
/// events, job keys and folders already had. GPU jobs said `prompt-tool` and download jobs
/// `promptTools`; `JobKind` and `DownloadKind` now read only the new text.
const V14: &str = r#"
    UPDATE jobs SET kind = 'prompt-tools' WHERE kind = 'prompt-tool';
    UPDATE download_jobs SET kind = 'prompt-tools' WHERE kind = 'promptTools';
    UPDATE download_jobs
      SET spec_json = json_set(spec_json, '$.kind', 'prompt-tools')
      WHERE json_valid(spec_json) AND json_extract(spec_json, '$.kind') = 'promptTools';
"#;

/// `user_version` 15: the first-run wizard's saved place moves from `ui_onboarding_v1` to
/// `ui_first_run_v1` (`SettingKey::FirstRunState`), so the app says first-run, never
/// onboarding. The value is unchanged.
const V15: &str = r#"
    UPDATE settings SET key = 'ui_first_run_v1'
      WHERE key = 'ui_onboarding_v1'
        AND NOT EXISTS (SELECT 1 FROM settings WHERE key = 'ui_first_run_v1');
    DELETE FROM settings WHERE key = 'ui_onboarding_v1';
"#;

/// `user_version` 16: gallery file names are never handed out twice. `gallery_name_counters`
/// keeps the highest `{prefix}_{NNNNN}_` number given out in each day folder, so deleting the
/// newest image can't free its name for the next one (the webview would show the deleted
/// picture from its cache). `thumbnail_rev` goes up each time a row's thumbnail file is
/// written again, so the screens load the new file rather than a cached one.
const V16: &str = r#"
    CREATE TABLE gallery_name_counters (
      folder TEXT NOT NULL,
      prefix TEXT NOT NULL,
      last INTEGER NOT NULL,
      PRIMARY KEY (folder, prefix)
    ) WITHOUT ROWID;

    ALTER TABLE gallery_items ADD COLUMN thumbnail_rev INTEGER NOT NULL DEFAULT 0;
"#;

/// `user_version` 17: Prompt Tools runs Qwen3.5 on ComfyUI's built-in node, so an unfinished
/// install of the old Qwen3-VL model (its custom node, pip step and weights, under the one
/// key older builds used) can never finish: it would fail on a node pin and a pip step that
/// are gone. It is cancelled, and stays in Downloads' history like any cancelled job.
const V17: &str = r#"
    UPDATE download_jobs SET status = 'cancelled'
      WHERE job_key = 'prompt-tools:qwen3-vl-8b'
        AND status IN ('queued', 'running', 'paused');
"#;

/// `user_version` 18: Chat mode's threads (`db::chat`), and two gallery columns it reads.
///
/// - `chat_threads` / `chat_messages`: messages form a tree through `parent_id` (siblings
///   are branches); `head_message_id` is the tip of the branch on screen. It points forward
///   at `chat_messages`, which SQLite accepts: a foreign key's table is only looked up when
///   a row is written. `parent_id` has no cascade on purpose, so deleting a branch is one
///   statement (`Db::delete_chat_subtree`) and never a chain of nested cascades, which a long
///   thread would run past SQLite's trigger-depth limit with.
/// - `chat_turn_jobs`: every Job one turn queued, so Stop can find them all.
/// - `chat_message_assets`: the pictures a message shows or made. `path` is for files outside
///   the gallery (stored through `DataRoot`, like every other path).
/// - Every link to `jobs` and `gallery_items` is `ON DELETE SET NULL` (foreign keys are on),
///   so deleting from History or the gallery never fails on a chat row.
/// - `gallery_items.source_id` (the picture an Edit, Vary, upscale … started from) and
///   `chat_thread_id` (the thread a chat picture belongs to) are generated from the metadata,
///   like `blueprint_id` (V9), so they can never drift from the JSON. The partial index on
///   `chat_thread_id` keeps the gallery's "From chat" filter ordered, like favourites.
/// - The small indexes on `head_message_id` and unfinished messages keep a message delete
///   and the startup sweep of interrupted turns off a full scan.
const V18: &str = r#"
    CREATE TABLE chat_threads (
      id TEXT PRIMARY KEY NOT NULL,
      title TEXT NOT NULL DEFAULT '',
      head_message_id TEXT REFERENCES chat_messages(id) ON DELETE SET NULL,
      settings_json TEXT NOT NULL DEFAULT '{}',
      archived INTEGER NOT NULL DEFAULT 0,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL
    );
    CREATE INDEX chat_threads_updated_idx ON chat_threads(updated_at);
    CREATE INDEX chat_threads_head_idx ON chat_threads(head_message_id)
      WHERE head_message_id IS NOT NULL;

    CREATE TABLE chat_messages (
      id TEXT PRIMARY KEY NOT NULL,
      thread_id TEXT NOT NULL REFERENCES chat_threads(id) ON DELETE CASCADE,
      parent_id TEXT REFERENCES chat_messages(id),
      role TEXT NOT NULL,
      status TEXT NOT NULL DEFAULT 'done',
      content TEXT NOT NULL DEFAULT '',
      parts_json TEXT NOT NULL DEFAULT '[]',
      error TEXT,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL
    );
    CREATE INDEX chat_messages_thread_idx ON chat_messages(thread_id, created_at);
    CREATE INDEX chat_messages_parent_idx ON chat_messages(parent_id, created_at);
    CREATE INDEX chat_messages_unfinished_idx ON chat_messages(created_at)
      WHERE status IN ('pending', 'running');

    CREATE TABLE chat_turn_jobs (
      message_id TEXT NOT NULL REFERENCES chat_messages(id) ON DELETE CASCADE,
      step INTEGER NOT NULL,
      job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
      PRIMARY KEY (message_id, step)
    ) WITHOUT ROWID;
    CREATE INDEX chat_turn_jobs_job_idx ON chat_turn_jobs(job_id) WHERE job_id IS NOT NULL;

    CREATE TABLE chat_message_assets (
      message_id TEXT NOT NULL REFERENCES chat_messages(id) ON DELETE CASCADE,
      idx INTEGER NOT NULL,
      role TEXT NOT NULL,
      gallery_item_id TEXT REFERENCES gallery_items(id) ON DELETE SET NULL,
      path TEXT,
      meta_json TEXT NOT NULL DEFAULT '{}',
      PRIMARY KEY (message_id, idx)
    ) WITHOUT ROWID;
    CREATE INDEX chat_message_assets_gallery_idx ON chat_message_assets(gallery_item_id)
      WHERE gallery_item_id IS NOT NULL;

    ALTER TABLE gallery_items ADD COLUMN source_id TEXT GENERATED ALWAYS AS (
      CASE WHEN json_valid(metadata_json) THEN
        CASE json_type(metadata_json, '$.sourceId')
          WHEN 'text' THEN nullif(json_extract(metadata_json, '$.sourceId'), '')
        END
      END
    ) VIRTUAL;
    CREATE INDEX gallery_items_source_idx ON gallery_items(source_id) WHERE source_id IS NOT NULL;

    ALTER TABLE gallery_items ADD COLUMN chat_thread_id TEXT GENERATED ALWAYS AS (
      CASE WHEN json_valid(metadata_json) THEN
        CASE json_type(metadata_json, '$.chat.threadId')
          WHEN 'text' THEN nullif(json_extract(metadata_json, '$.chat.threadId'), '')
        END
      END
    ) VIRTUAL;
    CREATE INDEX gallery_items_chat_idx ON gallery_items(created_at)
      WHERE chat_thread_id IS NOT NULL;
"#;

/// Pass every non-null `table.column` text through `store`, writing back the ones it
/// changes.
fn store_column(
    conn: &Connection,
    table: &str,
    column: &str,
    store: impl Fn(&str) -> String,
) -> Result<(), String> {
    let rows: Vec<(i64, String)> = {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT rowid, {column} FROM {table} WHERE {column} IS NOT NULL"
            ))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
    };
    let sql = format!("UPDATE {table} SET {column} = ?1 WHERE rowid = ?2");
    for (rowid, value) in rows {
        let stored = store(&value);
        if stored != value {
            conn.execute(&sql, params![stored, rowid])
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Every schema step in order: entry `i` upgrades `user_version` `i` to `i + 1`.
/// Append new steps; never edit or reorder shipped ones.
const MIGRATIONS: &[Step<'static>] = &[
    Step::Sql(V1),
    Step::Sql(V2),
    Step::Sql(V3),
    Step::Sql(V4),
    Step::Sql(V5),
    Step::Sql(V6),
    Step::Sql(V7),
    Step::Sql(V8),
    Step::Sql(V9),
    Step::Sql(V10),
    Step::Sql(V11),
    Step::Code(v12),
    Step::Sql(V13),
    Step::Sql(V14),
    Step::Sql(V15),
    Step::Sql(V16),
    Step::Sql(V17),
    Step::Sql(V18),
];

impl Db {
    pub(super) fn migrate(&self) -> Result<(), String> {
        run_migrations(&self.conn, MIGRATIONS, &self.root)
    }
}

fn user_version(conn: &Connection) -> Result<i64, String> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| e.to_string())
}

/// Bring `conn` up to `steps.len()`, one transaction per step. `root` is the library folder
/// the DB lives in.
///
/// Refuses (without touching the file) a DB whose `user_version` is past the last
/// step: it was written by a newer app, and older code could corrupt it.
fn run_migrations(conn: &Connection, steps: &[Step<'_>], root: &DataRoot) -> Result<(), String> {
    let latest = steps.len() as i64;
    let version = user_version(conn)?;
    if version > latest {
        return Err(newer_db_message(version, latest));
    }
    for (idx, step) in steps.iter().enumerate().skip(version.max(0) as usize) {
        let target = idx as i64 + 1;
        // Rolls back on drop, so a failed step leaves no half-made tables behind.
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        match step {
            Step::Sql(sql) => tx.execute_batch(sql).map_err(|e| e.to_string()),
            Step::Code(run) => run(&tx, root),
        }
        .map_err(|e| format!("Database upgrade to version {target} failed: {e}"))?;
        tx.pragma_update(None, "user_version", target)
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn newer_db_message(found: i64, latest: i64) -> String {
    format!(
        "This library was saved by a newer version of Open Gen Studio \
         (database version {found}; this version understands up to {latest}). \
         Update Open Gen Studio to open it, or pick a different library folder."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{DownloadKind, JobKind, SettingKey};
    use crate::download_manager::DownloadSpec;

    /// The library folder the test DBs pretend to live in.
    fn lib() -> DataRoot {
        super::super::data_path::tests::root_at(r"C:\Users\Me\Open Gen Studio")
    }

    fn table_exists(conn: &Connection, name: &str) -> bool {
        conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
            > 0
    }

    #[test]
    fn fresh_db_reaches_latest_version() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();
        assert_eq!(user_version(&conn).unwrap(), MIGRATIONS.len() as i64);
        assert!(table_exists(&conn, "runtime_installs"));
        // Running again is a no-op.
        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();
        assert_eq!(user_version(&conn).unwrap(), MIGRATIONS.len() as i64);
    }

    #[test]
    fn interrupted_step_rolls_back_and_reruns_cleanly() {
        let conn = Connection::open_in_memory().unwrap();
        // Step 2 creates a table, then dies part way through (like a crash mid-upgrade).
        let broken = [
            Step::Sql("CREATE TABLE a (id INTEGER);"),
            Step::Sql("CREATE TABLE b (id INTEGER); THIS IS NOT SQL;"),
        ];
        let err = run_migrations(&conn, &broken, &lib()).unwrap_err();
        assert!(err.contains("version 2"), "{err}");
        assert_eq!(user_version(&conn).unwrap(), 1);
        assert!(table_exists(&conn, "a"));
        assert!(
            !table_exists(&conn, "b"),
            "half-applied step must roll back"
        );

        // Next launch re-runs step 2 from scratch: no "table b already exists".
        let fixed = [
            Step::Sql("CREATE TABLE a (id INTEGER);"),
            Step::Sql("CREATE TABLE b (id INTEGER);"),
        ];
        run_migrations(&conn, &fixed, &lib()).unwrap();
        assert_eq!(user_version(&conn).unwrap(), 2);
        assert!(table_exists(&conn, "b"));
    }

    #[test]
    fn interrupted_real_step_reruns_on_next_open() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..4], &lib()).unwrap();
        // V5 with its last statement broken: the two ALTERs must not stick.
        let broken_v5 = format!("{V5}\nNOT SQL;");
        let mut steps: Vec<Step<'_>> = MIGRATIONS[..4].to_vec();
        steps.push(Step::Sql(&broken_v5));
        assert!(run_migrations(&conn, &steps, &lib()).is_err());
        assert_eq!(user_version(&conn).unwrap(), 4);

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();
        assert_eq!(user_version(&conn).unwrap(), MIGRATIONS.len() as i64);
        conn.execute_batch("SELECT install_state, last_start_error FROM runtime_installs")
            .unwrap();
    }

    fn backfill_marker(conn: &Connection) -> Option<String> {
        conn.query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [super::super::model_assets::BACKFILL_SETTING],
            |row| row.get(0),
        )
        .ok()
    }

    #[test]
    fn upgrade_to_v7_adds_the_ledger_and_schedules_the_backfill() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..6], &lib()).unwrap();
        assert!(!table_exists(&conn, "model_assets"));
        assert_eq!(backfill_marker(&conn), None);

        run_migrations(&conn, &MIGRATIONS[..7], &lib()).unwrap();
        assert_eq!(user_version(&conn).unwrap(), 7);
        assert!(table_exists(&conn, "model_assets"));
        assert_eq!(backfill_marker(&conn).as_deref(), Some("pending"));
        conn.execute_batch("SELECT rel_path, url, size, sha256, completed_at FROM model_assets")
            .unwrap();
    }

    #[test]
    fn upgrade_to_v8_keeps_a_lora_job_of_every_arch_readable() {
        use crate::download_manager::DownloadSpec;
        use crate::recipe::RecipeArch;
        // Every arch the app knew before V8: a queued job can't name one added since (FLUX 3).
        let archs_before_v8: Vec<RecipeArch> = [
            "z-image",
            "krea2",
            "flux",
            "flux2",
            "ideogram4",
            "sdxl",
            "sd15",
            "pony",
            "qwen-image",
            "illustrious",
            "sd3.5",
            "chroma",
        ]
        .into_iter()
        .map(|a| RecipeArch::parse(a).expect(a))
        .collect();
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..7], &lib()).unwrap();
        for arch in &archs_before_v8 {
            conn.execute(
                "INSERT INTO download_jobs (id, job_key, title, kind, status, created_at, updated_at)
                 VALUES (?1, ?2, 't', 'lora', 'queued', 0, 0)",
                [arch.as_str().to_string(), format!("lora:pack:{arch}")],
            )
            .unwrap();
        }

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();

        for arch in &archs_before_v8 {
            let spec: String = conn
                .query_row(
                    "SELECT spec_json FROM download_jobs WHERE id = ?1",
                    [arch.as_str()],
                    |row| row.get(0),
                )
                .unwrap_or_else(|e| panic!("{arch}: {e}"));
            assert_eq!(
                serde_json::from_str::<DownloadSpec>(&spec).unwrap(),
                DownloadSpec::Lora {
                    id: "pack".into(),
                    arch: *arch,
                },
            );
        }
    }

    #[test]
    fn upgrade_to_v8_gives_every_download_job_its_spec() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..7], &lib()).unwrap();
        let jobs = [
            ("b", "blueprint:official@krea2", "blueprint"),
            ("l", "lora:film-grain:flux", "lora"),
            ("lc", "lora:a:b:z-image", "lora"),
            ("u", "upscale:usdu", "upscale"),
            ("p", "prompt-tools:qwen3-vl-8b", "promptTools"),
            ("r", "runtime:comfyui", "runtime"),
            ("bad", "lora:no-arch", "lora"),
            ("old-arch", "lora:x:sd2", "lora"),
            ("mismatch", "upscale:x", "blueprint"),
        ];
        for (id, key, kind) in jobs {
            conn.execute(
                "INSERT INTO download_jobs (id, job_key, title, kind, status, created_at, updated_at)
                 VALUES (?1, ?2, 't', ?3, 'queued', 0, 0)",
                [id, key, kind],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO download_steps (id, job_id, idx, step_kind, label, status, updated_at)
                 VALUES (?1, ?1, 0, 'http', 's', 'queued', 0)",
                [id],
            )
            .unwrap();
        }

        run_migrations(&conn, &MIGRATIONS[..8], &lib()).unwrap();

        let spec = |id: &str| -> Option<serde_json::Value> {
            conn.query_row(
                "SELECT spec_json FROM download_jobs WHERE id = ?1",
                [id],
                |row| row.get::<_, String>(0),
            )
            .ok()
            .map(|s| serde_json::from_str(&s).unwrap())
        };
        use serde_json::json;
        assert_eq!(
            spec("b"),
            Some(json!({ "kind": "blueprint", "id": "official@krea2" }))
        );
        assert_eq!(
            spec("l"),
            Some(json!({ "kind": "lora", "id": "film-grain", "arch": "flux" }))
        );
        // A pack id may itself hold colons; the arch is the last part.
        assert_eq!(
            spec("lc"),
            Some(json!({ "kind": "lora", "id": "a:b", "arch": "z-image" }))
        );
        assert_eq!(spec("u"), Some(json!({ "kind": "upscale", "id": "usdu" })));
        assert_eq!(
            spec("p"),
            Some(json!({ "kind": "promptTools", "provider": "qwenvl" }))
        );
        assert_eq!(
            spec("r"),
            Some(json!({ "kind": "runtime", "engine": "comfyui" }))
        );
        // No build wrote these: dropped, steps and all.
        assert_eq!(spec("bad"), None);
        assert_eq!(spec("mismatch"), None);
        // An arch no build reads back would make every queue read fail.
        assert_eq!(spec("old-arch"), None);
        let steps: i64 = conn
            .query_row("SELECT count(*) FROM download_steps", [], |row| row.get(0))
            .unwrap();
        assert_eq!(steps, 6);
    }

    #[test]
    fn upgrade_to_v9_indexes_the_images_already_saved() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..8], &lib()).unwrap();
        let rows = [
            ("a", r#"{"prompt":"Golden retriever","blueprintId":"flux"}"#),
            ("b", r#"{"values":{"prompt":"golden hour"}}"#),
            ("c", "not json"),
        ];
        for (id, meta) in rows {
            conn.execute(
                "INSERT INTO gallery_items (id, path, metadata_json, created_at)
                 VALUES (?1, 'x.png', ?2, 0)",
                [id, meta],
            )
            .unwrap();
        }

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();

        let found = |sql: &str| -> Vec<String> {
            let mut stmt = conn.prepare(sql).unwrap();
            let mut ids: Vec<String> = stmt
                .query_map([], |row| row.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            ids.sort();
            ids
        };
        assert_eq!(
            found(
                "SELECT id FROM gallery_items WHERE rowid IN
                   (SELECT rowid FROM gallery_search WHERE gallery_search MATCH 'gold*')"
            ),
            vec!["a", "b"]
        );
        assert_eq!(
            found("SELECT id FROM gallery_items WHERE blueprint_id = 'flux'"),
            vec!["a"]
        );
        assert_eq!(
            found("SELECT id FROM gallery_items WHERE favorite = 0"),
            vec!["a", "b", "c"]
        );
    }

    #[test]
    fn upgrade_to_v10_drops_the_unused_seeded_settings_and_keeps_the_rest() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..9], &lib()).unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('gpu_vendor', 'nvidia')",
            [],
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();

        let mut stmt = conn
            .prepare("SELECT key FROM settings ORDER BY key")
            .unwrap();
        let keys: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(keys, vec!["gpu_vendor", "model_assets_backfill"]);
    }

    #[test]
    fn upgrade_to_v11_starts_the_recent_prompts_from_history_and_the_gallery() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..10], &lib()).unwrap();
        let jobs = [
            (
                "j1",
                "generate",
                r#"{"blueprintId":"b","values":{"prompt":" a fox ","negative":"blur"}}"#,
                10,
            ),
            (
                "j2",
                "generate",
                r#"{"blueprintId":"b","values":{"prompt":"a fox","negative":"blur"}}"#,
                30,
            ),
            (
                "j3",
                "generate",
                r#"{"blueprintId":"b","values":{"prompt":"   "}}"#,
                40,
            ),
            (
                "j4",
                "prompt-tool",
                r#"{"values":{"prompt":"not a generate"}}"#,
                50,
            ),
            ("j5", "generate", "not json", 60),
        ];
        for (id, kind, params, at) in jobs {
            conn.execute(
                "INSERT INTO jobs (id, status, kind, params_json, created_at, updated_at)
                 VALUES (?1, 'completed', ?2, ?3, ?4, ?4)",
                rusqlite::params![id, kind, params, at],
            )
            .unwrap();
        }
        let images = [
            (
                "g1",
                r#"{"prompt":"a cat","values":{"prompt":"a cat"}}"#,
                20,
            ),
            (
                "g2",
                r#"{"values":{"prompt":"a fox","negative":"blur"}}"#,
                5,
            ),
            ("g3", "not json", 70),
        ];
        for (id, meta, at) in images {
            conn.execute(
                "INSERT INTO gallery_items (id, path, metadata_json, created_at)
                 VALUES (?1, 'x.png', ?2, ?3)",
                rusqlite::params![id, meta, at],
            )
            .unwrap();
        }

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();

        let mut stmt = conn
            .prepare(
                "SELECT prompt, negative, used_at, saved_at FROM prompts ORDER BY used_at DESC",
            )
            .unwrap();
        let rows: Vec<(String, String, i64, Option<i64>)> = stmt
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            vec![
                ("a fox".into(), "blur".into(), 30, None),
                ("a cat".into(), String::new(), 20, None),
            ]
        );
    }

    fn one(conn: &Connection, sql: &str) -> String {
        conn.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    #[test]
    fn upgrade_to_v12_stores_library_paths_relative_in_every_spelling() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..11], &lib()).unwrap();
        conn.execute_batch(
            r#"
            INSERT INTO gallery_items (id, path, thumbnail_path, metadata_json, created_at) VALUES
              ('g1', '\\?\C:\Users\Me\Open Gen Studio\gallery\2026-01-01\a.png',
                     'c:\users\me\OPEN GEN STUDIO\previews\a.webp', '{"prompt":"a fox"}', 1),
              ('g2', 'C:\Users\Me\Open Gen Studio Old\gallery\b.png', NULL, '{}', 2),
              ('g3', 'D:\Pictures\c.png', NULL, '{}', 3);
            INSERT INTO runtime_installs
              (id, engine, version, install_path, status, created_at, updated_at) VALUES
              ('comfyui', 'comfyui', 'v1', '\\?\C:\Users\Me\Open Gen Studio\runtimes\comfyui',
               'stopped', 1, 1),
              ('other', 'other', 'v1', '', 'stopped', 1, 1);
            INSERT INTO jobs (id, status, kind, params_json, created_at, updated_at) VALUES
              ('j1', 'completed', 'upscale',
               '{"sourceId":"g1","sourcePath":"C:/Users/Me/Open Gen Studio/gallery/a.png"}', 1, 1),
              ('j2', 'completed', 'prompt-tool',
               '{"imagePath":"D:\\Photos\\me.png","format":"general"}', 1, 1),
              ('j3', 'completed', 'generate', '{"blueprintId":"b","values":{}}', 1, 1);
            INSERT INTO download_jobs
              (id, job_key, title, kind, status, created_at, updated_at, spec_json) VALUES
              ('d1', 'upscale:x', 'x', 'upscale', 'done', 1, 1, '{"kind":"upscale","id":"x"}');
            INSERT INTO download_steps
              (id, job_id, idx, step_kind, label, spec_json, status, updated_at) VALUES
              ('s1', 'd1', 0, 'http', 'x',
               '{"url":"https://x","dest":"C:\\Users\\Me\\Open Gen Studio\\models\\x.pth"}',
               'done', 1);
            INSERT INTO settings (key, value) VALUES
              ('ui_studio_session_v1',
               '{"v":1,"imageToPrompt":{"imagePath":"\\\\?\\C:\\USERS\\me\\Open Gen Studio\\gallery\\a.png"}}'),
              ('gpu_vendor', 'nvidia');
            "#,
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();

        let q = |sql: &str| one(&conn, sql);
        assert_eq!(
            q("SELECT path FROM gallery_items WHERE id = 'g1'"),
            "gallery/2026-01-01/a.png"
        );
        assert_eq!(
            q("SELECT thumbnail_path FROM gallery_items WHERE id = 'g1'"),
            "previews/a.webp"
        );
        // Only paths inside the library change: a sibling folder or another drive stay whole.
        assert_eq!(
            q("SELECT path FROM gallery_items WHERE id = 'g2'"),
            r"C:\Users\Me\Open Gen Studio Old\gallery\b.png"
        );
        assert_eq!(
            q("SELECT path FROM gallery_items WHERE id = 'g3'"),
            r"D:\Pictures\c.png"
        );
        assert_eq!(
            q("SELECT install_path FROM runtime_installs WHERE id = 'comfyui'"),
            "runtimes/comfyui"
        );
        assert_eq!(
            q("SELECT install_path FROM runtime_installs WHERE id = 'other'"),
            ""
        );
        assert_eq!(
            q("SELECT json_extract(params_json, '$.sourcePath') FROM jobs WHERE id = 'j1'"),
            "gallery/a.png"
        );
        assert_eq!(
            q("SELECT params_json FROM jobs WHERE id = 'j2'"),
            r#"{"imagePath":"D:\\Photos\\me.png","format":"general"}"#
        );
        assert_eq!(
            q("SELECT json_extract(spec_json, '$.dest') FROM download_steps"),
            "models/x.pth"
        );
        assert_eq!(
            q(
                "SELECT json_extract(value, '$.imageToPrompt.imagePath') FROM settings
               WHERE key = 'ui_studio_session_v1'"
            ),
            "gallery/a.png"
        );
        assert_eq!(
            q("SELECT value FROM settings WHERE key = 'gpu_vendor'"),
            "nvidia"
        );
        // The search index still matches the gallery.
        conn.execute(
            "INSERT INTO gallery_search (gallery_search, rank) VALUES ('integrity-check', 1)",
            [],
        )
        .unwrap();
    }

    #[test]
    fn upgrade_to_v13_gives_every_saved_row_its_tab() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..12], &lib()).unwrap();
        let rows = [
            ("named", "gallery/a.png", r#"{"category":"video"}"#),
            ("any-case", "gallery/b.png", r#"{"category":"Audio"}"#),
            // The metadata wins over the file type when it names a tab.
            (
                "named-over-file",
                "gallery/c.mp4",
                r#"{"category":"image"}"#,
            ),
            (
                "unknown-name",
                "gallery/d.WEBM",
                r#"{"category":"3d","prompt":"x"}"#,
            ),
            ("not-text", "gallery/e.flac", r#"{"category":7}"#),
            ("no-name", "gallery/f.png", r#"{"prompt":"a fox"}"#),
            ("broken", "gallery/g.wav", "not json"),
            ("plain", "gallery/h.jpg", "{}"),
        ];
        for (id, path, meta) in rows {
            conn.execute(
                "INSERT INTO gallery_items (id, path, metadata_json, created_at)
                 VALUES (?1, ?2, ?3, 0)",
                [id, path, meta],
            )
            .unwrap();
        }

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();

        let category = |id: &str| -> String {
            conn.query_row(
                "SELECT category FROM gallery_items WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
        };
        let want = [
            ("named", "video"),
            ("any-case", "audio"),
            ("named-over-file", "image"),
            ("unknown-name", "video"),
            ("not-text", "audio"),
            ("no-name", "image"),
            ("broken", "audio"),
            ("plain", "image"),
        ];
        for (id, tab) in want {
            assert_eq!(category(id), tab, "{id}");
        }
        // A metadata rewrite moves the row with it.
        conn.execute(
            "UPDATE gallery_items SET metadata_json = '{\"category\":\"video\"}' WHERE id = 'plain'",
            [],
        )
        .unwrap();
        assert_eq!(category("plain"), "video");
    }

    #[test]
    fn upgrade_to_v14_spells_prompt_tools_one_way() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..13], &lib()).unwrap();
        conn.execute_batch(
            r#"
            INSERT INTO jobs (id, status, kind, params_json, created_at, updated_at) VALUES
              ('p', 'completed', 'prompt-tool', '{"prompt":"x","mode":"expand"}', 1, 1),
              ('g', 'completed', 'generate', '{"blueprintId":"b","values":{}}', 1, 1);
            INSERT INTO download_jobs
              (id, job_key, title, kind, status, created_at, updated_at, spec_json) VALUES
              ('d', 'prompt-tools:qwen3-vl-8b', 'Prompt Tools', 'promptTools', 'done', 1, 1,
               '{"kind":"promptTools","provider":"qwenvl"}'),
              ('u', 'upscale:x', 'x', 'upscale', 'done', 1, 1, '{"kind":"upscale","id":"x"}');
            "#,
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();

        let q = |sql: &str| one(&conn, sql);
        assert_eq!(q("SELECT kind FROM jobs WHERE id = 'p'"), "prompt-tools");
        assert_eq!(q("SELECT kind FROM jobs WHERE id = 'g'"), "generate");
        assert_eq!(
            q("SELECT kind FROM download_jobs WHERE id = 'd'"),
            "prompt-tools"
        );
        assert_eq!(
            q("SELECT spec_json FROM download_jobs WHERE id = 'd'"),
            r#"{"kind":"prompt-tools","provider":"qwenvl"}"#
        );
        assert_eq!(
            q("SELECT spec_json FROM download_jobs WHERE id = 'u'"),
            r#"{"kind":"upscale","id":"x"}"#
        );
        // What the app reads back parses into the typed kinds.
        assert_eq!(
            JobKind::parse(&q("SELECT kind FROM jobs WHERE id = 'p'")),
            Some(JobKind::PromptTools)
        );
        assert_eq!(
            DownloadKind::parse(&q("SELECT kind FROM download_jobs WHERE id = 'd'")),
            Some(DownloadKind::PromptTools)
        );
        let spec: DownloadSpec =
            serde_json::from_str(&q("SELECT spec_json FROM download_jobs WHERE id = 'd'")).unwrap();
        assert_eq!(spec.kind(), DownloadKind::PromptTools);
    }

    #[test]
    fn upgrade_to_v17_cancels_an_unfinished_qwen3_vl_install() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..16], &lib()).unwrap();
        conn.execute_batch(
            r#"
            INSERT INTO download_jobs
              (id, job_key, title, kind, status, created_at, updated_at, spec_json) VALUES
              ('old', 'prompt-tools:qwen3-vl-8b', 'Qwen3-VL-8B', 'prompt-tools', 'paused', 1, 1,
               '{"kind":"prompt-tools","provider":"qwenvl"}'),
              ('new', 'prompt-tools:qwen3.5-4b', 'Qwen3.5 4B', 'prompt-tools', 'queued', 1, 1,
               '{"kind":"prompt-tools","provider":"qwen3.5-4b"}'),
              ('u', 'upscale:x', 'x', 'upscale', 'running', 1, 1, '{"kind":"upscale","id":"x"}');
            "#,
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();

        let status = |id: &str| {
            one(
                &conn,
                &format!("SELECT status FROM download_jobs WHERE id = '{id}'"),
            )
        };
        assert_eq!(status("old"), "cancelled");
        assert_eq!(status("new"), "queued");
        assert_eq!(status("u"), "running");
    }

    #[test]
    fn upgrade_to_v15_keeps_the_first_run_place_under_its_new_key() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..14], &lib()).unwrap();
        conn.execute_batch(
            r#"
            INSERT INTO settings (key, value) VALUES
              ('ui_onboarding_v1', '{"v":1,"step":"gpu"}'),
              ('first_run_complete', '0');
            "#,
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();

        let q = |sql: &str| one(&conn, sql);
        assert_eq!(
            q("SELECT value FROM settings WHERE key = 'ui_first_run_v1'"),
            r#"{"v":1,"step":"gpu"}"#
        );
        assert_eq!(
            q("SELECT CAST(count(*) AS TEXT) FROM settings WHERE key = 'ui_onboarding_v1'"),
            "0"
        );
        assert_eq!(
            q("SELECT value FROM settings WHERE key = 'first_run_complete'"),
            "0"
        );
        assert_eq!(
            SettingKey::FirstRunState.as_str(),
            "ui_first_run_v1",
            "the key the screens read is the one the step wrote"
        );
    }

    #[test]
    fn upgrade_to_v16_starts_every_thumbnail_at_rev_0_with_no_counters() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn, &MIGRATIONS[..15], &lib()).unwrap();
        conn.execute(
            "INSERT INTO gallery_items (id, path, metadata_json, created_at)
             VALUES ('g1', 'gallery/a.png', '{}', 0)",
            [],
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();

        let q = |sql: &str| one(&conn, sql);
        assert_eq!(
            q("SELECT CAST(thumbnail_rev AS TEXT) FROM gallery_items WHERE id = 'g1'"),
            "0"
        );
        // Counting starts from the files on disk, which the first save reads.
        assert!(table_exists(&conn, "gallery_name_counters"));
        assert_eq!(
            q("SELECT CAST(count(*) AS TEXT) FROM gallery_name_counters"),
            "0"
        );
    }

    #[test]
    fn upgrade_to_v18_reads_lineage_and_lets_history_and_gallery_deletes_unlink_chat_rows() {
        let conn = Connection::open_in_memory().unwrap();
        // As `Db::open` runs it: a plain link to `jobs` or `gallery_items` would make the
        // deletes below fail.
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        run_migrations(&conn, &MIGRATIONS[..17], &lib()).unwrap();
        conn.execute_batch(
            r#"
            INSERT INTO gallery_items (id, path, metadata_json, created_at) VALUES
              ('orig', 'gallery/a.png', '{"prompt":"a fox"}', 1),
              ('edit', 'gallery/b.png',
               '{"sourceId":"orig","chat":{"threadId":"t1","messageId":"m1"}}', 2),
              ('blank', 'gallery/c.png', '{"sourceId":"","chat":{"threadId":""}}', 3),
              ('not-text', 'gallery/d.png', '{"sourceId":7,"chat":"t1"}', 4),
              ('broken', 'gallery/e.png', 'not json', 5);
            INSERT INTO jobs (id, status, kind, params_json, created_at, updated_at) VALUES
              ('j1', 'completed', 'generate', '{"blueprintId":"b","values":{}}', 1, 1);
            "#,
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS, &lib()).unwrap();
        assert_eq!(user_version(&conn).unwrap(), 18);

        let column = |col: &str, id: &str| -> Option<String> {
            conn.query_row(
                &format!("SELECT {col} FROM gallery_items WHERE id = ?1"),
                [id],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(column("source_id", "edit").as_deref(), Some("orig"));
        assert_eq!(column("chat_thread_id", "edit").as_deref(), Some("t1"));
        for id in ["orig", "blank", "not-text", "broken"] {
            assert_eq!(column("source_id", id), None, "{id}");
            assert_eq!(column("chat_thread_id", id), None, "{id}");
        }
        // Generated, so a metadata rewrite moves them with it.
        conn.execute(
            r#"UPDATE gallery_items
               SET metadata_json = '{"sourceId":"edit","chat":{"threadId":"t2"}}'
               WHERE id = 'orig'"#,
            [],
        )
        .unwrap();
        assert_eq!(column("source_id", "orig").as_deref(), Some("edit"));
        assert_eq!(column("chat_thread_id", "orig").as_deref(), Some("t2"));

        // The thread is created before the messages its head points forward at.
        conn.execute_batch(
            r#"
            INSERT INTO chat_threads (id, created_at, updated_at) VALUES ('t1', 1, 1);
            INSERT INTO chat_messages (id, thread_id, role, created_at, updated_at)
              VALUES ('m1', 't1', 'assistant', 1, 1);
            UPDATE chat_threads SET head_message_id = 'm1' WHERE id = 't1';
            INSERT INTO chat_turn_jobs (message_id, step, job_id) VALUES ('m1', 0, 'j1');
            INSERT INTO chat_message_assets (message_id, idx, role, gallery_item_id)
              VALUES ('m1', 0, 'output', 'edit');
            "#,
        )
        .unwrap();
        // A link to a row that doesn't exist is still refused.
        assert!(conn
            .execute(
                "UPDATE chat_threads SET head_message_id = 'nope' WHERE id = 't1'",
                []
            )
            .is_err());

        conn.execute("DELETE FROM gallery_items WHERE id = 'edit'", [])
            .unwrap();
        conn.execute("DELETE FROM jobs WHERE id = 'j1'", [])
            .unwrap();
        let q =
            |sql: &str| -> Option<String> { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(
            q("SELECT gallery_item_id FROM chat_message_assets WHERE message_id = 'm1'"),
            None,
            "the message keeps its asset row, now pointing at nothing"
        );
        assert_eq!(
            q("SELECT job_id FROM chat_turn_jobs WHERE message_id = 'm1'"),
            None
        );
        conn.execute("DELETE FROM chat_messages WHERE id = 'm1'", [])
            .unwrap();
        assert_eq!(
            q("SELECT head_message_id FROM chat_threads WHERE id = 't1'"),
            None
        );
        assert_eq!(
            one(&conn, "SELECT CAST(count(*) AS TEXT) FROM chat_turn_jobs"),
            "0"
        );
        assert_eq!(
            one(
                &conn,
                "SELECT CAST(count(*) AS TEXT) FROM chat_message_assets"
            ),
            "0"
        );
        // Lineage lookups and the "From chat" filter are answered from their indexes.
        let plan = |sql: &str| -> String {
            let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let rows = stmt.query_map([], |row| row.get::<_, String>(3)).unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap().join(" | ")
        };
        let lineage = plan("SELECT id FROM gallery_items WHERE source_id = 'orig'");
        assert!(lineage.contains("gallery_items_source_idx"), "{lineage}");
        let from_chat = plan(
            "SELECT id FROM gallery_items WHERE chat_thread_id IS NOT NULL
             ORDER BY created_at DESC LIMIT 10",
        );
        assert!(from_chat.contains("gallery_items_chat_idx"), "{from_chat}");
        assert!(!from_chat.contains("TEMP B-TREE"), "{from_chat}");
    }

    #[test]
    fn newer_db_is_refused_and_left_untouched() {
        let conn = Connection::open_in_memory().unwrap();
        let newer = MIGRATIONS.len() as i64 + 1;
        conn.pragma_update(None, "user_version", newer).unwrap();
        let err = run_migrations(&conn, MIGRATIONS, &lib()).unwrap_err();
        assert!(err.contains("newer version of Open Gen Studio"), "{err}");
        assert!(err.contains(&format!("database version {newer}")), "{err}");
        assert_eq!(user_version(&conn).unwrap(), newer);
        assert!(!table_exists(&conn, "settings"));
    }
}
