//! Chat threads apart from the turn loop: the chat folder, the thread's settings, reading a
//! thread's branch, switching branches and deleting.
//!
//! Each thread has a folder, `{library}/chat/<thread>/`, for the files it keeps outside the
//! gallery: copies of the pictures and masks it reads (`inputs/`), and the change masks and
//! raw edits of "keep untouched areas" (`generate::keep_untouched`). It is never under
//! `gallery/`, so the gallery rescan (`gallery_record::find_unlisted`) never lists those
//! files as pictures, and never under `prompt-tools/`, so the upload sweep never deletes
//! them. Why inputs are copied
//! rather than kept as uploads: `docs/adr/0003-chat-input-storage.md`.
//!
//! The rows are in `db/chat.rs`; this module adds the files and the view the screens read.
//! Pictures a thread made are ordinary gallery rows and outlive it.

use super::choice::picker;
use crate::blueprints::Blueprint;
use crate::db::{AssetRole, ChatAsset, ChatMessage, ChatThread, Db, GalleryItem};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use uuid::Uuid;

/// The chat folder's name under the library.
pub(crate) const CHAT_DIR: &str = "chat";

/// The folder under a thread's folder holding its copied inputs and masks.
const INPUTS_DIR: &str = "inputs";

/// Longest thread title made from a first message, in characters (before the ellipsis).
const TITLE_MAX_CHARS: usize = 60;

/// Said when a thread asked for is gone.
pub(crate) const THREAD_GONE: &str = "That chat thread no longer exists.";

/// Said when a message asked for is gone.
pub(crate) const MESSAGE_GONE: &str = "That chat message no longer exists.";

/// The setting that holds Chat's thinking switch, for every thread (decision 7):
/// `"true"` or `"false"`. Unset means on.
pub(crate) const SETTING_CHAT_THINKING: &str = "chat_thinking";

/// The setting that holds the last model picked in Chat's composer (#494): the Blueprint id
/// a new thread starts with, while it can still edit ([`new_thread_blueprint`]).
pub(crate) const SETTING_CHAT_BLUEPRINT: &str = "chat_blueprint";

/// A thread's settings (`chat_threads.settings_json`), stored as
/// `{"blueprintId": "…" | null, "keepUntouched": true | false}`. A field the stored JSON
/// lacks (a thread an older build made, or `{}`) takes its default, and JSON that can't be
/// read gives all the defaults ([`Self::parse`]). The screens always get every field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatThreadSettings {
    /// The Blueprint the thread makes and edits pictures with: the one picked in the
    /// composer, else the one it started with (the last model picked in Chat while it can
    /// edit, else the Image tab's when it can, else the first that can). `None` when there
    /// was none; the agent then picks one.
    pub blueprint_id: Option<String>,
    /// Run "keep untouched areas" after each Edit. On by default.
    pub keep_untouched: bool,
}

impl Default for ChatThreadSettings {
    fn default() -> Self {
        Self {
            blueprint_id: None,
            keep_untouched: true,
        }
    }
}

/// [`ChatThreadSettings`] as read from the DB: every field may be missing. Kept apart so the
/// exported type has no optional fields.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct StoredSettings {
    blueprint_id: Option<String>,
    keep_untouched: bool,
}

impl Default for StoredSettings {
    fn default() -> Self {
        let ChatThreadSettings {
            blueprint_id,
            keep_untouched,
        } = ChatThreadSettings::default();
        Self {
            blueprint_id,
            keep_untouched,
        }
    }
}

impl ChatThreadSettings {
    /// Read stored settings; missing fields, or JSON that can't be read, take the defaults.
    pub fn parse(json: &str) -> Self {
        match serde_json::from_str::<StoredSettings>(json) {
            Ok(stored) => Self {
                blueprint_id: stored.blueprint_id,
                keep_untouched: stored.keep_untouched,
            },
            Err(e) => {
                log::warn!("chat thread settings unreadable, using the defaults: {e}");
                Self::default()
            }
        }
    }

    /// The settings as stored.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

/// One picture a message lists, as the screens show it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatAssetView {
    /// Its place in the message's list, from 0.
    pub idx: u32,
    /// What it is to the message.
    pub role: AssetRole,
    /// Its gallery row, while the picture is in the gallery.
    pub gallery_item: Option<GalleryItem>,
    /// Its file, for one outside the gallery (a copied input, a mask).
    pub path: Option<String>,
    /// Anything else about it, as JSON.
    pub meta_json: String,
    /// Nothing is left to show: its gallery picture was deleted, or its file is gone. The
    /// screens show a "This picture was deleted" placeholder.
    pub deleted: bool,
}

/// One message of the branch on screen.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageView {
    /// The message.
    pub message: ChatMessage,
    /// Its place among its versions (the messages with the same parent), from 0, oldest
    /// first: the `‹ 2 / 3 ›` switcher shows `sibling_index + 1`.
    pub sibling_index: u32,
    /// How many versions there are, itself included.
    pub sibling_count: u32,
    /// Every version's id, oldest first, so `sibling_ids[sibling_index]` is this message:
    /// the switcher shows the one before or after it with `chat_switch_branch`.
    pub sibling_ids: Vec<String>,
    /// The pictures it lists, in order.
    pub assets: Vec<ChatAssetView>,
}

/// A thread with the branch on screen, as `chat_get_thread` returns it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatThreadView {
    /// The thread's row.
    pub thread: ChatThread,
    /// Its settings, read from `thread.settings_json`.
    pub settings: ChatThreadSettings,
    /// The branch that ends at the thread's head, first message first. Empty before the
    /// first message.
    pub messages: Vec<ChatMessageView>,
}

