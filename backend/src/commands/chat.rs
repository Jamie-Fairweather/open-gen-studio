//! Chat threads: make, list, read, switch branch and delete; send, retry and edit messages,
//! which start a turn; stop a turn; and the thinking switch. Every change to a thread sends
//! `chat://thread-updated`; a running turn sends `chat://message-updated` as it goes.

use super::util::run_blocking;
use super::AppState;
use crate::blueprints::Blueprint;
use crate::chat::choice::picker;
use crate::chat::store::{self, ChatThreadView};
use crate::chat::turn::driver::{with_driver, AppDriverHost};
use crate::chat::turn::parts::InstallModelPart;
use crate::chat::turn::start::{
    self, ChatImageInput, ChatPictureRef, ChatTurnStarted, SendRequest,
};
use crate::db::ChatThread;
use crate::ipc::ChatThreadUpdated;
use crate::relocating;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Tell the screens thread `thread_id` changed, or is gone when `deleted`.
fn emit_updated(app: &AppHandle, thread_id: &str, deleted: bool) {
    let _ = ChatThreadUpdated {
        thread_id: thread_id.to_string(),
        deleted,
    }
    .emit(app);
}

/// The Blueprints the app lists, for the model picker's rules. A list that can't be read
/// is logged and counts as empty: a new thread then starts on the Image tab's Blueprint, as
/// it did before the picker.
fn picker_blueprints(app: &AppHandle) -> Vec<Blueprint> {
    crate::blueprints::list_blueprints(app, false).unwrap_or_else(|e| {
        log::warn!("chat: couldn't list the Blueprints for the model picker: {e}");
        Vec::new()
    })
}

/// The Blueprint a new thread starts with ([`store::new_thread_blueprint`]): the last model
/// picked in Chat, else the Image tab's (`image_blueprint_id`) when it can edit, else the
/// first installed one that can.
fn new_thread_blueprint(
    app: &AppHandle,
    image_blueprint_id: Option<&str>,
) -> Result<Option<String>, String> {
    let blueprints = picker_blueprints(app);
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    store::new_thread_blueprint(&db, &blueprints, image_blueprint_id)
}

/// Start an empty chat thread. It makes and edits pictures with the last model picked in
/// Chat's composer while that can edit, else with `blueprint_id` (the Image tab's active
/// Blueprint; `None` or blank when there is none) when it can, else with the first
/// installed Blueprint that can. The thread is untitled until its first message names it.
#[tauri::command]
#[specta::specta]
pub async fn chat_create_thread(
    app: AppHandle,
    blueprint_id: Option<String>,
) -> Result<ChatThread, String> {
    run_blocking(move || {
        let blueprint_id = new_thread_blueprint(&app, blueprint_id.as_deref())?;
        let thread = {
            let state = app.state::<AppState>();
            let db = state.db.lock().map_err(|e| e.to_string())?;
            store::create_thread(&db, blueprint_id)?
        };
        emit_updated(&app, &thread.id, false);
        Ok(thread)
    })
    .await
}

/// The chat threads the thread list shows (archived ones aren't), most recently active
/// first.
#[tauri::command]
#[specta::specta]
pub async fn chat_list_threads(app: AppHandle) -> Result<Vec<ChatThread>, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        store::list_threads(&db)
    })
    .await
}

/// Chat thread `id` with the branch on screen: each message with its place among its
/// versions and its pictures (a gallery picture that was deleted reads `deleted: true`).
/// Fails when the thread is gone.
#[tauri::command]
#[specta::specta]
pub async fn chat_get_thread(app: AppHandle, id: String) -> Result<ChatThreadView, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        store::thread_view(&db, &id)
    })
    .await
}

/// Show version `message_id` of a message in thread `thread_id` (the `‹ 2 / 3 ›` switcher):
/// the head moves to the newest message at or below it. Returns the thread as it now reads.
#[tauri::command]
#[specta::specta]
pub async fn chat_switch_branch(
    app: AppHandle,
    thread_id: String,
    message_id: String,
) -> Result<ChatThreadView, String> {
    run_blocking(move || {
        let view = {
            let state = app.state::<AppState>();
            let db = state.db.lock().map_err(|e| e.to_string())?;
            store::switch_branch(&db, &thread_id, &message_id)?
        };
        emit_updated(&app, &thread_id, false);
        Ok(view)
    })
    .await
}

