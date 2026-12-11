//! Chat mode's threads (migration V18).
//!
//! A thread's messages form a tree through `parent_id`: editing or retrying a message adds a
//! sibling under the same parent, and the thread's `head_message_id` is the tip of the
//! branch on screen. [`Db::chat_branch`] walks from a head up to the first message, and
//! [`Db::delete_chat_subtree`] removes a branch in one statement (`parent_id` has no cascade,
//! see V18). Each message lists the Jobs its turn queued (`chat_turn_jobs`) and the pictures
//! it shows or made (`chat_message_assets`). Pictures are ordinary gallery rows; deleting a
//! thread never deletes them.

use std::collections::HashMap;

use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::data_path::DataRoot;
use super::types::sql_text_enum;
use super::{now_secs, Db};

/// Who wrote a chat message (`chat_messages.role`). Only the host writes messages, so any
/// other text is a read error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    /// The person using the app.
    User,
    /// The agent's reply.
    Assistant,
    /// A tool's result, handed back to the agent.
    Tool,
}

impl ChatRole {
    /// Value stored in `chat_messages.role`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }

    /// Parse `chat_messages.role`; `None` for text no build ever wrote.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            "tool" => Some(Self::Tool),
            _ => None,
        }
    }
}

sql_text_enum!(ChatRole, strict);

/// Where a chat message's turn is (`chat_messages.status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ChatStatus {
    /// Written, but its turn hasn't started (waiting for the queue).
    Pending,
    /// Its turn is running: the chat model or a tool Job.
    Running,
    /// Finished.
    Done,
    /// Stopped with an error; the message's `error` says why.
    Failed,
    /// Stopped by the user.
    Cancelled,
    /// Was still pending or running when the app closed.
    Interrupted,
}

impl ChatStatus {
    /// Value stored in `chat_messages.status`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
        }
    }

    /// Parse the stored column; unknown values read as `Failed`, so a status a newer build
    /// wrote never looks like a turn still running.
    pub fn parse(s: &str) -> Self {
        match s {
            "pending" => Self::Pending,
            "running" => Self::Running,
            "done" => Self::Done,
            "cancelled" => Self::Cancelled,
            "interrupted" => Self::Interrupted,
            _ => Self::Failed,
        }
    }
}

sql_text_enum!(ChatStatus, total);

/// What a picture is to the message that lists it (`chat_message_assets.role`). Only the
/// host writes these, so any other text is a read error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AssetRole {
    /// A picture the user dropped in, pasted or picked.
    Input,
    /// A picture the turn made.
    Output,
    /// A mask a tool used (inpaint's area).
    Mask,
    /// What "keep untouched areas" found changed.
    ChangeMask,
    /// An Edit's picture before "keep untouched areas" blended it.
    RawEdit,
}

impl AssetRole {
    /// Value stored in `chat_message_assets.role`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
            Self::Mask => "mask",
            Self::ChangeMask => "change_mask",
            Self::RawEdit => "raw_edit",
        }
    }

    /// Parse `chat_message_assets.role`; `None` for text no build ever wrote.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "input" => Some(Self::Input),
            "output" => Some(Self::Output),
            "mask" => Some(Self::Mask),
            "change_mask" => Some(Self::ChangeMask),
            "raw_edit" => Some(Self::RawEdit),
            _ => None,
        }
    }
}

sql_text_enum!(AssetRole, strict);

/// One chat thread (`chat_threads`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatThread {
    /// Its id (a uuid).
    pub id: String,
    /// Shown in the thread list; empty until one is given.
    pub title: String,
    /// The tip of the branch on screen; `None` before the first message.
    pub head_message_id: Option<String>,
    /// The thread's settings (default Blueprint, keep-untouched values) as JSON.
    pub settings_json: String,
    /// Hidden from the thread list.
    pub archived: bool,
    /// When it was made (unix seconds).
    pub created_at: i64,
    /// When a message was last added or the head last moved (unix seconds).
    pub updated_at: i64,
}

/// One message in a thread (`chat_messages`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    /// Its id (a uuid).
    pub id: String,
    /// The thread it belongs to.
    pub thread_id: String,
    /// The message it follows; `None` for a first message. Messages with the same parent
    /// are branches.
    pub parent_id: Option<String>,
    /// Who wrote it.
    pub role: ChatRole,
    /// Where its turn is.
    pub status: ChatStatus,
    /// The text shown.
    pub content: String,
    /// Tool calls and results, reasoning and the prompts sent, as JSON. It names pictures by
    /// handle only, never by file path: this JSON isn't stored relative to the library.
    pub parts_json: String,
    /// Why the turn failed, in plain words.
    pub error: Option<String>,
    /// When it was written (unix seconds).
    pub created_at: i64,
    /// When it last changed (unix seconds).
    pub updated_at: i64,
}

/// A picture one message lists (`chat_message_assets`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatAsset {
    /// The message that lists it.
    pub message_id: String,
    /// Its place in the message's list, from 0.
    pub idx: u32,
    /// What it is to the message.
    pub role: AssetRole,
    /// Its gallery row. `None` for a file outside the gallery, or once the gallery picture
    /// was deleted.
    pub gallery_item_id: Option<String>,
    /// Its file, for one outside the gallery (under `chat/<thread>/`, or an upload).
    pub path: Option<String>,
    /// Anything else about it, as JSON.
    pub meta_json: String,
}

