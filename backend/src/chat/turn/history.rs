//! A chat branch as the agent reads it: its conversation turns, its picture handles, and
//! where each handle's file is.
//!
//! Handles are numbered by walking the branch from its first message: each message's input
//! and output pictures in the order they were listed (`chat_message_assets.idx`). Masks,
//! change masks and raw edits get no handle. A turn adds the pictures it makes the same way
//! ([`History::add_picture`]), so the handles a `<tool_response>` named stay the same when
//! the branch is read again for a later turn.
//!
//! A picture with nothing left to show (its Gallery picture or its file was deleted) keeps
//! its handle as a deleted one ([`PictureRef::Deleted`]), so the handles after it never move.
//! The user's turn shows a short note in its place. A deleted Gallery picture is known again
//! by the id its asset row keeps in `meta_json` ([`input_meta`], [`output_meta`]): the row's
//! own `gallery_item_id` is cleared when the picture goes, and a picture listed twice (sent
//! again, or continued from) must still share one handle.

use super::parts::{parse_parts, turns_from_parts};
use crate::chat::agent::context::PictureInfo;
use crate::chat::agent::conversation::{Turn, UserPart};
use crate::chat::agent::handles::{HandleTable, PictureRef};
use crate::db::{AssetRole, ChatAsset, ChatMessage, ChatRole, Db};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The note for a picture the user dropped in, pasted or picked.
const SENT_NOTE: &str = "a picture the user sent";

/// The note for a picture with nothing left to show.
const DELETED_NOTE: &str = "a picture that was deleted";

/// The `meta_json` key naming the Gallery picture an asset row lists.
const GALLERY_ID_KEY: &str = "galleryItemId";

/// What a Gallery picture's input asset row keeps in `meta_json`: the picture's id, so a
/// deleted picture keeps its handle.
pub(crate) fn input_meta(gallery_item_id: &str) -> String {
    serde_json::json!({ GALLERY_ID_KEY: gallery_item_id }).to_string()
}

/// What an output picture's asset row keeps in `meta_json`: the tool that made it, and its
/// Gallery id (see [`input_meta`]).
pub(crate) fn output_meta(tool: &str, gallery_item_id: &str) -> String {
    serde_json::json!({ "tool": tool, GALLERY_ID_KEY: gallery_item_id }).to_string()
}

/// The note for a picture `tool` made.
pub(crate) fn made_by(tool: &str) -> String {
    if tool.is_empty() {
        "a picture made in this chat".into()
    } else {
        format!("made by {tool}")
    }
}

/// What stands in a user turn for deleted picture `handle`.
fn deleted_text(handle: &str) -> String {
    format!("\n[Picture {handle} was deleted]\n")
}

/// One branch, read for the agent.
#[derive(Debug, Clone, Default)]
pub(crate) struct History {
    /// The branch's turns, oldest first, with every picture as sent.
    pub(crate) turns: Vec<Turn>,
    /// The branch's picture handles; the newest picture is the latest.
    pub(crate) handles: HandleTable,
    /// Each handle's size and note.
    pub(crate) pictures: HashMap<String, PictureInfo>,
    /// Each handle's file; a deleted picture has none.
    pub(crate) paths: HashMap<String, String>,
}

impl History {
    /// Read `messages` (a branch, first message first) with their pictures from `db`.
    ///
    /// # Errors
    /// When the DB can't be read.
    pub(crate) fn read(db: &Db, messages: &[ChatMessage]) -> Result<Self, String> {
        let mut history = Self::default();
        for message in messages {
            let mut parts = Vec::new();
            for asset in db.list_chat_assets(&message.id)? {
                let part = match picture_of(db, &asset)? {
                    Some(Seen::Shown(picture, path, note)) => {
                        let handle = history.add_picture(picture, path, note);
                        UserPart::Picture(handle.as_str().into())
                    }
                    Some(Seen::Deleted(key)) => {
                        UserPart::Text(deleted_text(&history.add_deleted(key)))
                    }
                    None => continue,
                };
                parts.push(part);
            }
            match message.role {
                ChatRole::User => {
                    let text = message.content.trim();
                    if !text.is_empty() || parts.is_empty() {
                        parts.push(UserPart::Text(text.to_string()));
                    }
                    history.turns.push(Turn::User(parts));
                }
                // The driver keeps tool results in the reply's parts; no build writes a
                // tool message, but one would read the same way.
                ChatRole::Assistant | ChatRole::Tool => history
                    .turns
                    .extend(turns_from_parts(&parse_parts(&message.parts_json))),
            }
        }
        Ok(history)
    }

