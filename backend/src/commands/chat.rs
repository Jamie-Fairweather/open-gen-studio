//! Chat threads: make, list, read, switch branch and delete. Sending messages and running
//! turns come with the turn loop (#410). Every change sends `chat://thread-updated`.

use super::util::run_blocking;
use super::AppState;
use crate::chat::store::{self, ChatThreadView};
use crate::db::ChatThread;
use crate::ipc::ChatThreadUpdated;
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

/// Start an empty chat thread. `blueprint_id` is the Image tab's active Blueprint, which the
/// thread makes new pictures with; `None` (or blank) when there is none. The thread is
/// untitled until its first message names it.
#[tauri::command]
#[specta::specta]
pub async fn chat_create_thread(
    app: AppHandle,
    blueprint_id: Option<String>,
) -> Result<ChatThread, String> {
    run_blocking(move || {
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
/// pictures stay. A thread that is already gone is not an error. Can't be undone: the
/// screens ask first.
#[tauri::command]
#[specta::specta]
pub async fn chat_delete_thread(app: AppHandle, id: String) -> Result<(), String> {
    run_blocking(move || {
        let library = crate::app_paths::app_data_dir(&app)?;
        let deleted = store::delete_thread(&app.state::<AppState>().db, &library, &id)?;
        if deleted {
            emit_updated(&app, &id, true);
        }
        Ok(())
    })
    .await
}

/// Delete chat message `message_id` and everything below it, with their files in
/// `chat/<thread>/`. Gallery pictures stay. When the head was in the branch it moves to the
/// branch's parent. Returns the thread as it now reads. Can't be undone: the screens ask
/// first.
#[tauri::command]
#[specta::specta]
pub async fn chat_delete_branch(
    app: AppHandle,
    message_id: String,
) -> Result<ChatThreadView, String> {
    run_blocking(move || {
        let library = crate::app_paths::app_data_dir(&app)?;
        let state = app.state::<AppState>();
        let thread_id = store::delete_branch(&state.db, &library, &message_id)?;
        emit_updated(&app, &thread_id, false);
        let db = state.db.lock().map_err(|e| e.to_string())?;
        store::thread_view(&db, &thread_id)
    })
    .await
}