/// One Job a message's turn queued (`chat_turn_jobs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurnJob {
    /// The message whose turn queued it.
    pub message_id: String,
    /// Its order within the turn, from 0.
    pub step: u32,
    /// The Job; `None` once it was deleted from History.
    pub job_id: Option<String>,
}

/// A message to add with [`Db::insert_chat_message`].
#[derive(Debug, Clone, Copy)]
pub struct NewChatMessage<'a> {
    /// The thread it goes in.
    pub thread_id: &'a str,
    /// The message it follows, in the same thread; `None` for a first message.
    pub parent_id: Option<&'a str>,
    /// Who wrote it.
    pub role: ChatRole,
    /// Where its turn starts.
    pub status: ChatStatus,
    /// The text shown.
    pub content: &'a str,
    /// Its parts as JSON (`[]` for none).
    pub parts_json: &'a str,
}

/// The fields [`Db::update_chat_message`] changes; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatMessageUpdate {
    /// The new status.
    pub status: Option<ChatStatus>,
    /// The new text.
    pub content: Option<String>,
    /// The new parts JSON.
    pub parts_json: Option<String>,
    /// The new error: `Some(None)` clears it.
    pub error: Option<Option<String>>,
}

const THREAD_COLUMNS: &str =
    "id, title, head_message_id, settings_json, archived, created_at, updated_at";

const MESSAGE_COLUMNS: &str =
    "id, thread_id, parent_id, role, status, content, parts_json, error, created_at, updated_at";

const ASSET_COLUMNS: &str = "message_id, idx, role, gallery_item_id, path, meta_json";