/// True for a thread id the app makes (a uuid), so it is safe as a folder name.
fn is_thread_id(id: &str) -> bool {
    id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') && Uuid::parse_str(id).is_ok()
}

/// `{library}/chat`.
fn chat_root(library: &Path) -> PathBuf {
    library.join(CHAT_DIR)
}

/// Thread `thread_id`'s folder, `{library}/chat/<thread>/`.
///
/// # Errors
/// When `thread_id` isn't a thread id the app makes.
pub(crate) fn thread_dir(library: &Path, thread_id: &str) -> Result<PathBuf, String> {
    if !is_thread_id(thread_id) {
        return Err(THREAD_GONE.into());
    }
    Ok(chat_root(library).join(thread_id))
}

/// `file` resolved (links followed), when it is a file directly in some thread's `inputs/`
/// folder in the library at `library`: a picture or mask a chat thread copied in, which a
/// generate or Select by name may read. `None` for anything else, or a file that is gone.
pub(crate) fn chat_input_file(library: &Path, file: &Path) -> Option<PathBuf> {
    let root = chat_root(library).canonicalize().ok()?;
    let resolved = file.canonicalize().ok()?;
    let inside: Vec<Component<'_>> = resolved.strip_prefix(&root).ok()?.components().collect();
    let [Component::Normal(thread), Component::Normal(dir), Component::Normal(_)] =
        inside.as_slice()
    else {
        return None;
    };
    let ok = *dir == INPUTS_DIR && thread.to_str().is_some_and(is_thread_id);
    (ok && resolved.is_file()).then_some(resolved)
}

/// Where `path` sits in thread `thread_id`'s `inputs/` folder, relative to the library
/// (`chat/<thread>/inputs/<file>`), whichever folder the library was in when `path` was
/// written down. A full path saved in gallery metadata keeps naming the old folder after the
/// library moves; this finds the same file in the library as it is now. `None` for a path
/// anywhere else. Only the text is read, never the disk.
pub(crate) fn thread_input_relative(thread_id: &str, path: &str) -> Option<String> {
    let names: Vec<&str> = path.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
    let [.., chat, thread, inputs, file] = names.as_slice() else {
        return None;
    };
    let ok = chat.eq_ignore_ascii_case(CHAT_DIR)
        && thread.eq_ignore_ascii_case(thread_id)
        && inputs.eq_ignore_ascii_case(INPUTS_DIR)
        && !matches!(*file, "." | "..");
    ok.then(|| format!("{CHAT_DIR}/{thread_id}/{INPUTS_DIR}/{file}"))
}

/// Copy the picture or mask at `src` into thread `thread_id`'s `inputs/` folder, named after
/// `role` (`input_<id>.png`, `mask_<id>.png`), and return the copy's path. The copy is what
/// the thread lists (`chat_message_assets.path`) and what its Jobs read, so it outlives the
/// upload sweep and the screens letting go of the upload.
///
/// # Errors
/// When `src` isn't a gallery image, an upload or a chat input, isn't a PNG, JPEG or WebP
/// image up to 50 MB, or the copy can't be written.
pub(crate) fn import_input(
    library: &Path,
    thread_id: &str,
    src: &Path,
    role: AssetRole,
) -> Result<PathBuf, String> {
    let src = crate::generate::allowed_input(library, src).ok_or_else(|| {
        "Chat can only use a gallery image or an image you dropped, pasted or picked.".to_string()
    })?;
    let len = fs::metadata(&src)
        .map_err(|_| "That picture is gone. Pick it again.".to_string())?
        .len();
    crate::image_bytes::check_size(usize::try_from(len).unwrap_or(usize::MAX))?;
    let bytes = fs::read(&src).map_err(|e| format!("couldn't read {}: {e}", src.display()))?;
    let ext = crate::image_bytes::image_extension(&bytes)?;
    let dir = thread_dir(library, thread_id)?.join(INPUTS_DIR);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!(
        "{}_{}.{ext}",
        role.as_str(),
        Uuid::new_v4().simple()
    ));
    fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The v1 thread title for a first user message: its words on one line, cut at a word
/// boundary to about [`TITLE_MAX_CHARS`] characters with an ellipsis. Empty for a message
/// with no words (a picture alone).
pub(crate) fn title_from_message(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= TITLE_MAX_CHARS {
        return words;
    }
    let cut: String = words.chars().take(TITLE_MAX_CHARS).collect();
    // Back up to the last whole word, unless that would drop more than half.
    let cut = match cut.rfind(' ') {
        Some(space) if space >= TITLE_MAX_CHARS / 2 => &cut[..space],
        _ => cut.as_str(),
    };
    format!("{}…", cut.trim_end())
}

/// Give thread `thread_id` its v1 title from its first user message `text`, unless it has
/// one already. Returns whether it changed.
///
/// # Errors
/// When the DB can't be written.
pub(crate) fn name_thread(db: &Db, thread_id: &str, text: &str) -> Result<bool, String> {
    let title = title_from_message(text);
    if title.is_empty() {
        return Ok(false);
    }
    db.set_chat_title_if_empty(thread_id, &title)
}

/// Whether the chat model thinks before it answers: Chat's thinking switch, on unless it
/// was turned off ([`SETTING_CHAT_THINKING`]).
///
/// # Errors
/// When the DB can't be read.
pub(crate) fn thinking(db: &Db) -> Result<bool, String> {
    Ok(db.get_setting(SETTING_CHAT_THINKING)?.as_deref() != Some("false"))
}

/// Turn Chat's thinking switch on or off, for every thread.
///
/// # Errors
/// When the DB can't be written.
pub(crate) fn set_thinking(db: &Db, on: bool) -> Result<(), String> {
    db.set_setting(SETTING_CHAT_THINKING, if on { "true" } else { "false" })
}

