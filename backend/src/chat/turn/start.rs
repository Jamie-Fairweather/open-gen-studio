//! Starting a turn: writing the user's message (or reusing it) and an empty assistant
//! message, then handing both to the driver.
//!
//! - [`send_message`]: a new user message, after the thread's head (or the message given),
//!   with the pictures the user added copied into the thread's folder.
//! - [`retry`]: a new assistant sibling of a reply, answering the same user message again.
//! - [`edit_message`]: a new user sibling of a user message, with new words and the same
//!   pictures, and a reply to it.
//!
//! Each one moves the thread's head to the new reply, so the branch on screen is the one
//! the turn writes. Branching never deletes anything. One turn runs per thread at a time.

use super::driver::{Driver, DriverHost, TurnStart};
use super::history::input_meta;
use super::parts::{approved_blueprint, parse_parts, parts_json, ApprovalPart, ChatPart};
use crate::chat::store::{self, MESSAGE_GONE, THREAD_GONE};
use crate::db::{AssetRole, ChatMessage, ChatRole, ChatStatus, Db, NewChatMessage};
use crate::ipc::ChatJobRef;
use crate::prompt_tools::PromptToolsModelId;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Said when a thread already has a turn running.
pub(crate) const BUSY: &str =
    "Chat is still answering in this thread. Wait for it to finish, or stop it first.";

/// Said when a message has no words and no picture.
const EMPTY: &str = "Write a message or add a picture first.";

/// Said when the picture to continue from is gone.
const PICTURE_GONE: &str = "That picture is no longer in this chat.";

/// A picture the user added to a message.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChatImageInput {
    /// A Gallery picture, by its id. It stays a Gallery picture, so every tool works on it.
    Gallery {
        /// The Gallery item's id.
        id: String,
    },
    /// A picture file the user dropped, pasted or picked (an upload). It is copied into the
    /// thread's folder, so it outlives the upload sweep.
    File {
        /// The file.
        path: String,
    },
}

/// A picture a message lists, for "Continue from here".
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatPictureRef {
    /// The message that lists it.
    pub message_id: String,
    /// Its place in that message's list (`ChatAssetView.idx`).
    pub idx: u32,
}

/// What `chat_send_message` asks for.
#[derive(Debug, Clone, Default)]
pub(crate) struct SendRequest {
    /// The thread; `None` starts a new one.
    pub(crate) thread_id: Option<String>,
    /// The message to follow; `None` follows the thread's head.
    pub(crate) parent_id: Option<String>,
    /// What the user wrote.
    pub(crate) text: String,
    /// The pictures the user added, in order.
    pub(crate) images: Vec<ChatImageInput>,
    /// "Continue from here": the message follows the one listing this picture, and the
    /// picture becomes the latest one.
    pub(crate) continue_from: Option<ChatPictureRef>,
    /// The Blueprint the user said yes to, when the message answers a licence question.
    pub(crate) approved_blueprint_id: Option<String>,
    /// The Blueprint a new thread (`thread_id` `None`) starts with, as
    /// [`store::new_thread_blueprint`] chose it. Unused for a thread that exists.
    pub(crate) new_thread_blueprint_id: Option<String>,
}

/// The messages a started turn wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurnStarted {
    /// The thread.
    pub thread_id: String,
    /// The user's message the turn answers.
    pub user_message_id: String,
    /// The assistant message the turn writes.
    pub message_id: String,
}

/// Send the user's message and start the turn that answers it.
///
/// # Errors
/// When the message has no words and no picture, no chat model is installed, the thread is
/// gone or already running a turn, a picture can't be used, or the DB can't be written.
/// Nothing is written then.
pub(crate) fn send_message(
    driver: &mut Driver,
    host: &impl DriverHost,
    req: SendRequest,
) -> Result<ChatTurnStarted, String> {
    let text = req.text.trim().to_string();
    if text.is_empty() && req.images.is_empty() && req.continue_from.is_none() {
        return Err(EMPTY.into());
    }
    let model = host.chat_model()?;
    let library = host.library()?;
    let (thread_id, created) = match &req.thread_id {
        Some(id) => {
            lock(host.db())?.get_chat_thread(id)?.ok_or(THREAD_GONE)?;
            (id.clone(), false)
        }
        None => {
            let blueprint = req.new_thread_blueprint_id.clone();
            (
                store::create_thread(&*lock(host.db())?, blueprint)?.id,
                true,
            )
        }
    };
    if driver.is_running(&thread_id) {
        return Err(BUSY.into());
    }
    let mut copies = Vec::new();
    let written = copy_files(&library, &thread_id, &req.images, &mut copies).and_then(|()| {
        let db = lock(host.db())?;
        write_send(&db, &thread_id, &text, &req, &copies)
    });
    let (user_message_id, message_id, thinking) = match written {
        Ok(ids) => ids,
        Err(e) => {
            for copy in &copies {
                let _ = std::fs::remove_file(copy);
            }
            if created {
                let _ = store::delete_thread(host.db(), &library, &thread_id);
            }
            return Err(e);
        }
    };
    begin(
        driver,
        host,
        TurnStart {
            chat: ChatJobRef {
                thread_id: thread_id.clone(),
                message_id: message_id.clone(),
            },
            user_message_id: user_message_id.clone(),
            thinking,
            approved_blueprint_id: req.approved_blueprint_id.filter(|id| !id.trim().is_empty()),
            model,
        },
    )
}