/// [`MESSAGE_COLUMNS`] of the table named `alias`, for queries that join messages.
fn message_columns(alias: &str) -> String {
    MESSAGE_COLUMNS
        .split(", ")
        .map(|col| format!("{alias}.{col}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The messages `subtree` holds: message `?1` and every message below it, with how far
/// below it each one is (`depth`, 0 for `?1`).
const SUBTREE: &str = "WITH RECURSIVE subtree(id, depth) AS (
       SELECT id, 0 FROM chat_messages WHERE id = ?1
       UNION ALL
       SELECT c.id, s.depth + 1 FROM subtree s JOIN chat_messages c ON c.parent_id = s.id
     )";

fn thread_from_row(row: &Row<'_>) -> rusqlite::Result<ChatThread> {
    Ok(ChatThread {
        id: row.get(0)?,
        title: row.get(1)?,
        head_message_id: row.get(2)?,
        settings_json: row.get(3)?,
        archived: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn message_from_row(row: &Row<'_>) -> rusqlite::Result<ChatMessage> {
    Ok(ChatMessage {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        parent_id: row.get(2)?,
        role: row.get(3)?,
        status: row.get(4)?,
        content: row.get(5)?,
        parts_json: row.get(6)?,
        error: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

/// An asset row, its file resolved under the library folder `root`.
fn asset_from_row(row: &Row<'_>, root: &DataRoot) -> rusqlite::Result<ChatAsset> {
    Ok(ChatAsset {
        message_id: row.get(0)?,
        idx: row.get(1)?,
        role: row.get(2)?,
        gallery_item_id: row.get(3)?,
        path: root.resolve_opt(row.get(4)?),
        meta_json: row.get(5)?,
    })
}

impl Db {
    fn query_messages<P: rusqlite::Params>(
        &self,
        sql: &str,
        params: P,
    ) -> Result<Vec<ChatMessage>, String> {
        let mut stmt = self.conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params, message_from_row)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// Start an empty thread, dated now.
    pub fn create_chat_thread(
        &self,
        title: &str,
        settings_json: &str,
    ) -> Result<ChatThread, String> {
        let now = now_secs();
        let thread = ChatThread {
            id: uuid::Uuid::new_v4().to_string(),
            title: title.to_string(),
            head_message_id: None,
            settings_json: settings_json.to_string(),
            archived: false,
            created_at: now,
            updated_at: now,
        };
        self.conn
            .execute(
                "INSERT INTO chat_threads (id, title, settings_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    thread.id,
                    thread.title,
                    thread.settings_json,
                    thread.created_at,
                    thread.updated_at
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(thread)
    }

    /// Every thread, most recently active first (threads active in the same second: last
    /// written first).
    pub fn list_chat_threads(&self) -> Result<Vec<ChatThread>, String> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {THREAD_COLUMNS} FROM chat_threads ORDER BY updated_at DESC, rowid DESC"
            ))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], thread_from_row)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// Thread `id`, or `None` when there is none.
    pub fn get_chat_thread(&self, id: &str) -> Result<Option<ChatThread>, String> {
        self.conn
            .query_row(
                &format!("SELECT {THREAD_COLUMNS} FROM chat_threads WHERE id = ?1"),
                params![id],
                thread_from_row,
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Delete thread `id` with its messages, their assets and their Job links. Its gallery
    /// pictures and Jobs stay. Returns whether there was such a thread.
    pub fn delete_chat_thread(&self, id: &str) -> Result<bool, String> {
        let changed = self
            .conn
            .execute("DELETE FROM chat_threads WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    /// Name thread `id` `title`, unless it already has a title. Returns whether it changed.
    pub fn set_chat_title_if_empty(&self, id: &str, title: &str) -> Result<bool, String> {
        let changed = self
            .conn
            .execute(
                "UPDATE chat_threads SET title = ?2 WHERE id = ?1 AND title = ''",
                params![id, title],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    /// Store thread `id`'s settings (`settings_json`, as `ChatThreadSettings` writes it).
    /// Its place in the list stays: changing a setting isn't activity. Returns whether
    /// there was such a thread.
    pub fn set_chat_thread_settings(&self, id: &str, settings_json: &str) -> Result<bool, String> {
        let changed = self
            .conn
            .execute(
                "UPDATE chat_threads SET settings_json = ?2 WHERE id = ?1",
                params![id, settings_json],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    /// Add a message, dated now, and mark its thread active. Fails when the thread doesn't
    /// exist or the parent isn't a message of that thread.
    pub fn insert_chat_message(&self, new: &NewChatMessage<'_>) -> Result<ChatMessage, String> {
        let now = now_secs();
        let message = ChatMessage {
            id: uuid::Uuid::new_v4().to_string(),
            thread_id: new.thread_id.to_string(),
            parent_id: new.parent_id.map(str::to_string),
            role: new.role,
            status: new.status,
            content: new.content.to_string(),
            parts_json: new.parts_json.to_string(),
            error: None,
            created_at: now,
            updated_at: now,
        };
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let touched = tx
            .execute(
                "UPDATE chat_threads SET updated_at = ?1 WHERE id = ?2",
                params![now, message.thread_id],
            )
            .map_err(|e| e.to_string())?;
        if touched == 0 {
            return Err("That chat thread no longer exists".into());
        }
        let added = tx
            .execute(
                "INSERT INTO chat_messages
                   (id, thread_id, parent_id, role, status, content, parts_json,
                    created_at, updated_at)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8
                 WHERE ?3 IS NULL
                    OR EXISTS (SELECT 1 FROM chat_messages WHERE id = ?3 AND thread_id = ?2)",
                params![
                    message.id,
                    message.thread_id,
                    message.parent_id,
                    message.role,
                    message.status,
                    message.content,
                    message.parts_json,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
        if added == 0 {
            return Err("The message to reply to isn't in this chat thread".into());
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(message)
    }

    /// Message `id`, or `None` when there is none.
    pub fn get_chat_message(&self, id: &str) -> Result<Option<ChatMessage>, String> {
        self.conn
            .query_row(
                &format!("SELECT {MESSAGE_COLUMNS} FROM chat_messages WHERE id = ?1"),
                params![id],
                message_from_row,
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Change the fields `update` sets on message `id` and date it now. Returns the updated
    /// message, or `None` when it is gone (its branch or thread was deleted).
    pub fn update_chat_message(
        &self,
        id: &str,
        update: &ChatMessageUpdate,
    ) -> Result<Option<ChatMessage>, String> {
        self.conn
            .query_row(
                &format!(
                    "UPDATE chat_messages SET
                       status = coalesce(?2, status),
                       content = coalesce(?3, content),
                       parts_json = coalesce(?4, parts_json),
                       error = CASE WHEN ?5 THEN ?6 ELSE error END,
                       updated_at = ?7
                     WHERE id = ?1
                     RETURNING {MESSAGE_COLUMNS}"
                ),
                params![
                    id,
                    update.status,
                    update.content,
                    update.parts_json,
                    update.error.is_some(),
                    update.error.clone().flatten(),
                    now_secs()
                ],
                message_from_row,
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Point thread `thread_id`'s head at `message_id` (`None`: no message is shown) and
    /// mark the thread active. Fails when the thread doesn't exist or the message isn't in it.
    pub fn set_chat_head(&self, thread_id: &str, message_id: Option<&str>) -> Result<(), String> {
        let changed = self
            .conn
            .execute(
                "UPDATE chat_threads SET head_message_id = ?2, updated_at = ?3
                 WHERE id = ?1
                   AND (?2 IS NULL OR EXISTS (
                     SELECT 1 FROM chat_messages WHERE id = ?2 AND thread_id = ?1))",
                params![thread_id, message_id, now_secs()],
            )
            .map_err(|e| e.to_string())?;
        if changed > 0 {
            return Ok(());
        }
        if self.get_chat_thread(thread_id)?.is_none() {
            Err("That chat thread no longer exists".into())
        } else {
            Err("That message isn't in this chat thread".into())
        }
    }

    /// The branch that ends at message `head`: every message from the thread's first one
    /// down to `head`, first message first. Empty when `head` doesn't exist.
    pub fn chat_branch(&self, head: &str) -> Result<Vec<ChatMessage>, String> {
        self.query_messages(
            &format!(
                "WITH RECURSIVE branch(id, depth) AS (
                   SELECT id, 0 FROM chat_messages WHERE id = ?1
                   UNION ALL
                   SELECT m.parent_id, b.depth + 1 FROM branch b
                     JOIN chat_messages m ON m.id = b.id
                     WHERE m.parent_id IS NOT NULL
                 )
                 SELECT {} FROM branch b JOIN chat_messages m ON m.id = b.id
                 ORDER BY b.depth DESC",
                message_columns("m")
            ),
            params![head],
        )
    }

    /// Message `id` and the other versions of it: every message in its thread with the same
    /// parent (for a first message, the thread's other first messages), oldest first (ties:
    /// first written first). Empty when `id` doesn't exist.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the screens read versions through `chat_versions`"
        )
    )]
    pub fn chat_siblings(&self, id: &str) -> Result<Vec<ChatMessage>, String> {
        self.query_messages(
            &format!(
                "SELECT {} FROM chat_messages me
                 JOIN chat_messages s ON s.thread_id = me.thread_id AND s.parent_id IS me.parent_id
                 WHERE me.id = ?1
                 ORDER BY s.created_at, s.rowid",
                message_columns("s")
            ),
            params![id],
        )
    }

    /// Every message of thread `thread_id` grouped by its parent (`None` for first
    /// messages): each parent to its replies' ids, ordered as [`Self::chat_siblings`] orders
    /// them (oldest first, ties: first written first). A message's versions are its group.
    pub fn chat_versions(
        &self,
        thread_id: &str,
    ) -> Result<HashMap<Option<String>, Vec<String>>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, parent_id FROM chat_messages WHERE thread_id = ?1
                 ORDER BY created_at, rowid",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![thread_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
            .map_err(|e| e.to_string())?;
        let mut versions: HashMap<Option<String>, Vec<String>> = HashMap::new();
        for row in rows {
            let (id, parent) = row.map_err(|e| e.to_string())?;
            versions.entry(parent).or_default().push(id);
        }
        Ok(versions)
    }

    /// The newest message with no reply at or below message `id` (newest by time, ties: last
    /// written), so `id` itself when nothing follows it. `None` when `id` doesn't exist.
    pub fn chat_newest_leaf(&self, id: &str) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                &format!(
                    "{SUBTREE}
                     SELECT m.id FROM subtree s JOIN chat_messages m ON m.id = s.id
                     WHERE NOT EXISTS (SELECT 1 FROM chat_messages c WHERE c.parent_id = m.id)
                     ORDER BY m.created_at DESC, m.rowid DESC
                     LIMIT 1"
                ),
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Message `id` and every message below it, `id` first, then each level down in turn
    /// (oldest first within a level). Empty when `id` doesn't exist.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "deleting goes through `delete_chat_subtree`")
    )]
    pub fn chat_subtree(&self, id: &str) -> Result<Vec<ChatMessage>, String> {
        self.query_messages(
            &format!(
                "{SUBTREE}
                 SELECT {} FROM subtree s JOIN chat_messages m ON m.id = s.id
                 ORDER BY s.depth, m.created_at, m.rowid",
                message_columns("m")
            ),
            params![id],
        )
    }

    /// Delete message `id` and every message below it, with their assets and Job links, in
    /// one statement: `parent_id` has no cascade, so even a very long branch never nests
    /// cascades past SQLite's trigger-depth limit. Gallery pictures and Jobs stay. When the
    /// thread's head was in the branch, it moves to `id`'s parent.
    ///
    /// Returns the deleted messages' assets, so the caller can remove their files under
    /// `chat/`. Nothing happens when `id` doesn't exist.
    pub fn delete_chat_subtree(&self, id: &str) -> Result<Vec<ChatAsset>, String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let Some(root) = self.get_chat_message(id)? else {
            return Ok(Vec::new());
        };
        let assets = {
            let mut stmt = tx
                .prepare(&format!(
                    "{SUBTREE}
                     SELECT {ASSET_COLUMNS} FROM chat_message_assets
                     WHERE message_id IN (SELECT id FROM subtree)
                     ORDER BY message_id, idx"
                ))
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![id], |row| asset_from_row(row, &self.root))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        tx.execute(
            &format!(
                "{SUBTREE}
                 UPDATE chat_threads SET head_message_id = ?2, updated_at = ?4
                 WHERE id = ?3 AND head_message_id IN (SELECT id FROM subtree)"
            ),
            params![id, root.parent_id, root.thread_id, now_secs()],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            &format!("{SUBTREE} DELETE FROM chat_messages WHERE id IN (SELECT id FROM subtree)"),
            params![id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(assets)
    }

    /// List a picture on message `message_id`, after the ones it already lists. `path` (a
    /// file outside the gallery) is stored relative to the library when it lies inside it.
    pub fn add_chat_asset(
        &self,
        message_id: &str,
        role: AssetRole,
        gallery_item_id: Option<&str>,
        path: Option<&str>,
        meta_json: &str,
    ) -> Result<ChatAsset, String> {
        let idx: u32 = self
            .conn
            .query_row(
                "INSERT INTO chat_message_assets
                   (message_id, idx, role, gallery_item_id, path, meta_json)
                 SELECT ?1, coalesce(max(idx) + 1, 0), ?2, ?3, ?4, ?5
                   FROM chat_message_assets WHERE message_id = ?1
                 RETURNING idx",
                params![
                    message_id,
                    role,
                    gallery_item_id,
                    self.root.store_opt(path),
                    meta_json
                ],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(ChatAsset {
            message_id: message_id.to_string(),
            idx,
            role,
            gallery_item_id: gallery_item_id.map(str::to_string),
            path: path.map(str::to_string),
            meta_json: meta_json.to_string(),
        })
    }

    /// The pictures message `message_id` lists, in order.
    pub fn list_chat_assets(&self, message_id: &str) -> Result<Vec<ChatAsset>, String> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {ASSET_COLUMNS} FROM chat_message_assets WHERE message_id = ?1
                 ORDER BY idx"
            ))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![message_id], |row| asset_from_row(row, &self.root))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// Whether any message still lists the file at `path` (an asset outside the gallery).
    pub fn is_chat_asset_path_listed(&self, path: &str) -> Result<bool, String> {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM chat_message_assets WHERE path = ?1)",
                params![self.root.store(path)],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())
    }

    /// The file at `path` as this library resolves it now, when a message of thread
    /// `thread_id` lists it as a picture the user gave the thread (an `input` asset); `None`
    /// when none does. `path` is a full path, or one relative to the library
    /// (`chat/<thread>/inputs/…`). How "keep untouched areas" finds a dropped-in original,
    /// which has no gallery row.
    pub fn chat_input_path(&self, thread_id: &str, path: &str) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                "SELECT a.path FROM chat_message_assets a
                 JOIN chat_messages m ON m.id = a.message_id
                 WHERE m.thread_id = ?1 AND a.role = ?2 AND a.path = ?3
                 LIMIT 1",
                params![thread_id, AssetRole::Input, self.root.store(path)],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map(|stored| stored.map(|stored| self.root.resolve(&stored)))
            .map_err(|e| e.to_string())
    }

    /// Record that message `message_id`'s turn queued Job `job_id`, as its next step.
    pub fn add_chat_turn_job(&self, message_id: &str, job_id: &str) -> Result<ChatTurnJob, String> {
        let step: u32 = self
            .conn
            .query_row(
                "INSERT INTO chat_turn_jobs (message_id, step, job_id)
                 SELECT ?1, coalesce(max(step) + 1, 0), ?2
                   FROM chat_turn_jobs WHERE message_id = ?1
                 RETURNING step",
                params![message_id, job_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(ChatTurnJob {
            message_id: message_id.to_string(),
            step,
            job_id: Some(job_id.to_string()),
        })
    }

    /// The Jobs message `message_id`'s turn queued, in order.
    pub fn list_chat_turn_jobs(&self, message_id: &str) -> Result<Vec<ChatTurnJob>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT message_id, step, job_id FROM chat_turn_jobs WHERE message_id = ?1
                 ORDER BY step",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![message_id], |row| {
                Ok(ChatTurnJob {
                    message_id: row.get(0)?,
                    step: row.get(1)?,
                    job_id: row.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// The message whose turn queued Job `job_id`, or `None` when no turn did.
    pub fn chat_message_for_job(&self, job_id: &str) -> Result<Option<ChatMessage>, String> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {} FROM chat_turn_jobs t JOIN chat_messages m ON m.id = t.message_id
                     WHERE t.job_id = ?1 LIMIT 1",
                    message_columns("m")
                ),
                params![job_id],
                message_from_row,
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Messages whose turn is still pending or running, oldest first. At launch these are
    /// the turns the app closed during: nothing is running them any more.
    pub fn unfinished_chat_messages(&self) -> Result<Vec<ChatMessage>, String> {
        self.query_messages(
            &format!(
                "SELECT {MESSAGE_COLUMNS} FROM chat_messages
                 WHERE status IN ('pending', 'running')
                 ORDER BY created_at, rowid"
            ),
            [],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::temp_db;
    use crate::db::{JobKind, JobStatus};

    /// A done message from `role` in `thread`, after `parent`.
    fn say(db: &Db, thread: &str, parent: Option<&str>, role: ChatRole, text: &str) -> String {
        db.insert_chat_message(&NewChatMessage {
            thread_id: thread,
            parent_id: parent,
            role,
            status: ChatStatus::Done,
            content: text,
            parts_json: "[]",
        })
        .unwrap()
        .id
    }

    fn texts(messages: Vec<ChatMessage>) -> Vec<String> {
        messages.into_iter().map(|m| m.content).collect()
    }

    fn set_created(db: &Db, id: &str, at: i64) {
        db.conn
            .execute(
                "UPDATE chat_messages SET created_at = ?1 WHERE id = ?2",
                params![at, id],
            )
            .unwrap();
    }

    fn count(db: &Db, table: &str) -> i64 {
        db.conn
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    #[test]
    fn threads_are_created_listed_most_recently_active_first_and_deleted() {
        let t = temp_db();
        let db = &t.db;
        let a = db.create_chat_thread("a", "{}").unwrap();
        let b = db
            .create_chat_thread("b", r#"{"blueprintId":"x"}"#)
            .unwrap();
        assert_eq!(db.get_chat_thread(&b.id).unwrap().as_ref(), Some(&b));
        // Same second: last written first.
        let titles = |db: &Db| -> Vec<String> {
            db.list_chat_threads()
                .unwrap()
                .into_iter()
                .map(|t| t.title)
                .collect()
        };
        assert_eq!(titles(db), ["b", "a"]);
        db.conn
            .execute("UPDATE chat_threads SET updated_at = 1", [])
            .unwrap();
        // A new message makes its thread the most recent.
        say(db, &a.id, None, ChatRole::User, "hi");
        assert_eq!(titles(db), ["a", "b"]);

        assert!(db.delete_chat_thread(&a.id).unwrap());
        assert!(!db.delete_chat_thread(&a.id).unwrap());
        assert_eq!(db.get_chat_thread(&a.id).unwrap(), None);
        assert_eq!(titles(db), ["b"]);
    }

    #[test]
    fn messages_stay_in_their_thread() {
        let t = temp_db();
        let db = &t.db;
        let a = db.create_chat_thread("a", "{}").unwrap();
        let b = db.create_chat_thread("b", "{}").unwrap();
        let in_a = say(db, &a.id, None, ChatRole::User, "hi");
        let err = db
            .insert_chat_message(&NewChatMessage {
                thread_id: &b.id,
                parent_id: Some(&in_a),
                role: ChatRole::User,
                status: ChatStatus::Done,
                content: "x",
                parts_json: "[]",
            })
            .unwrap_err();
        assert!(err.contains("isn't in this chat thread"), "{err}");
        let err = db
            .insert_chat_message(&NewChatMessage {
                thread_id: "gone",
                parent_id: None,
                role: ChatRole::User,
                status: ChatStatus::Done,
                content: "x",
                parts_json: "[]",
            })
            .unwrap_err();
        assert!(err.contains("no longer exists"), "{err}");

        let err = db.set_chat_head(&b.id, Some(&in_a)).unwrap_err();
        assert!(err.contains("isn't in this chat thread"), "{err}");
        assert!(db.set_chat_head("gone", None).is_err());
        db.set_chat_head(&a.id, Some(&in_a)).unwrap();
        assert_eq!(
            db.get_chat_thread(&a.id).unwrap().unwrap().head_message_id,
            Some(in_a.clone())
        );
        db.set_chat_head(&a.id, None).unwrap();
        assert_eq!(
            db.get_chat_thread(&a.id).unwrap().unwrap().head_message_id,
            None
        );
    }

    #[test]
    fn update_changes_only_the_fields_given() {
        let t = temp_db();
        let db = &t.db;
        let thread = db.create_chat_thread("", "{}").unwrap();
        let id = db
            .insert_chat_message(&NewChatMessage {
                thread_id: &thread.id,
                parent_id: None,
                role: ChatRole::Assistant,
                status: ChatStatus::Pending,
                content: "",
                parts_json: "[]",
            })
            .unwrap()
            .id;
        let running = db
            .update_chat_message(
                &id,
                &ChatMessageUpdate {
                    status: Some(ChatStatus::Running),
                    content: Some("Making the raincoat red.".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(running.status, ChatStatus::Running);
        assert_eq!(running.content, "Making the raincoat red.");
        assert_eq!(running.parts_json, "[]");
        assert_eq!(running.error, None);

        let failed = db
            .update_chat_message(
                &id,
                &ChatMessageUpdate {
                    status: Some(ChatStatus::Failed),
                    parts_json: Some(r#"[{"tool":"edit_image"}]"#.into()),
                    error: Some(Some("Out of memory".into())),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(failed.content, "Making the raincoat red.");
        assert_eq!(failed.parts_json, r#"[{"tool":"edit_image"}]"#);
        assert_eq!(failed.error.as_deref(), Some("Out of memory"));

        let cleared = db
            .update_chat_message(
                &id,
                &ChatMessageUpdate {
                    error: Some(None),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(cleared.error, None);
        assert_eq!(cleared.status, ChatStatus::Failed);
        assert_eq!(db.get_chat_message(&id).unwrap(), Some(cleared));
        assert_eq!(
            db.update_chat_message("gone", &ChatMessageUpdate::default())
                .unwrap(),
            None
        );
    }

    #[test]
    fn branch_runs_from_the_first_message_to_the_head() {
        let t = temp_db();
        let db = &t.db;
        let thread = db.create_chat_thread("", "{}").unwrap();
        let first = say(db, &thread.id, None, ChatRole::User, "a fox");
        let reply = say(db, &thread.id, Some(&first), ChatRole::Assistant, "fox");
        let red = say(db, &thread.id, Some(&reply), ChatRole::User, "red");
        let red_done = say(db, &thread.id, Some(&red), ChatRole::Assistant, "red fox");
        // A second branch off the reply.
        let blue = say(db, &thread.id, Some(&reply), ChatRole::User, "blue");

        assert_eq!(
            texts(db.chat_branch(&red_done).unwrap()),
            ["a fox", "fox", "red", "red fox"]
        );
        assert_eq!(
            texts(db.chat_branch(&blue).unwrap()),
            ["a fox", "fox", "blue"]
        );
        assert_eq!(texts(db.chat_branch(&first).unwrap()), ["a fox"]);
        assert!(db.chat_branch("gone").unwrap().is_empty());
    }

    #[test]
    fn siblings_are_ordered_by_time_then_write_order() {
        let t = temp_db();
        let db = &t.db;
        let thread = db.create_chat_thread("", "{}").unwrap();
        let other = db.create_chat_thread("", "{}").unwrap();
        let first = say(db, &thread.id, None, ChatRole::User, "first");
        let retry_b = say(db, &thread.id, None, ChatRole::User, "retry b");
        say(db, &other.id, None, ChatRole::User, "other thread");
        let parent = say(db, &thread.id, Some(&first), ChatRole::Assistant, "reply");
        let late = say(db, &thread.id, Some(&parent), ChatRole::User, "late");
        let early = say(db, &thread.id, Some(&parent), ChatRole::User, "early");
        let tie_a = say(db, &thread.id, Some(&parent), ChatRole::User, "tie a");
        let tie_b = say(db, &thread.id, Some(&parent), ChatRole::User, "tie b");
        set_created(db, &late, 30);
        set_created(db, &early, 10);
        set_created(db, &tie_a, 20);
        set_created(db, &tie_b, 20);
        set_created(db, &first, 5);
        set_created(db, &retry_b, 5);

        let want = ["early", "tie a", "tie b", "late"];
        assert_eq!(texts(db.chat_siblings(&tie_b).unwrap()), want);
        assert_eq!(texts(db.chat_siblings(&late).unwrap()), want);
        // First messages are siblings of each other, only within their thread.
        assert_eq!(
            texts(db.chat_siblings(&retry_b).unwrap()),
            ["first", "retry b"]
        );
        assert_eq!(texts(db.chat_siblings(&parent).unwrap()), ["reply"]);
        assert!(db.chat_siblings("gone").unwrap().is_empty());

        // The same groups and order, for the whole thread at once.
        let versions = db.chat_versions(&thread.id).unwrap();
        assert_eq!(versions[&Some(parent.clone())], [early, tie_a, tie_b, late]);
        assert_eq!(versions[&None], [first.clone(), retry_b]);
        assert_eq!(versions[&Some(first)], [parent]);
        assert_eq!(versions.len(), 3, "only this thread's messages");
        assert!(db.chat_versions("gone").unwrap().is_empty());
    }

    #[test]
    fn deleting_a_branch_keeps_the_rest_and_moves_the_head_to_its_parent() {
        let t = temp_db();
        let db = &t.db;
        let thread = db.create_chat_thread("", "{}").unwrap();
        let first = say(db, &thread.id, None, ChatRole::User, "a fox");
        let reply = say(db, &thread.id, Some(&first), ChatRole::Assistant, "fox");
        let red = say(db, &thread.id, Some(&reply), ChatRole::User, "red");
        let red_done = say(db, &thread.id, Some(&red), ChatRole::Assistant, "red fox");
        let blue = say(db, &thread.id, Some(&reply), ChatRole::User, "blue");
        let mask = db
            .add_chat_asset(
                &red_done,
                AssetRole::ChangeMask,
                None,
                Some(&db.root.resolve("chat/t/mask.png")),
                "{}",
            )
            .unwrap();
        db.set_chat_head(&thread.id, Some(&red_done)).unwrap();

        assert_eq!(
            texts(db.chat_subtree(&reply).unwrap()),
            ["fox", "red", "blue", "red fox"]
        );
        let removed = db.delete_chat_subtree(&red).unwrap();
        assert_eq!(removed, vec![mask]);
        assert_eq!(
            texts(db.chat_subtree(&first).unwrap()),
            ["a fox", "fox", "blue"]
        );
        assert_eq!(
            db.get_chat_thread(&thread.id)
                .unwrap()
                .unwrap()
                .head_message_id,
            Some(reply.clone()),
            "the head was in the branch, so it moves up to the branch's parent"
        );
        // A head outside the branch stays where it is.
        db.set_chat_head(&thread.id, Some(&blue)).unwrap();
        db.delete_chat_subtree(&red_done).unwrap();
        assert_eq!(
            db.get_chat_thread(&thread.id)
                .unwrap()
                .unwrap()
                .head_message_id,
            Some(blue)
        );
        assert_eq!(count(db, "chat_message_assets"), 0);
        assert!(db.delete_chat_subtree("gone").unwrap().is_empty());
    }

    /// A chain of `n` messages in a new thread, its head on the last one. Returns the thread
    /// and the first message.
    fn chain(db: &Db, n: usize) -> (String, String) {
        let thread = db.create_chat_thread("", "{}").unwrap().id;
        let first = say(db, &thread, None, ChatRole::User, "0");
        let mut last = first.clone();
        for i in 1..n {
            let role = if i % 2 == 0 {
                ChatRole::User
            } else {
                ChatRole::Assistant
            };
            last = say(db, &thread, Some(&last), role, &i.to_string());
        }
        db.set_chat_head(&thread, Some(&last)).unwrap();
        (thread, first)
    }

    /// SQLite stops nested cascades at 1000 levels, which is why `parent_id` has none.
    #[test]
    fn a_3000_message_branch_deletes_in_one_go() {
        let t = temp_db();
        let db = &t.db;
        let (thread, first) = chain(db, 3000);
        let head = db
            .get_chat_thread(&thread)
            .unwrap()
            .unwrap()
            .head_message_id
            .unwrap();
        assert_eq!(db.chat_branch(&head).unwrap().len(), 3000);

        db.delete_chat_subtree(&first).unwrap();
        assert_eq!(count(db, "chat_messages"), 0);
        assert_eq!(
            db.get_chat_thread(&thread)
                .unwrap()
                .unwrap()
                .head_message_id,
            None
        );

        // Deleting a whole thread cascades through a long chain too.
        let (thread, _) = chain(db, 3000);
        assert!(db.delete_chat_thread(&thread).unwrap());
        assert_eq!(count(db, "chat_messages"), 0);
    }

    #[test]
    fn deleting_a_thread_removes_its_rows_but_keeps_gallery_pictures_and_jobs() {
        let t = temp_db();
        let db = &t.db;
        let thread = db.create_chat_thread("", "{}").unwrap();
        let kept = db.create_chat_thread("", "{}").unwrap();
        let ask = say(db, &thread.id, None, ChatRole::User, "a fox");
        let reply = say(db, &thread.id, Some(&ask), ChatRole::Assistant, "fox");
        let other = say(db, &kept.id, None, ChatRole::User, "kept");
        let picture = db
            .add_gallery_item(None, r"C:\lib\gallery\a.png", None, "{}")
            .unwrap();
        let job = db.create_job(JobKind::Generate, "{}").unwrap();
        db.add_chat_asset(&reply, AssetRole::Output, Some(&picture.id), None, "{}")
            .unwrap();
        db.add_chat_asset(&other, AssetRole::Input, Some(&picture.id), None, "{}")
            .unwrap();
        db.add_chat_turn_job(&reply, &job.id).unwrap();
        db.set_chat_head(&thread.id, Some(&reply)).unwrap();

        assert!(db.delete_chat_thread(&thread.id).unwrap());

        assert_eq!(db.get_chat_message(&ask).unwrap(), None);
        assert_eq!(db.get_chat_message(&reply).unwrap(), None);
        assert!(db.list_chat_assets(&reply).unwrap().is_empty());
        assert!(db.list_chat_turn_jobs(&reply).unwrap().is_empty());
        assert_eq!(db.chat_message_for_job(&job.id).unwrap(), None);
        assert!(db.get_gallery_item(&picture.id).unwrap().is_some());
        assert_eq!(db.list_jobs().unwrap().len(), 1);
        // The other thread is untouched.
        assert_eq!(db.list_chat_assets(&other).unwrap().len(), 1);
        assert_eq!(count(db, "chat_messages"), 1);
    }

    #[test]
    fn assets_and_turn_jobs_number_themselves_and_follow_deletes_elsewhere() {
        let t = temp_db();
        let db = &t.db;
        let thread = db.create_chat_thread("", "{}").unwrap();
        let ask = say(db, &thread.id, None, ChatRole::User, "a fox");
        let reply = say(db, &thread.id, Some(&ask), ChatRole::Assistant, "fox");
        let picture = db
            .add_gallery_item(None, r"C:\lib\gallery\a.png", None, "{}")
            .unwrap();
        let file = db.root.resolve(&format!("chat/{}/raw.png", thread.id));
        let first = db
            .add_chat_asset(&reply, AssetRole::Output, Some(&picture.id), None, "{}")
            .unwrap();
        let raw = db
            .add_chat_asset(&reply, AssetRole::RawEdit, None, Some(&file), r#"{"w":1}"#)
            .unwrap();
        assert_eq!((first.idx, raw.idx), (0, 1));
        // Stored relative to the library, read back whole.
        let stored: String = db
            .conn
            .query_row(
                "SELECT path FROM chat_message_assets WHERE idx = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, format!("chat/{}/raw.png", thread.id));
        assert_eq!(db.list_chat_assets(&reply).unwrap(), vec![first, raw]);

        let llm = db.create_job(JobKind::PromptTools, "{}").unwrap();
        let edit = db.create_job(JobKind::Generate, "{}").unwrap();
        db.add_chat_turn_job(&reply, &llm.id).unwrap();
        let step = db.add_chat_turn_job(&reply, &edit.id).unwrap();
        assert_eq!(step.step, 1);
        assert_eq!(
            db.chat_message_for_job(&edit.id).unwrap().map(|m| m.id),
            Some(reply.clone())
        );
        assert_eq!(db.chat_message_for_job("other").unwrap(), None);

        // Deleting the gallery picture or the History entry unlinks them, never fails.
        db.delete_gallery_items(std::slice::from_ref(&picture.id))
            .unwrap();
        crate::db::job_tests::walk(db, &llm.id, &[JobStatus::Running, JobStatus::Completed]);
        assert!(db.delete_history_job(&llm.id, false).unwrap().is_some());
        assert_eq!(
            db.list_chat_assets(&reply).unwrap()[0].gallery_item_id,
            None
        );
        let jobs = db.list_chat_turn_jobs(&reply).unwrap();
        assert_eq!(jobs[0].job_id, None);
        assert_eq!(jobs[1].job_id.as_deref(), Some(edit.id.as_str()));
    }

    #[test]
    fn unfinished_lists_only_pending_and_running_turns() {
        let t = temp_db();
        let db = &t.db;
        let thread = db.create_chat_thread("", "{}").unwrap();
        for status in [
            ChatStatus::Pending,
            ChatStatus::Done,
            ChatStatus::Running,
            ChatStatus::Failed,
            ChatStatus::Cancelled,
            ChatStatus::Interrupted,
        ] {
            db.insert_chat_message(&NewChatMessage {
                thread_id: &thread.id,
                parent_id: None,
                role: ChatRole::Assistant,
                status,
                content: status.as_str(),
                parts_json: "[]",
            })
            .unwrap();
        }
        assert_eq!(
            texts(db.unfinished_chat_messages().unwrap()),
            ["pending", "running"]
        );
    }

    #[test]
    fn stored_enums_read_back_and_unknown_text_is_handled() {
        for role in [ChatRole::User, ChatRole::Assistant, ChatRole::Tool] {
            assert_eq!(ChatRole::parse(role.as_str()), Some(role));
        }
        for role in [
            AssetRole::Input,
            AssetRole::Output,
            AssetRole::Mask,
            AssetRole::ChangeMask,
            AssetRole::RawEdit,
        ] {
            assert_eq!(AssetRole::parse(role.as_str()), Some(role));
            // The screens get the same text the DB holds.
            assert_eq!(
                serde_json::to_value(role).unwrap(),
                serde_json::json!(role.as_str())
            );
        }
        for status in [
            ChatStatus::Pending,
            ChatStatus::Running,
            ChatStatus::Done,
            ChatStatus::Failed,
            ChatStatus::Cancelled,
            ChatStatus::Interrupted,
        ] {
            assert_eq!(ChatStatus::parse(status.as_str()), status);
        }
        assert_eq!(ChatRole::parse("system"), None);
        assert_eq!(ChatStatus::parse("waiting"), ChatStatus::Failed);

        // A role no build wrote is a read error, not a guess.
        let t = temp_db();
        let db = &t.db;
        let thread = db.create_chat_thread("", "{}").unwrap();
        let id = say(db, &thread.id, None, ChatRole::User, "hi");
        db.conn
            .execute("UPDATE chat_messages SET role = 'system'", [])
            .unwrap();
        let err = db.get_chat_message(&id).unwrap_err();
        assert!(err.contains("unknown ChatRole value: system"), "{err}");
    }
}