/// The last model picked in Chat's composer ([`SETTING_CHAT_BLUEPRINT`]); `None` before the
/// first pick.
///
/// # Errors
/// When the DB can't be read.
pub(crate) fn last_blueprint(db: &Db) -> Result<Option<String>, String> {
    Ok(db
        .get_setting(SETTING_CHAT_BLUEPRINT)?
        .filter(|id| !id.trim().is_empty()))
}

/// The Blueprint a new thread starts with ([`picker::new_thread_blueprint`]): the last model
/// picked in Chat, else the Image tab's (`image_tab`) when it can edit, else the first
/// installed one of `blueprints` that can.
///
/// # Errors
/// When the DB can't be read.
pub(crate) fn new_thread_blueprint(
    db: &Db,
    blueprints: &[Blueprint],
    image_tab: Option<&str>,
) -> Result<Option<String>, String> {
    let last = last_blueprint(db)?;
    Ok(picker::new_thread_blueprint(
        last.as_deref(),
        image_tab,
        blueprints,
    ))
}

/// Pick `blueprint_id` with the composer's Blueprint button: thread `thread_id` makes and edits
/// pictures with it from its next message on, and new threads start with it. With no
/// thread (`None`: no chat open) only new threads do. Its other settings stay.
///
/// # Errors
/// When the Blueprint isn't an installed image Blueprint of `blueprints` that can edit
/// ([`picker::check_pick`]), the thread is gone, or the DB can't be written.
pub(crate) fn set_thread_blueprint(
    db: &Db,
    thread_id: Option<&str>,
    blueprint_id: &str,
    blueprints: &[Blueprint],
) -> Result<(), String> {
    let bp = picker::check_pick(blueprint_id, blueprints)?;
    if let Some(thread_id) = thread_id {
        let thread = db.get_chat_thread(thread_id)?.ok_or(THREAD_GONE)?;
        let settings = ChatThreadSettings {
            blueprint_id: Some(bp.id.clone()),
            ..ChatThreadSettings::parse(&thread.settings_json)
        };
        if !db.set_chat_thread_settings(thread_id, &settings.to_json())? {
            return Err(THREAD_GONE.into());
        }
    }
    db.set_setting(SETTING_CHAT_BLUEPRINT, &bp.id)
}

/// Start an empty thread that makes pictures with `blueprint_id` (from
/// [`new_thread_blueprint`]), with the other settings at their defaults.
///
/// # Errors
/// When the DB can't be written.
pub(crate) fn create_thread(db: &Db, blueprint_id: Option<String>) -> Result<ChatThread, String> {
    let settings = ChatThreadSettings {
        blueprint_id: blueprint_id.filter(|id| !id.trim().is_empty()),
        ..ChatThreadSettings::default()
    };
    db.create_chat_thread("", &settings.to_json())
}

/// The threads the thread list shows (not archived), most recently active first.
///
/// # Errors
/// When the DB can't be read.
pub(crate) fn list_threads(db: &Db) -> Result<Vec<ChatThread>, String> {
    let mut threads = db.list_chat_threads()?;
    threads.retain(|t| !t.archived);
    Ok(threads)
}

/// `asset` as the screens show it: with its gallery row, or a placeholder once nothing is
/// left to show.
fn asset_view(db: &Db, asset: ChatAsset) -> Result<ChatAssetView, String> {
    let gallery_item = match &asset.gallery_item_id {
        Some(id) => db.get_gallery_item(id)?,
        None => None,
    };
    let file_there = asset
        .path
        .as_deref()
        .is_some_and(|path| Path::new(path).is_file());
    Ok(ChatAssetView {
        idx: asset.idx,
        role: asset.role,
        deleted: gallery_item.is_none() && !file_there,
        gallery_item,
        path: asset.path,
        meta_json: asset.meta_json,
    })
}

