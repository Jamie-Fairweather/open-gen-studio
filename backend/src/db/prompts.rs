//! The prompt library: prompts the user generated with (the recent list) and the ones they
//! saved. One row per prompt and negative pair. A row is on the recent list while `used_at`
//! is set and saved while `saved_at` is set; a row with neither is deleted, so taking a
//! prompt off one list never takes it off the other.

use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{now_secs, Db};

/// Most prompts the recent list keeps. Older ones drop off as new ones are used; saved
/// prompts never do.
pub const PROMPT_HISTORY_MAX: u32 = 200;

/// Most prompts one `list_prompts` call returns.
pub const PROMPT_LIST_MAX: u32 = 500;

/// Which list of the prompt library to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PromptList {
    /// Prompts Generate was used with, most recently used first.
    Recent,
    /// Prompts the user saved, most recently saved first.
    Saved,
}

/// One prompt in the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptEntry {
    pub id: String,
    /// The prompt as typed, wildcards (`{red|blue}`) and all.
    pub prompt: String,
    /// The negative prompt sent with it; empty when none was.
    pub negative: String,
    /// When Generate last used it (unix seconds); `None` when it is only saved.
    pub used_at: Option<i64>,
    /// When it was saved (unix seconds); `None` when it is not saved.
    pub saved_at: Option<i64>,
}

const PROMPT_COLUMNS: &str = "id, prompt, negative, used_at, saved_at";

fn prompt_from_row(row: &Row<'_>) -> rusqlite::Result<PromptEntry> {
    Ok(PromptEntry {
        id: row.get(0)?,
        prompt: row.get(1)?,
        negative: row.get(2)?,
        used_at: row.get(3)?,
        saved_at: row.get(4)?,
    })
}

/// True when `entry` holds every word of `query`, in any order and any case.
fn matches_query(entry: &PromptEntry, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let text = format!("{}\n{}", entry.prompt, entry.negative).to_lowercase();
    words.iter().all(|word| text.contains(word.as_str()))
}

