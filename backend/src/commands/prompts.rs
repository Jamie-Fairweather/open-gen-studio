//! The prompt library: recent prompts (recorded by `generate_images`) and saved prompts.

use super::state::AppState;
use super::util::run_blocking;
use crate::db::{PromptEntry, PromptList};
use tauri::{AppHandle, Manager, State};

/// Up to `limit` prompts of `list`, newest first, holding every word of `query` in any order
/// and any case (blank lists them all).
#[tauri::command]
#[specta::specta]
pub async fn list_prompts(
    app: AppHandle,
    list: PromptList,
    query: String,
    limit: u32,
) -> Result<Vec<PromptEntry>, String> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_prompts(list, &query, limit)
    })
    .await
}

/// Save a prompt and its negative to the library, and return the saved row. Runs on the main
/// thread, in call order, so a quick save then unsave lands in the order it was made.
#[tauri::command]
#[specta::specta]
pub fn save_prompt(
    state: State<'_, AppState>,
    prompt: String,
    negative: String,
) -> Result<PromptEntry, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.save_prompt(&prompt, &negative)
}

/// Take a prompt off the saved list; it stays on the recent list if Generate used it.
#[tauri::command]
#[specta::specta]
pub fn unsave_prompt(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.unsave_prompt(&id)
}

/// Take a prompt off the recent list; it stays on the saved list if it was saved.
#[tauri::command]
#[specta::specta]
pub fn forget_prompt(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.forget_prompt(&id)
}