/// Thread `id` with the branch that ends at its head: each message with its place among its
/// versions and its pictures.
///
/// # Errors
/// When the thread is gone or the DB can't be read.
pub(crate) fn thread_view(db: &Db, id: &str) -> Result<ChatThreadView, String> {
    let thread = db.get_chat_thread(id)?.ok_or(THREAD_GONE)?;
    let branch = match &thread.head_message_id {
        Some(head) => db.chat_branch(head)?,
        None => Vec::new(),
    };
    // A branch has one message per parent, so each group is taken once.
    let mut versions = db.chat_versions(id)?;
    let messages = branch
        .into_iter()
        .map(|message| {
            let sibling_ids = versions
                .remove(&message.parent_id)
                .filter(|ids| ids.contains(&message.id))
                .unwrap_or_else(|| vec![message.id.clone()]);
            let sibling_index = sibling_ids
                .iter()
                .position(|sibling| *sibling == message.id)
                .unwrap_or(0);
            let assets = db
                .list_chat_assets(&message.id)?
                .into_iter()
                .map(|asset| asset_view(db, asset))
                .collect::<Result<_, _>>()?;
            Ok(ChatMessageView {
                message,
                sibling_index: u32::try_from(sibling_index).unwrap_or(u32::MAX),
                sibling_count: u32::try_from(sibling_ids.len()).unwrap_or(u32::MAX),
                sibling_ids,
                assets,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(ChatThreadView {
        settings: ChatThreadSettings::parse(&thread.settings_json),
        thread,
        messages,
    })
}

/// Show the version `message_id` of a message in thread `thread_id`: the head moves to the
/// newest message at or below it, so the branch on screen continues where that version's
/// latest work is. Returns the thread as it now reads.
///
/// # Errors
/// When the thread or message is gone, the message is in another thread, or the DB can't
/// be read or written.
pub(crate) fn switch_branch(
    db: &Db,
    thread_id: &str,
    message_id: &str,
) -> Result<ChatThreadView, String> {
    let leaf = db.chat_newest_leaf(message_id)?.ok_or(MESSAGE_GONE)?;
    db.set_chat_head(thread_id, Some(&leaf))?;
    thread_view(db, thread_id)
}

/// Lock the DB, in plain words when a panic poisoned it.
fn lock(db: &Mutex<Db>) -> Result<MutexGuard<'_, Db>, String> {
    db.lock().map_err(|e| e.to_string())
}

/// Delete thread `id`: its messages, their pictures' links and Job links, and its folder.
/// Gallery pictures and Jobs stay. The folder goes after the DB lock is let go. Returns
/// whether there was such a thread.
///
/// # Errors
/// When the DB can't be written. A folder that can't be deleted is logged, not an error:
/// the thread is gone either way.
pub(crate) fn delete_thread(db: &Mutex<Db>, library: &Path, id: &str) -> Result<bool, String> {
    let deleted = lock(db)?.delete_chat_thread(id)?;
    if let Ok(dir) = thread_dir(library, id) {
        match fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                log::warn!("couldn't delete {}: {e}", dir.display());
            }
            _ => {}
        }
    }
    Ok(deleted)
}

/// Delete message `message_id` and everything below it, with their files in its thread's
/// folder that no other message lists. Gallery pictures, uploads and Jobs stay. When the
/// head was in the branch, it moves to the branch's parent. Returns the thread's id.
///
/// # Errors
/// When the message is gone or the DB can't be written.
pub(crate) fn delete_branch(
    db: &Mutex<Db>,
    library: &Path,
    message_id: &str,
) -> Result<String, String> {
    let (thread_id, files) = {
        let db = lock(db)?;
        let message = db.get_chat_message(message_id)?.ok_or(MESSAGE_GONE)?;
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        for path in db
            .delete_chat_subtree(message_id)?
            .into_iter()
            .filter_map(|a| a.path)
        {
            if seen.insert(path.clone()) && !db.is_chat_asset_path_listed(&path)? {
                files.push(PathBuf::from(path));
            }
        }
        (message.thread_id, files)
    };
    let Ok(dir) = thread_dir(library, &thread_id).and_then(|dir| {
        dir.canonicalize()
            .map_err(|e| format!("{}: {e}", dir.display()))
    }) else {
        // No folder: nothing of the branch is on disk.
        return Ok(thread_id);
    };
    for file in files {
        // Only the thread's own files: an asset may name an upload or another file.
        let Some(resolved) = file.canonicalize().ok().filter(|f| f.starts_with(&dir)) else {
            continue;
        };
        if let Err(e) = fs::remove_file(&resolved) {
            log::warn!("couldn't delete {}: {e}", resolved.display());
        }
    }
    Ok(thread_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::{execute, shared_db_with, temp_db};
    use crate::db::{ChatRole, ChatStatus, NewChatMessage};
    use crate::image_bytes::tests::encoded;
    use image::ImageFormat;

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

    /// The contents of the branch on screen.
    fn texts(view: &ChatThreadView) -> Vec<&str> {
        view.messages
            .iter()
            .map(|m| m.message.content.as_str())
            .collect()
    }

    fn set_created(db: &Db, id: &str, at: i64) {
        execute(
            db,
            "UPDATE chat_messages SET created_at = ?1 WHERE id = ?2",
            rusqlite::params![at, id],
        );
    }

    /// A PNG at `rel` under `library`.
    fn png_at(library: &Path, rel: &str) -> PathBuf {
        let path = rel.split('/').fold(library.to_path_buf(), |p, c| p.join(c));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, encoded(ImageFormat::Png, 4, 4)).unwrap();
        path
    }

    #[test]
    fn settings_round_trip_and_missing_fields_take_the_defaults() {
        let settings = ChatThreadSettings {
            blueprint_id: Some("flux2-klein-4b".into()),
            keep_untouched: false,
        };
        assert_eq!(
            settings.to_json(),
            r#"{"blueprintId":"flux2-klein-4b","keepUntouched":false}"#
        );
        assert_eq!(ChatThreadSettings::parse(&settings.to_json()), settings);

        let defaults = ChatThreadSettings {
            blueprint_id: None,
            keep_untouched: true,
        };
        assert_eq!(ChatThreadSettings::parse("{}"), defaults);
        assert_eq!(ChatThreadSettings::default(), defaults);
        assert_eq!(
            ChatThreadSettings::parse(r#"{"blueprintId":"x"}"#),
            ChatThreadSettings {
                blueprint_id: Some("x".into()),
                keep_untouched: true
            }
        );
        // A field a newer build added is ignored; JSON that can't be read gives the defaults.
        assert!(!ChatThreadSettings::parse(r#"{"keepUntouched":false,"later":1}"#).keep_untouched);
        assert_eq!(ChatThreadSettings::parse("not json"), defaults);
    }

    #[test]
    fn a_new_thread_starts_from_the_image_tabs_blueprint() {
        let t = temp_db();
        let db = &t.db;
        let thread = create_thread(db, Some("sdxl-base".into())).unwrap();
        let view = thread_view(db, &thread.id).unwrap();
        assert_eq!(view.settings.blueprint_id.as_deref(), Some("sdxl-base"));
        assert!(view.settings.keep_untouched);
        assert!(view.messages.is_empty());
        assert_eq!(view.thread.title, "");

        let none = create_thread(db, Some("  ".into())).unwrap();
        assert_eq!(
            ChatThreadSettings::parse(&none.settings_json).blueprint_id,
            None
        );
        assert_eq!(thread_view(db, "gone").unwrap_err(), THREAD_GONE);
    }

    /// Installed image Blueprints: `z-image-turbo` can't edit, the two others can.
    fn picker_blueprints() -> Vec<Blueprint> {
        use crate::chat::choice::test_blueprint;
        vec![
            test_blueprint("z-image-turbo", "z-image", "txt2img"),
            test_blueprint("flux2-klein-4b", "flux2", "txt2img"),
            test_blueprint("qwen-image-edit-2511", "qwen-image", "edit"),
        ]
    }

    #[test]
    fn picking_a_model_saves_it_to_the_thread_and_for_new_threads() {
        let t = temp_db();
        let db = &t.db;
        let bps = picker_blueprints();
        let thread = create_thread(db, Some("flux2-klein-4b".into())).unwrap();
        let mut keep_off = ChatThreadSettings::parse(&thread.settings_json);
        keep_off.keep_untouched = false;
        db.set_chat_thread_settings(&thread.id, &keep_off.to_json())
            .unwrap();
        let listed_before = list_threads(db).unwrap();

        set_thread_blueprint(db, Some(&thread.id), "qwen-image-edit-2511", &bps).unwrap();
        let view = thread_view(db, &thread.id).unwrap();
        assert_eq!(
            view.settings,
            ChatThreadSettings {
                blueprint_id: Some("qwen-image-edit-2511".into()),
                // The other settings stay.
                keep_untouched: false,
            }
        );
        assert_eq!(
            last_blueprint(db).unwrap().as_deref(),
            Some("qwen-image-edit-2511")
        );
        // A setting isn't activity: the thread keeps its place in the list.
        assert_eq!(
            list_threads(db).unwrap()[0].updated_at,
            listed_before[0].updated_at
        );

        // With no chat open, only new threads take it.
        set_thread_blueprint(db, None, "flux2-klein-4b", &bps).unwrap();
        assert_eq!(
            last_blueprint(db).unwrap().as_deref(),
            Some("flux2-klein-4b")
        );
        assert_eq!(
            thread_view(db, &thread.id)
                .unwrap()
                .settings
                .blueprint_id
                .as_deref(),
            Some("qwen-image-edit-2511")
        );
    }

    #[test]
    fn a_pick_that_cant_edit_or_isnt_there_is_refused_and_nothing_changes() {
        let t = temp_db();
        let db = &t.db;
        let mut bps = picker_blueprints();
        bps[1].models_ready = 0;
        let thread = create_thread(db, Some("qwen-image-edit-2511".into())).unwrap();
        for (id, why) in [
            (
                "z-image-turbo",
                "z-image-turbo can't edit pictures, so Chat can't use it.",
            ),
            (
                "flux2-klein-4b",
                "flux2-klein-4b isn't installed yet. Install it first.",
            ),
            ("gone", picker::PICK_GONE),
        ] {
            assert_eq!(
                set_thread_blueprint(db, Some(&thread.id), id, &bps).unwrap_err(),
                why
            );
        }
        assert_eq!(
            thread_view(db, &thread.id)
                .unwrap()
                .settings
                .blueprint_id
                .as_deref(),
            Some("qwen-image-edit-2511")
        );
        assert_eq!(last_blueprint(db).unwrap(), None);
        assert_eq!(
            set_thread_blueprint(db, Some("gone"), "qwen-image-edit-2511", &bps).unwrap_err(),
            THREAD_GONE
        );
        assert_eq!(last_blueprint(db).unwrap(), None);
    }

    #[test]
    fn a_new_thread_starts_with_the_last_pick_while_it_can_edit() {
        let t = temp_db();
        let db = &t.db;
        let mut bps = picker_blueprints();
        let start = |bps: &[Blueprint], image_tab| {
            let id = new_thread_blueprint(db, bps, image_tab).unwrap();
            let thread = create_thread(db, id).unwrap();
            ChatThreadSettings::parse(&thread.settings_json).blueprint_id
        };
        // No pick yet: the Image tab's when it can edit, else the first that can.
        assert_eq!(
            start(&bps, Some("qwen-image-edit-2511")).as_deref(),
            Some("qwen-image-edit-2511")
        );
        assert_eq!(
            start(&bps, Some("z-image-turbo")).as_deref(),
            Some("flux2-klein-4b")
        );
        // The last pick wins over the Image tab's.
        set_thread_blueprint(db, None, "qwen-image-edit-2511", &bps).unwrap();
        assert_eq!(
            start(&bps, Some("flux2-klein-4b")).as_deref(),
            Some("qwen-image-edit-2511")
        );
        // Uninstalled since: the Image tab's again.
        bps[2].models_ready = 0;
        assert_eq!(
            start(&bps, Some("flux2-klein-4b")).as_deref(),
            Some("flux2-klein-4b")
        );
    }

    #[test]
    fn thinking_is_on_until_turned_off_and_the_choice_persists() {
        let mut t = temp_db();
        assert!(thinking(&t.db).unwrap(), "decision 7: on by default");
        set_thinking(&t.db, false).unwrap();
        assert!(!thinking(&t.db).unwrap());
        // A library setting: still off after a restart.
        let dir = t.dir().to_path_buf();
        t.db.close_disk().unwrap();
        t.db = Db::open(&dir).unwrap();
        assert!(!thinking(&t.db).unwrap());
        set_thinking(&t.db, true).unwrap();
        assert!(thinking(&t.db).unwrap());
    }

    #[test]
    fn archived_threads_stay_out_of_the_list() {
        let t = temp_db();
        let db = &t.db;
        let kept = create_thread(db, None).unwrap();
        let archived = create_thread(db, None).unwrap();
        execute(
            db,
            "UPDATE chat_threads SET archived = 1 WHERE id = ?1",
            [&archived.id],
        );
        let ids: Vec<String> = list_threads(db)
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(ids, [kept.id]);
    }

    #[test]
    fn a_thread_is_named_after_its_first_user_message() {
        assert_eq!(
            title_from_message("  a fox\nin a   raincoat "),
            "a fox in a raincoat"
        );
        assert_eq!(title_from_message(" \n "), "");
        let long = "a watercolour fox in a yellow raincoat standing in the rain beside a red \
                    post box";
        let title = title_from_message(long);
        assert_eq!(
            title,
            "a watercolour fox in a yellow raincoat standing in the rain…"
        );
        assert!(title.chars().count() <= TITLE_MAX_CHARS + 1);
        // One long word is cut where it reaches the limit.
        let word = "x".repeat(80);
        assert_eq!(title_from_message(&word), format!("{}…", "x".repeat(60)));

        let t = temp_db();
        let db = &t.db;
        let thread = create_thread(db, None).unwrap();
        assert!(!name_thread(db, &thread.id, "   ").unwrap());
        assert!(name_thread(db, &thread.id, "a fox").unwrap());
        // Only the first message names it.
        assert!(!name_thread(db, &thread.id, "make it red").unwrap());
        assert_eq!(
            db.get_chat_thread(&thread.id).unwrap().unwrap().title,
            "a fox"
        );
    }

    #[test]
    fn the_view_shows_the_head_branch_with_each_messages_place_among_its_versions() {
        let t = temp_db();
        let db = &t.db;
        let thread = create_thread(db, None).unwrap().id;
        let first = say(db, &thread, None, ChatRole::User, "a fox");
        let reply = say(db, &thread, Some(&first), ChatRole::Assistant, "fox");
        let red = say(db, &thread, Some(&reply), ChatRole::User, "red");
        let red_done = say(db, &thread, Some(&red), ChatRole::Assistant, "red fox");
        let blue = say(db, &thread, Some(&reply), ChatRole::User, "blue");
        set_created(db, &red, 10);
        set_created(db, &blue, 20);
        db.set_chat_head(&thread, Some(&red_done)).unwrap();

        let view = thread_view(db, &thread).unwrap();
        assert_eq!(texts(&view), ["a fox", "fox", "red", "red fox"]);
        let places: Vec<(u32, u32)> = view
            .messages
            .iter()
            .map(|m| (m.sibling_index, m.sibling_count))
            .collect();
        assert_eq!(places, [(0, 1), (0, 1), (0, 2), (0, 1)]);
        // The switcher's ids: every version, oldest first; a message with one version is alone.
        assert_eq!(view.messages[2].sibling_ids, [red.clone(), blue.clone()]);
        assert_eq!(view.messages[0].sibling_ids, [first]);
        assert_eq!(view.messages[3].sibling_ids, [red_done]);

        db.set_chat_head(&thread, Some(&blue)).unwrap();
        let view = thread_view(db, &thread).unwrap();
        assert_eq!(texts(&view), ["a fox", "fox", "blue"]);
        assert_eq!(
            (
                view.messages[2].sibling_index,
                view.messages[2].sibling_count
            ),
            (1, 2)
        );
        assert_eq!(view.messages[2].sibling_ids, [red, blue]);
    }

    #[test]
    fn switching_branch_moves_the_head_to_the_newest_leaf_under_the_version() {
        let t = temp_db();
        let db = &t.db;
        let thread = create_thread(db, None).unwrap().id;
        let first = say(db, &thread, None, ChatRole::User, "a fox");
        let reply = say(db, &thread, Some(&first), ChatRole::Assistant, "fox");
        let red = say(db, &thread, Some(&reply), ChatRole::User, "red");
        let red_old = say(db, &thread, Some(&red), ChatRole::Assistant, "red fox 1");
        let red_new = say(db, &thread, Some(&red), ChatRole::Assistant, "red fox 2");
        let blue = say(db, &thread, Some(&reply), ChatRole::User, "blue");
        set_created(db, &red_old, 10);
        set_created(db, &red_new, 30);
        set_created(db, &blue, 20);
        db.set_chat_head(&thread, Some(&blue)).unwrap();

        let view = switch_branch(db, &thread, &red).unwrap();
        assert_eq!(texts(&view), ["a fox", "fox", "red", "red fox 2"]);
        assert_eq!(
            view.thread.head_message_id.as_deref(),
            Some(red_new.as_str())
        );
        // A version with nothing after it is its own leaf.
        let view = switch_branch(db, &thread, &blue).unwrap();
        assert_eq!(texts(&view), ["a fox", "fox", "blue"]);

        assert_eq!(
            switch_branch(db, &thread, "gone").unwrap_err(),
            MESSAGE_GONE
        );
        let other = create_thread(db, None).unwrap().id;
        let err = switch_branch(db, &other, &red).unwrap_err();
        assert!(err.contains("isn't in this chat thread"), "{err}");
    }

    #[test]
    fn a_message_whose_picture_was_deleted_reads_as_a_placeholder() {
        let t = temp_db();
        let db = &t.db;
        let thread = create_thread(db, None).unwrap().id;
        let ask = say(db, &thread, None, ChatRole::User, "a fox");
        let reply = say(db, &thread, Some(&ask), ChatRole::Assistant, "fox");
        let picture = db
            .add_gallery_item(None, r"C:\lib\gallery\a.png", None, "{}")
            .unwrap();
        db.add_chat_asset(&reply, AssetRole::Output, Some(&picture.id), None, "{}")
            .unwrap();
        db.set_chat_head(&thread, Some(&reply)).unwrap();

        let shown = &thread_view(db, &thread).unwrap().messages[1].assets[0];
        assert!(!shown.deleted);
        assert_eq!(
            shown.gallery_item.as_ref().map(|g| &g.id),
            Some(&picture.id)
        );

        db.delete_gallery_items(std::slice::from_ref(&picture.id))
            .unwrap();
        let view = thread_view(db, &thread).unwrap();
        let placeholder = &view.messages[1].assets[0];
        assert!(placeholder.deleted);
        assert!(placeholder.gallery_item.is_none());
        assert_eq!(placeholder.role, AssetRole::Output);
        // The message itself still reads.
        assert_eq!(texts(&view), ["a fox", "fox"]);
    }

    #[test]
    fn deleting_a_thread_removes_its_rows_and_folder_but_keeps_gallery_rows() {
        let (t, _) = shared_db_with(&[]);
        let library = t.dir().to_path_buf();
        let (thread, kept, picture) = {
            let db = t.db.lock().unwrap();
            let thread = create_thread(&db, None).unwrap().id;
            let kept = create_thread(&db, None).unwrap().id;
            let ask = say(&db, &thread, None, ChatRole::User, "a fox");
            let picture = db
                .add_gallery_item(None, r"C:\lib\gallery\a.png", None, "{}")
                .unwrap();
            db.add_chat_asset(&ask, AssetRole::Input, Some(&picture.id), None, "{}")
                .unwrap();
            (thread, kept, picture.id)
        };
        let input = png_at(&library, &format!("chat/{thread}/inputs/input_a.png"));
        let other = png_at(&library, &format!("chat/{kept}/inputs/input_b.png"));

        assert!(delete_thread(&t.db, &library, &thread).unwrap());
        assert!(!input.exists());
        assert!(!library.join(CHAT_DIR).join(&thread).exists());
        assert!(other.exists(), "another thread's folder stays");
        let db = t.db.lock().unwrap();
        assert_eq!(db.get_chat_thread(&thread).unwrap(), None);
        assert!(db.get_gallery_item(&picture).unwrap().is_some());
        drop(db);
        // Deleting it again, or a thread that never had a folder, is not an error.
        assert!(!delete_thread(&t.db, &library, &thread).unwrap());
        assert!(!delete_thread(&t.db, &library, "../gallery").unwrap());
    }

    #[test]
    fn deleting_a_branch_moves_the_head_and_leaves_the_sibling_branch_alone() {
        let (t, _) = shared_db_with(&[]);
        let library = t.dir().to_path_buf();
        let db = t.db.lock().unwrap();
        let thread = create_thread(&db, None).unwrap().id;
        let first = say(&db, &thread, None, ChatRole::User, "a fox");
        let reply = say(&db, &thread, Some(&first), ChatRole::Assistant, "fox");
        let red = say(&db, &thread, Some(&reply), ChatRole::User, "red");
        let red_done = say(&db, &thread, Some(&red), ChatRole::Assistant, "red fox");
        let blue = say(&db, &thread, Some(&reply), ChatRole::User, "blue");
        let blue_done = say(&db, &thread, Some(&blue), ChatRole::Assistant, "blue fox");
        let red_mask = png_at(&library, &format!("chat/{thread}/inputs/mask_red.png"));
        let shared = png_at(&library, &format!("chat/{thread}/inputs/input_shared.png"));
        let blue_mask = png_at(&library, &format!("chat/{thread}/inputs/mask_blue.png"));
        let upload = png_at(&library, "prompt-tools/upload_a.png");
        let picture = db
            .add_gallery_item(None, r"C:\lib\gallery\a.png", None, "{}")
            .unwrap();
        let path = |p: &Path| p.to_string_lossy().into_owned();
        db.add_chat_asset(
            &red_done,
            AssetRole::Mask,
            None,
            Some(&path(&red_mask)),
            "{}",
        )
        .unwrap();
        db.add_chat_asset(&red, AssetRole::Input, None, Some(&path(&shared)), "{}")
            .unwrap();
        db.add_chat_asset(&red, AssetRole::Input, None, Some(&path(&upload)), "{}")
            .unwrap();
        db.add_chat_asset(&red_done, AssetRole::Output, Some(&picture.id), None, "{}")
            .unwrap();
        db.add_chat_asset(&blue, AssetRole::Input, None, Some(&path(&shared)), "{}")
            .unwrap();
        db.add_chat_asset(
            &blue_done,
            AssetRole::Mask,
            None,
            Some(&path(&blue_mask)),
            "{}",
        )
        .unwrap();
        db.set_chat_head(&thread, Some(&red_done)).unwrap();
        drop(db);

        assert_eq!(delete_branch(&t.db, &library, &red).unwrap(), thread);

        let db = t.db.lock().unwrap();
        let view = thread_view(&db, &thread).unwrap();
        assert_eq!(view.thread.head_message_id.as_deref(), Some(reply.as_str()));
        assert_eq!(texts(&view), ["a fox", "fox"]);
        assert!(!red_mask.exists(), "the branch's own file goes");
        assert!(shared.exists(), "a file the sibling branch lists stays");
        assert!(upload.exists(), "an upload is never deleted by a chat");
        assert!(db.get_gallery_item(&picture.id).unwrap().is_some());
        // The sibling branch is untouched.
        let view = switch_branch(&db, &thread, &blue).unwrap();
        assert_eq!(texts(&view), ["a fox", "fox", "blue", "blue fox"]);
        assert_eq!(view.messages[2].sibling_count, 1);
        assert!(!view.messages[2].assets[0].deleted);
        assert!(blue_mask.exists());
        drop(db);
        assert_eq!(
            delete_branch(&t.db, &library, &red).unwrap_err(),
            MESSAGE_GONE
        );
    }

    #[test]
    fn chat_inputs_pass_the_input_check_and_other_files_do_not() {
        let t = temp_db();
        let library = t.dir().to_path_buf();
        let thread = Uuid::new_v4().to_string();
        let input = png_at(&library, &format!("chat/{thread}/inputs/input_a.png"));
        assert_eq!(
            chat_input_file(&library, &input),
            Some(input.canonicalize().unwrap())
        );
        for rel in [
            format!("chat/{thread}/raw_a.png"),
            format!("chat/{thread}/inputs/deeper/a.png"),
            "chat/not-a-thread/inputs/a.png".to_string(),
            "chat/a.png".to_string(),
            "elsewhere/inputs/a.png".to_string(),
        ] {
            let file = png_at(&library, &rel);
            assert_eq!(chat_input_file(&library, &file), None, "{rel}");
        }
        // A path that climbs out of the folder is judged by where it leads.
        let outside = png_at(&library, "secret.png");
        let climbing = library
            .join(CHAT_DIR)
            .join(&thread)
            .join(INPUTS_DIR)
            .join("..")
            .join("..")
            .join("..")
            .join("secret.png");
        assert!(climbing.is_file());
        assert_eq!(chat_input_file(&library, &climbing), None);
        assert_eq!(chat_input_file(&library, &outside), None);
        // Gone files don't pass.
        assert_eq!(
            chat_input_file(
                &library,
                &library.join(CHAT_DIR).join(&thread).join("x.png")
            ),
            None
        );
    }

    #[test]
    fn a_threads_input_is_known_by_its_place_in_any_library_folder() {
        let t = "0b8f2a8e-1d5c-4c7e-9a3b-2f6d8e1c4b5a";
        let want = Some(format!("chat/{t}/inputs/input_a.png"));
        for path in [
            format!(r"D:\Old Library\chat\{t}\inputs\input_a.png"),
            format!(r"\\?\C:\lib\CHAT\{t}\Inputs\input_a.png"),
            format!("/home/me/lib/chat/{t}/inputs/input_a.png"),
            format!("chat/{t}/inputs/input_a.png"),
        ] {
            assert_eq!(thread_input_relative(t, &path), want, "{path}");
        }
        for path in [
            // Another thread's input, a file outside `inputs/`, or no file at all.
            r"D:\lib\chat\1c4b5a0b-8f2a-4e1d-9c7e-9a3b2f6d8e1c\inputs\input_a.png".to_string(),
            format!(r"D:\lib\chat\{t}\input_a.png"),
            format!(r"D:\lib\chat\{t}\inputs\..\input_a.png"),
            format!(r"D:\lib\chat\{t}\inputs\.."),
            r"D:\lib\gallery\a.png".to_string(),
            String::new(),
        ] {
            assert_eq!(thread_input_relative(t, &path), None, "{path}");
        }
    }

    #[test]
    fn imported_inputs_and_masks_survive_the_upload_sweep_after_a_restart() {
        let t = temp_db();
        let db = &t.db;
        let library = t.dir().to_path_buf();
        let thread = create_thread(db, None).unwrap().id;
        let ask = say(db, &thread, None, ChatRole::User, "make the sky stormy");
        let dropped = png_at(&library, "prompt-tools/upload_dropped.png");
        let mask = png_at(&library, "prompt-tools/upload_mask.png");
        let input_copy = import_input(&library, &thread, &dropped, AssetRole::Input).unwrap();
        let mask_copy = import_input(&library, &thread, &mask, AssetRole::Mask).unwrap();
        let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name(&input_copy).starts_with("input_"));
        assert!(name(&mask_copy).starts_with("mask_"));
        for copy in [&input_copy, &mask_copy] {
            db.add_chat_asset(
                &ask,
                AssetRole::Input,
                None,
                Some(&copy.to_string_lossy()),
                "{}",
            )
            .unwrap();
        }
        db.set_chat_head(&thread, Some(&ask)).unwrap();

        // A restart: no job is queued and the Studio shows nothing, so the sweep deletes
        // every upload it finds.
        for file in crate::prompt_tools::unused_library_uploads(&library, &HashSet::new()) {
            fs::remove_file(file).unwrap();
        }
        assert!(
            !dropped.exists() && !mask.exists(),
            "the uploads were swept"
        );

        for copy in [&input_copy, &mask_copy] {
            assert!(copy.is_file());
            // Both a Vary (img2img, inpaint mask) and Select by name accept them.
            assert!(crate::generate::allowed_input(&library, copy).is_some());
        }
        let view = thread_view(db, &thread).unwrap();
        assert!(view.messages[0].assets.iter().all(|a| !a.deleted));
    }

    #[test]
    fn import_refuses_files_a_generate_may_not_read_and_non_images() {
        let t = temp_db();
        let library = t.dir().to_path_buf();
        let thread = Uuid::new_v4().to_string();
        let outside = png_at(&library, "secret.png");
        let err = import_input(&library, &thread, &outside, AssetRole::Input).unwrap_err();
        assert!(err.contains("Chat can only use"), "{err}");

        let upload = png_at(&library, "prompt-tools/upload_y.png");
        assert!(import_input(&library, "../gallery", &upload, AssetRole::Input).is_err());

        // A script named like an upload is judged by its bytes.
        let script = library.join("prompt-tools").join("upload_x.png");
        fs::write(&script, b"#!/bin/sh\n").unwrap();
        let err = import_input(&library, &thread, &script, AssetRole::Input).unwrap_err();
        assert!(err.contains("isn't a PNG"), "{err}");
        assert!(!library.join(CHAT_DIR).exists());
    }
}