/// Delete chat thread `id`: its messages and its `chat/<thread>/` folder. Its gallery
/// pictures stay. A thread that is already gone is not an error. Refused while a turn of the
/// thread runs: Stop it first. Can't be undone: the screens ask first.
#[tauri::command]
#[specta::specta]
pub async fn chat_delete_thread(app: AppHandle, id: String) -> Result<(), String> {
    run_blocking(move || {
        let host = AppDriverHost::new(&app);
        let deleted = with_driver(|driver| driver.delete_thread(&host, &id))?;
        if deleted {
            emit_updated(&app, &id, true);
        }
        Ok(())
    })
    .await
}

/// Delete chat message `message_id` and everything below it, with their files in
/// `chat/<thread>/`. Gallery pictures stay. When the head was in the branch it moves to the
/// branch's parent. Returns the thread as it now reads. Refused while a turn of the thread
/// runs: Stop it first. Can't be undone: the screens ask first.
#[tauri::command]
#[specta::specta]
pub async fn chat_delete_branch(
    app: AppHandle,
    message_id: String,
) -> Result<ChatThreadView, String> {
    run_blocking(move || {
        let host = AppDriverHost::new(&app);
        let thread_id = with_driver(|driver| driver.delete_branch(&host, &message_id))?;
        emit_updated(&app, &thread_id, false);
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        store::thread_view(&db, &thread_id)
    })
    .await
}

/// Send a message and start the turn that answers it. `thread_id` `None` starts a new
/// thread, on the Blueprint [`chat_create_thread`] would pick with `image_blueprint_id` (the
/// Image tab's active Blueprint). The message follows `parent_id`, else the thread's head;
/// with `continue_from` ("Continue from here") it follows the message listing that picture,
/// and the picture becomes the latest one. Dropped or pasted `images` are copied into the
/// thread's folder. `approved_blueprint_id` answers a licence question. Returns at once:
/// the turn runs in the background and reports on `chat://message-updated`.
#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)] // Each is one IPC argument the screens send.
pub async fn chat_send_message(
    app: AppHandle,
    thread_id: Option<String>,
    parent_id: Option<String>,
    text: String,
    images: Vec<ChatImageInput>,
    continue_from: Option<ChatPictureRef>,
    approved_blueprint_id: Option<String>,
    image_blueprint_id: Option<String>,
) -> Result<ChatTurnStarted, String> {
    run_blocking(move || {
        let new_thread_blueprint_id = match thread_id {
            Some(_) => None,
            None => new_thread_blueprint(&app, image_blueprint_id.as_deref())?,
        };
        let req = SendRequest {
            thread_id,
            parent_id,
            text,
            images,
            continue_from,
            approved_blueprint_id,
            new_thread_blueprint_id,
        };
        // A turn started now could only wait: its first step is held until the move ends.
        relocating::ensure_not_relocating()?;
        let host = AppDriverHost::new(&app);
        let started = with_driver(|driver| start::send_message(driver, &host, req))?;
        emit_updated(&app, &started.thread_id, false);
        Ok(started)
    })
    .await
}

/// Retry reply `message_id`: a new reply beside it answers the same message again, and
/// the `‹ 2 / 2 ›` switcher shows both. The old reply stays.
#[tauri::command]
#[specta::specta]
pub async fn chat_retry(app: AppHandle, message_id: String) -> Result<ChatTurnStarted, String> {
    run_blocking(move || {
        // A turn started now could only wait: its first step is held until the move ends.
        relocating::ensure_not_relocating()?;
        let host = AppDriverHost::new(&app);
        let started = with_driver(|driver| start::retry(driver, &host, &message_id))?;
        emit_updated(&app, &started.thread_id, false);
        Ok(started)
    })
    .await
}