/// Answer the user's message of reply `message_id` again, as a new reply beside it.
///
/// # Errors
/// When the message is gone or isn't a reply, no chat model is installed, the thread is
/// already running a turn, or the DB can't be written.
pub(crate) fn retry(
    driver: &mut Driver,
    host: &impl DriverHost,
    message_id: &str,
) -> Result<ChatTurnStarted, String> {
    let model = host.chat_model()?;
    let start = {
        let db = lock(host.db())?;
        let reply = db.get_chat_message(message_id)?.ok_or(MESSAGE_GONE)?;
        if reply.role != ChatRole::Assistant {
            return Err("Only a reply can be retried.".into());
        }
        if driver.is_running(&reply.thread_id) {
            return Err(BUSY.into());
        }
        let user = reply
            .parent_id
            .as_deref()
            .map(|id| db.get_chat_message(id))
            .transpose()?
            .flatten()
            .ok_or(MESSAGE_GONE)?;
        let thinking = store::thinking(&db)?;
        let message = new_reply(&db, &user)?;
        turn_start(user, message, thinking, model)
    };
    begin(driver, host, start)
}

/// The turn that answers `user` in `reply`, with the Blueprint `user` approved.
fn turn_start(
    user: ChatMessage,
    reply: ChatMessage,
    thinking: bool,
    model: PromptToolsModelId,
) -> TurnStart {
    TurnStart {
        chat: ChatJobRef {
            thread_id: user.thread_id,
            message_id: reply.id,
        },
        approved_blueprint_id: approved_blueprint(&parse_parts(&user.parts_json)),
        user_message_id: user.id,
        thinking,
        model,
    }
}

/// Rewrite user message `message_id` as `text`: a new user message beside it, with the
/// same pictures, and the turn that answers it.
///
/// # Errors
/// When the message is gone or isn't the user's, the new message would have no words and
/// no picture, no chat model is installed, the thread is already running a turn, or the DB
/// can't be written.
pub(crate) fn edit_message(
    driver: &mut Driver,
    host: &impl DriverHost,
    message_id: &str,
    text: &str,
) -> Result<ChatTurnStarted, String> {
    let model = host.chat_model()?;
    let text = text.trim();
    let start = {
        let db = lock(host.db())?;
        let old = db.get_chat_message(message_id)?.ok_or(MESSAGE_GONE)?;
        if old.role != ChatRole::User {
            return Err("Only your own messages can be edited.".into());
        }
        if driver.is_running(&old.thread_id) {
            return Err(BUSY.into());
        }
        let pictures: Vec<_> = db
            .list_chat_assets(&old.id)?
            .into_iter()
            .filter(|asset| asset.role == AssetRole::Input)
            .collect();
        if text.is_empty() && pictures.is_empty() {
            return Err(EMPTY.into());
        }
        let thinking = store::thinking(&db)?;
        let user = db.insert_chat_message(&NewChatMessage {
            thread_id: &old.thread_id,
            parent_id: old.parent_id.as_deref(),
            role: ChatRole::User,
            status: ChatStatus::Done,
            content: text,
            parts_json: &old.parts_json,
        })?;
        let written = (|| {
            for asset in &pictures {
                db.add_chat_asset(
                    &user.id,
                    AssetRole::Input,
                    asset.gallery_item_id.as_deref(),
                    asset.path.as_deref(),
                    &asset.meta_json,
                )?;
            }
            new_reply(&db, &user)
        })();
        let message = undo_on_error(&db, &user.id, written)?;
        turn_start(user, message, thinking, model)
    };
    begin(driver, host, start)
}

/// Hand `start` to the driver; the messages it names.
fn begin(
    driver: &mut Driver,
    host: &impl DriverHost,
    start: TurnStart,
) -> Result<ChatTurnStarted, String> {
    let started = ChatTurnStarted {
        thread_id: start.chat.thread_id.clone(),
        user_message_id: start.user_message_id.clone(),
        message_id: start.chat.message_id.clone(),
    };
    driver.start(host, start)?;
    Ok(started)
}

