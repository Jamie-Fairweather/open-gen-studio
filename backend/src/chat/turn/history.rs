//! A chat branch as the agent reads it: its conversation turns, its picture handles, and
//! where each handle's file is.
//!
//! Handles are numbered by walking the branch from its first message: each message's input
//! and output pictures in the order they were listed (`chat_message_assets.idx`). Masks,
//! change masks and raw edits get no handle. A turn adds the pictures it makes the same way
//! ([`History::add_picture`]), so the handles a `<tool_response>` named stay the same when
//! the branch is read again for a later turn.

use super::parts::{parse_parts, turns_from_parts};
use crate::chat::agent::context::PictureInfo;
use crate::chat::agent::conversation::{Turn, UserPart};
use crate::chat::agent::handles::{HandleTable, PictureRef};
use crate::db::{AssetRole, ChatAsset, ChatMessage, ChatRole, Db};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The note for a picture the user dropped in, pasted or picked.
const SENT_NOTE: &str = "a picture the user sent";

/// What an output picture's asset row keeps in `meta_json`: the tool that made it.
pub(crate) fn output_meta(tool: &str) -> String {
    serde_json::json!({ "tool": tool }).to_string()
}

/// The note for a picture `tool` made.
pub(crate) fn made_by(tool: &str) -> String {
    if tool.is_empty() {
        "a picture made in this chat".into()
    } else {
        format!("made by {tool}")
    }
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
    /// Each handle's file.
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
            let mut handles = Vec::new();
            for asset in db.list_chat_assets(&message.id)? {
                if let Some((picture, path, note)) = picture_of(db, &asset)? {
                    handles.push(history.add_picture(picture, path, note));
                }
            }
            match message.role {
                ChatRole::User => {
                    let mut parts: Vec<UserPart> = handles
                        .iter()
                        .map(|handle| UserPart::Picture(handle.as_str().into()))
                        .collect();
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
}

/// The picture behind `asset`, with its file and its note; `None` for an asset that isn't a
/// picture the agent sees (a mask) or that has nothing left to show.
fn picture_of(db: &Db, asset: &ChatAsset) -> Result<Option<(PictureRef, String, String)>, String> {
    let note = match asset.role {
        AssetRole::Input => SENT_NOTE.to_string(),
        AssetRole::Output => made_by(&asset_tool(&asset.meta_json)),
        AssetRole::Mask | AssetRole::ChangeMask | AssetRole::RawEdit => return Ok(None),
    };
    if let Some(id) = &asset.gallery_item_id {
        return Ok(db
            .get_gallery_item(id)?
            .map(|item| (PictureRef::Gallery(id.clone()), item.path, note)));
    }
    Ok(asset
        .path
        .as_ref()
        .filter(|path| Path::new(path).is_file())
        .map(|path| {
            (
                PictureRef::ChatAsset(PathBuf::from(path)),
                path.clone(),
                note,
            )
        }))
}

/// The tool an output asset's `meta_json` names; empty when it names none.
fn asset_tool(meta_json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(meta_json)
        .ok()
        .and_then(|meta| meta.get("tool")?.as_str().map(str::to_string))
        .unwrap_or_default()
}