    /// Give `picture` (its file at `path`) a handle, or find the one it has, and make it the
    /// latest picture. Returns the handle.
    pub(crate) fn add_picture(
        &mut self,
        picture: PictureRef,
        path: String,
        note: String,
    ) -> String {
        let handle = self.handles.add(picture).to_string();
        if !self.pictures.contains_key(&handle) {
            let (width, height) = image::image_dimensions(Path::new(&path)).unwrap_or((0, 0));
            self.pictures.insert(
                handle.clone(),
                PictureInfo {
                    width,
                    height,
                    note,
                },
            );
        }
        self.paths.entry(handle.clone()).or_insert(path);
        handle
    }

    /// Keep the handle of the deleted picture known as `key`, or find the one it has. It
    /// never becomes the latest picture. Returns the handle.
    fn add_deleted(&mut self, key: String) -> String {
        let handle = self.handles.add(PictureRef::Deleted(key)).to_string();
        self.pictures
            .entry(handle.clone())
            .or_insert_with(|| PictureInfo {
                width: 0,
                height: 0,
                note: DELETED_NOTE.into(),
            });
        handle
    }
}

/// What the agent sees of one asset row.
enum Seen {
    /// A picture: what it is, its file and its note.
    Shown(PictureRef, String, String),
    /// A picture with nothing left to show, by what it was ([`PictureRef::Deleted`]).
    Deleted(String),
}

/// The picture behind `asset`; `None` for an asset that isn't a picture the agent sees (a
/// mask).
fn picture_of(db: &Db, asset: &ChatAsset) -> Result<Option<Seen>, String> {
    let note = match asset.role {
        AssetRole::Input => SENT_NOTE.to_string(),
        AssetRole::Output => made_by(&meta_text(&asset.meta_json, "tool").unwrap_or_default()),
        AssetRole::Mask | AssetRole::ChangeMask | AssetRole::RawEdit => return Ok(None),
    };
    if let Some(id) = &asset.gallery_item_id {
        if let Some(item) = db.get_gallery_item(id)? {
            return Ok(Some(Seen::Shown(
                PictureRef::Gallery(id.clone()),
                item.path,
                note,
            )));
        }
    } else if let Some(path) = asset.path.as_ref().filter(|p| Path::new(p).is_file()) {
        return Ok(Some(Seen::Shown(
            PictureRef::ChatAsset(PathBuf::from(path)),
            path.clone(),
            note,
        )));
    }
    Ok(Some(Seen::Deleted(deleted_key(asset))))
}

/// What a deleted picture was, so every row that listed it shares one handle: its Gallery
/// id (from the row, else its `meta_json`), else its file, else its place on its message.
fn deleted_key(asset: &ChatAsset) -> String {
    let gallery_id = asset
        .gallery_item_id
        .clone()
        .or_else(|| meta_text(&asset.meta_json, GALLERY_ID_KEY));
    match (gallery_id, &asset.path) {
        (Some(id), _) => format!("gallery:{id}"),
        (None, Some(path)) => format!("file:{path}"),
        (None, None) => format!("asset:{}:{}", asset.message_id, asset.idx),
    }
}

/// The text `key` of an asset's `meta_json`, when it has some.
fn meta_text(meta_json: &str, key: &str) -> Option<String> {
    serde_json::from_str::<Value>(meta_json)
        .ok()?
        .get(key)?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}