/// Copy the dropped, pasted or picked files of `images` into thread `thread_id`'s inputs,
/// in order, pushing each copy's path onto `copies`.
fn copy_files(
    library: &Path,
    thread_id: &str,
    images: &[ChatImageInput],
    copies: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for image in images {
        if let ChatImageInput::File { path } = image {
            copies.push(store::import_input(
                library,
                thread_id,
                Path::new(path),
                AssetRole::Input,
            )?);
        }
    }
    Ok(())
}

/// Write `req`'s user message in thread `thread_id` with its pictures (`copies` are the
/// copied files, in order), name the thread after it, and add the empty reply. Returns the
/// user message's id, the reply's id and the thinking switch. All or nothing.
fn write_send(
    db: &Db,
    thread_id: &str,
    text: &str,
    req: &SendRequest,
    copies: &[PathBuf],
) -> Result<(String, String, bool), String> {
    let thread = db.get_chat_thread(thread_id)?.ok_or(THREAD_GONE)?;
    // The picture to continue from, read before anything is written.
    let continued = match &req.continue_from {
        Some(picture) => {
            let asset = db
                .list_chat_assets(&picture.message_id)?
                .into_iter()
                .find(|asset| {
                    asset.idx == picture.idx
                        && matches!(asset.role, AssetRole::Input | AssetRole::Output)
                        && (asset.gallery_item_id.is_some() || asset.path.is_some())
                })
                .ok_or(PICTURE_GONE)?;
            Some(asset)
        }
        None => None,
    };
    let parent = match (&req.continue_from, &req.parent_id) {
        (Some(picture), _) => Some(picture.message_id.clone()),
        (None, Some(parent)) => Some(parent.clone()),
        (None, None) => thread.head_message_id.clone(),
    };
    let parts: Vec<ChatPart> = req
        .approved_blueprint_id
        .iter()
        .filter(|id| !id.trim().is_empty())
        .map(|id| {
            ChatPart::Approval(ApprovalPart {
                blueprint_id: id.clone(),
            })
        })
        .collect();

    let thinking = store::thinking(db)?;
    let user = db.insert_chat_message(&NewChatMessage {
        thread_id,
        parent_id: parent.as_deref(),
        role: ChatRole::User,
        status: ChatStatus::Done,
        content: text,
        parts_json: &parts_json(&parts),
    })?;
    let written = (|| {
        let mut copies = copies.iter();
        for image in &req.images {
            match image {
                ChatImageInput::Gallery { id } => {
                    db.get_gallery_item(id)?
                        .ok_or("That picture is no longer in your Gallery.")?;
                    db.add_chat_asset(&user.id, AssetRole::Input, Some(id), None, &input_meta(id))?;
                }
                ChatImageInput::File { .. } => {
                    let copy = copies.next().ok_or("A picture wasn't copied.")?;
                    db.add_chat_asset(
                        &user.id,
                        AssetRole::Input,
                        None,
                        Some(&copy.to_string_lossy()),
                        "{}",
                    )?;
                }
            }
        }
        if let Some(asset) = &continued {
            // Listed last, so it is the latest picture the agent sees.
            db.add_chat_asset(
                &user.id,
                AssetRole::Input,
                asset.gallery_item_id.as_deref(),
                asset.path.as_deref(),
                &asset.meta_json,
            )?;
        }
        store::name_thread(db, thread_id, text)?;
        new_reply(db, &user)
    })();
    let reply = undo_on_error(db, &user.id, written)?;
    Ok((user.id, reply.id, thinking))
}

/// `result`, after deleting message `message_id` and everything below it when it failed,
/// so a message that was only half written never stays in the thread.
fn undo_on_error<T>(db: &Db, message_id: &str, result: Result<T, String>) -> Result<T, String> {
    if result.is_err() {
        if let Err(e) = db.delete_chat_subtree(message_id) {
            log::warn!("chat: couldn't take back message {message_id}: {e}");
        }
    }
    result
}

/// Add an empty, pending reply to `user` and move the thread's head to it.
fn new_reply(db: &Db, user: &ChatMessage) -> Result<ChatMessage, String> {
    let reply = db.insert_chat_message(&NewChatMessage {
        thread_id: &user.thread_id,
        parent_id: Some(&user.id),
        role: ChatRole::Assistant,
        status: ChatStatus::Pending,
        content: "",
        parts_json: "[]",
    })?;
    db.set_chat_head(&user.thread_id, Some(&reply.id))?;
    Ok(reply)
}

/// Lock the DB, in plain words when a panic poisoned it.
fn lock(db: &Mutex<Db>) -> Result<MutexGuard<'_, Db>, String> {
    db.lock().map_err(|e| e.to_string())
}