impl Db {
    /// Put a prompt Generate was used with at the top of the recent list (adding it the
    /// first time), then drop the oldest unsaved prompts past [`PROMPT_HISTORY_MAX`]. A blank
    /// prompt is not recorded.
    pub fn record_prompt(&self, prompt: &str, negative: &str) -> Result<(), String> {
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return Ok(());
        }
        let negative = negative.trim();
        let now = now_secs();
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO prompts (id, prompt, negative, used_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(prompt, negative) DO UPDATE SET used_at = excluded.used_at",
            params![uuid::Uuid::new_v4().to_string(), prompt, negative, now],
        )
        .map_err(|e| e.to_string())?;
        // Saved prompts stay on the recent list too; only the unsaved ones are capped.
        tx.execute(
            "DELETE FROM prompts WHERE saved_at IS NULL AND used_at IS NOT NULL AND rowid NOT IN (
               SELECT rowid FROM prompts WHERE saved_at IS NULL AND used_at IS NOT NULL
               ORDER BY used_at DESC, rowid DESC LIMIT ?1
             )",
            params![PROMPT_HISTORY_MAX],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    /// Up to `limit` prompts of `list`, newest first, holding every word of `query` (any
    /// order, any case; blank means all).
    pub fn list_prompts(
        &self,
        list: PromptList,
        query: &str,
        limit: u32,
    ) -> Result<Vec<PromptEntry>, String> {
        let (filter, order) = match list {
            PromptList::Recent => ("used_at IS NOT NULL", "used_at"),
            PromptList::Saved => ("saved_at IS NOT NULL", "saved_at"),
        };
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {PROMPT_COLUMNS} FROM prompts WHERE {filter}
                 ORDER BY {order} DESC, rowid DESC"
            ))
            .map_err(|e| e.to_string())?;
        // Both lists are small (the recent one is capped), so the words are matched here,
        // where case folding covers every script, not only ASCII as SQLite's `lower` does.
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let limit = limit.clamp(1, PROMPT_LIST_MAX) as usize;
        let mut out = Vec::new();
        let rows = stmt
            .query_map([], prompt_from_row)
            .map_err(|e| e.to_string())?;
        for row in rows {
            let entry = row.map_err(|e| e.to_string())?;
            if matches_query(&entry, &words) {
                out.push(entry);
                if out.len() == limit {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Save a prompt (adding it when it isn't in the library yet) and return its row. Saving
    /// one that is already saved keeps its first save time.
    pub fn save_prompt(&self, prompt: &str, negative: &str) -> Result<PromptEntry, String> {
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return Err("Write a prompt to save first.".into());
        }
        let negative = negative.trim();
        self.conn
            .execute(
                "INSERT INTO prompts (id, prompt, negative, saved_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(prompt, negative)
                   DO UPDATE SET saved_at = coalesce(saved_at, excluded.saved_at)",
                params![
                    uuid::Uuid::new_v4().to_string(),
                    prompt,
                    negative,
                    now_secs()
                ],
            )
            .map_err(|e| e.to_string())?;
        self.conn
            .query_row(
                &format!(
                    "SELECT {PROMPT_COLUMNS} FROM prompts WHERE prompt = ?1 AND negative = ?2"
                ),
                params![prompt, negative],
                prompt_from_row,
            )
            .map_err(|e| e.to_string())
    }

    /// Take a prompt off the saved list. It stays on the recent list if Generate used it.
    pub fn unsave_prompt(&self, id: &str) -> Result<(), String> {
        self.clear_prompt_list(id, "saved_at")
    }

    /// Take a prompt off the recent list. It stays on the saved list if it was saved.
    pub fn forget_prompt(&self, id: &str) -> Result<(), String> {
        self.clear_prompt_list(id, "used_at")
    }

    /// The prompt `id`, if the library still holds it.
    #[cfg(test)]
    pub fn get_prompt(&self, id: &str) -> Result<Option<PromptEntry>, String> {
        use rusqlite::OptionalExtension;
        self.conn
            .query_row(
                &format!("SELECT {PROMPT_COLUMNS} FROM prompts WHERE id = ?1"),
                params![id],
                prompt_from_row,
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Clear `column` (`used_at` or `saved_at`) on row `id`, deleting the row once it is on
    /// neither list.
    fn clear_prompt_list(&self, id: &str, column: &str) -> Result<(), String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        tx.execute(
            &format!("UPDATE prompts SET {column} = NULL WHERE id = ?1"),
            params![id],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM prompts WHERE id = ?1 AND used_at IS NULL AND saved_at IS NULL",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::temp_db;

    fn prompts(db: &Db, list: PromptList, query: &str) -> Vec<String> {
        db.list_prompts(list, query, PROMPT_LIST_MAX)
            .unwrap()
            .into_iter()
            .map(|e| e.prompt)
            .collect()
    }

    /// Make `prompt`'s `used_at` `secs`, so tests can order rows without sleeping.
    fn set_used_at(db: &Db, prompt: &str, secs: i64) {
        db.conn
            .execute(
                "UPDATE prompts SET used_at = ?1 WHERE prompt = ?2",
                params![secs, prompt],
            )
            .unwrap();
    }

    #[test]
    fn generating_records_each_prompt_once_newest_first() {
        let t = temp_db();
        t.db.record_prompt("a fox", "").unwrap();
        set_used_at(&t.db, "a fox", 10);
        t.db.record_prompt("  a cat  ", "blurry").unwrap();
        set_used_at(&t.db, "a cat", 20);
        // Used again: moves up, never listed twice.
        t.db.record_prompt("a fox", "").unwrap();
        assert_eq!(
            prompts(&t.db, PromptList::Recent, ""),
            vec!["a fox", "a cat"]
        );
        // The same words with another negative are another prompt.
        t.db.record_prompt("a fox", "rain").unwrap();
        assert_eq!(prompts(&t.db, PromptList::Recent, "").len(), 3);
        // Blank prompts are not recorded.
        t.db.record_prompt("   ", "x").unwrap();
        assert_eq!(prompts(&t.db, PromptList::Recent, "").len(), 3);
        let cat = &t.db.list_prompts(PromptList::Recent, "cat", 10).unwrap()[0];
        assert_eq!(
            (cat.prompt.as_str(), cat.negative.as_str()),
            ("a cat", "blurry")
        );
        assert!(prompts(&t.db, PromptList::Saved, "").is_empty());
    }

    #[test]
    fn search_matches_every_word_in_any_order_and_case() {
        let t = temp_db();
        t.db.record_prompt("A Red Car at night", "").unwrap();
        t.db.record_prompt("a blue car", "red").unwrap();
        t.db.record_prompt("Café au lait, ÉTÉ", "").unwrap();
        assert_eq!(prompts(&t.db, PromptList::Recent, "car RED").len(), 2);
        assert_eq!(
            prompts(&t.db, PromptList::Recent, "night car"),
            vec!["A Red Car at night"]
        );
        // Case folding covers more than ASCII.
        assert_eq!(
            prompts(&t.db, PromptList::Recent, "été CAFÉ"),
            vec!["Café au lait, ÉTÉ"]
        );
        assert!(prompts(&t.db, PromptList::Recent, "boat").is_empty());
    }

    #[test]
    fn the_recent_list_is_capped_but_saved_prompts_stay() {
        let t = temp_db();
        t.db.record_prompt("keep me", "").unwrap();
        t.db.save_prompt("keep me", "").unwrap();
        set_used_at(&t.db, "keep me", 1);
        for i in 0..PROMPT_HISTORY_MAX + 5 {
            t.db.record_prompt(&format!("prompt {i}"), "").unwrap();
            set_used_at(&t.db, &format!("prompt {i}"), 100 + i64::from(i));
        }
        let recent = prompts(&t.db, PromptList::Recent, "");
        // The cap counts unsaved prompts; the saved one is listed on top of them.
        assert_eq!(recent.len(), PROMPT_HISTORY_MAX as usize + 1);
        assert!(recent.contains(&"keep me".to_string()));
        assert!(!recent.contains(&"prompt 0".to_string()));
        assert!(recent.contains(&format!("prompt {}", PROMPT_HISTORY_MAX + 4)));
        assert_eq!(prompts(&t.db, PromptList::Saved, ""), vec!["keep me"]);
    }

    #[test]
    fn saving_and_unsaving_leave_the_recent_list_alone() {
        let t = temp_db();
        t.db.record_prompt("used", "").unwrap();
        let used = t.db.save_prompt("used", "").unwrap();
        assert!(used.used_at.is_some() && used.saved_at.is_some());
        // Saved without ever generating: saved, not recent.
        let typed = t.db.save_prompt(" typed ", "n").unwrap();
        assert_eq!((typed.prompt.as_str(), typed.used_at), ("typed", None));
        assert_eq!(prompts(&t.db, PromptList::Saved, "").len(), 2);
        assert_eq!(prompts(&t.db, PromptList::Recent, ""), vec!["used"]);
        // Saving again keeps the row and its first save time.
        let again = t.db.save_prompt("typed", "n").unwrap();
        assert_eq!(again, typed);

        t.db.unsave_prompt(&used.id).unwrap();
        assert_eq!(prompts(&t.db, PromptList::Recent, ""), vec!["used"]);
        // On neither list any more: gone.
        t.db.unsave_prompt(&typed.id).unwrap();
        assert_eq!(t.db.get_prompt(&typed.id).unwrap(), None);
        assert!(prompts(&t.db, PromptList::Saved, "").is_empty());
        assert_eq!(
            t.db.save_prompt("  ", "").unwrap_err(),
            "Write a prompt to save first."
        );
    }

    #[test]
    fn forgetting_a_recent_prompt_keeps_it_saved() {
        let t = temp_db();
        t.db.record_prompt("saved", "").unwrap();
        let saved = t.db.save_prompt("saved", "").unwrap();
        t.db.record_prompt("plain", "").unwrap();
        let plain = t.db.list_prompts(PromptList::Recent, "plain", 1).unwrap()[0].clone();

        t.db.forget_prompt(&saved.id).unwrap();
        t.db.forget_prompt(&plain.id).unwrap();
        assert!(prompts(&t.db, PromptList::Recent, "").is_empty());
        assert_eq!(prompts(&t.db, PromptList::Saved, ""), vec!["saved"]);
        assert_eq!(t.db.get_prompt(&plain.id).unwrap(), None);
        // Generating with it again puts it back on the recent list, still saved.
        t.db.record_prompt("saved", "").unwrap();
        let back = t.db.get_prompt(&saved.id).unwrap().unwrap();
        assert!(back.used_at.is_some() && back.saved_at == saved.saved_at);
        // Unknown ids are a no-op.
        t.db.forget_prompt("nope").unwrap();
        t.db.unsave_prompt("nope").unwrap();
    }

    #[test]
    fn limit_is_clamped() {
        let t = temp_db();
        for i in 0..3 {
            t.db.record_prompt(&format!("p{i}"), "").unwrap();
        }
        assert_eq!(
            t.db.list_prompts(PromptList::Recent, "", 0).unwrap().len(),
            1
        );
        assert_eq!(
            t.db.list_prompts(PromptList::Recent, "", 2).unwrap().len(),
            2
        );
    }
}