/// Edit user message `message_id` to say `text`: a new message beside it, with the same
/// pictures, and a turn that answers it. The old message and its replies stay.
#[tauri::command]
#[specta::specta]
pub async fn chat_edit_message(
    app: AppHandle,
    message_id: String,
    text: String,
) -> Result<ChatTurnStarted, String> {
    run_blocking(move || {
        // A turn started now could only wait: its first step is held until the move ends.
        relocating::ensure_not_relocating()?;
        let host = AppDriverHost::new(&app);
        let started = with_driver(|driver| start::edit_message(driver, &host, &message_id, &text))?;
        emit_updated(&app, &started.thread_id, false);
        Ok(started)
    })
    .await
}

/// Stop thread `thread_id`'s turn: the job running for it (the chat model thinking or a
/// picture being made) and its waiting jobs are cancelled, and its reply ends as cancelled.
/// Pictures it already made stay in the thread. Does nothing when no turn of the thread is
/// running. Refused while the library moves: every turn is held then, and a move that
/// works restarts the app, which ends them.
#[tauri::command]
#[specta::specta]
pub async fn chat_stop(app: AppHandle, thread_id: String) -> Result<(), String> {
    run_blocking(move || {
        relocating::ensure_not_relocating()?;
        let host = AppDriverHost::new(&app);
        with_driver(|driver| driver.stop(&host, &thread_id));
        Ok(())
    })
    .await
}

/// Whether Chat's model thinks before it answers, for every thread. On until turned off
/// (decision 7).
#[tauri::command]
#[specta::specta]
pub async fn chat_get_thinking(app: AppHandle) -> Result<bool, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        store::thinking(&db)
    })
    .await
}

/// Turn Chat's thinking on or off, for every thread. Off answers sooner; a turn already
/// running keeps the choice it started with.
#[tauri::command]
#[specta::specta]
pub async fn chat_set_thinking(app: AppHandle, on: bool) -> Result<(), String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        store::set_thinking(&db, on)
    })
    .await
}

/// The last model picked in Chat's composer, which new threads start with while it can
/// edit; `None` before the first pick.
#[tauri::command]
#[specta::specta]
pub async fn chat_get_last_blueprint(app: AppHandle) -> Result<Option<String>, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        store::last_blueprint(&db)
    })
    .await
}

/// Pick `blueprint_id` in the composer's model picker: thread `thread_id` makes and edits
/// pictures with it from its next message on, and new threads start with it. `thread_id`
/// `None` (no chat open) only sets what new threads start with. Refused unless it is an
/// installed image Blueprint that can edit, and while a turn of the thread runs.
#[tauri::command]
#[specta::specta]
pub async fn chat_set_thread_blueprint(
    app: AppHandle,
    thread_id: Option<String>,
    blueprint_id: String,
) -> Result<(), String> {
    run_blocking(move || {
        let blueprints = picker_blueprints(&app);
        let host = AppDriverHost::new(&app);
        with_driver(|driver| {
            driver.set_thread_blueprint(&host, thread_id.as_deref(), &blueprint_id, &blueprints)
        })?;
        if let Some(thread_id) = &thread_id {
            emit_updated(&app, thread_id, false);
        }
        Ok(())
    })
    .await
}

/// The Blueprint the composer offers to install when no installed one can edit, for thread
/// `thread_id` (`None`: no chat open): the one an Edit would offer, picked with the same
/// licence and VRAM rules (`picker::edit_install`). `None` when one that can edit is
/// installed, or the Catalog lists none.
#[tauri::command]
#[specta::specta]
pub async fn chat_edit_blueprint_to_install(
    app: AppHandle,
    thread_id: Option<String>,
) -> Result<Option<InstallModelPart>, String> {
    run_blocking(move || {
        let blueprints = crate::blueprints::list_blueprints(&app, false)?;
        let current = match &thread_id {
            Some(id) => {
                let state = app.state::<AppState>();
                let db = state.db.lock().map_err(|e| e.to_string())?;
                db.get_chat_thread(id)?.and_then(|thread| {
                    store::ChatThreadSettings::parse(&thread.settings_json).blueprint_id
                })
            }
            None => None,
        };
        let vram_gb = crate::gpu::vram_gb(&crate::gpu::detect_gpus());
        Ok(
            picker::edit_install(current.as_deref(), &blueprints, vram_gb)
                .map(InstallModelPart::from),
        )
    })
    .await
}
