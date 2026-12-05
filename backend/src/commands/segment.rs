use super::util::run_blocking;
use crate::db::Job;
use crate::generate;
use tauri::AppHandle;

/// Queue a Select by name job: mask what `query` names ("the dog") in the picture at
/// `image_path` (the mask editor's start image: a gallery image or an upload). Its mask
/// comes back on the job's `done` event (`JobProgress::mask_path`); for a phrase that
/// matches nothing, that `done` has no mask and says "Couldn't find …". Refused at once when
/// the phrase is empty, the picture can't be read, or the model isn't installed.
#[tauri::command]
#[specta::specta]
pub async fn select_mask_by_name(
    app: AppHandle,
    image_path: String,
    query: String,
) -> Result<Job, String> {
    run_blocking(move || generate::queue_select_mask(&app, &image_path, &query)).await
}

/// Queue a Remove background job for gallery image `id`: save a copy with only its main
/// subject kept (a PNG with alpha) as a new gallery image linked to this one. Refused at
/// once when the image is gone or not a picture, or the model isn't installed.
#[tauri::command]
#[specta::specta]
pub async fn remove_background(app: AppHandle, id: String) -> Result<Job, String> {
    run_blocking(move || generate::queue_remove_background(&app, &id)).await
}
