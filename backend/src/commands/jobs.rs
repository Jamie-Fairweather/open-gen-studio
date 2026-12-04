use super::gallery::{gallery_file_roots, remove_gallery_files};
use super::state::AppState;
use super::util::run_blocking;
use crate::db::{GalleryItem, Job, JobStatus, PageCursor};
use crate::gpu_jobs;
use crate::ipc::GalleryDeleted;
use crate::ipc::{JobHistoryItem, JobHistoryPage};
use std::collections::HashMap;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

#[tauri::command]
#[specta::specta]
pub fn list_jobs(state: State<'_, AppState>) -> Result<Vec<Job>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_jobs()
}

/// Rows a History page holds when the caller does not ask for a size.
const HISTORY_PAGE: u32 = 100;

/// One page of finished jobs, newest first, each with only its own gallery rows.
/// `before` is the previous page's `next`; `None` starts at the newest job.
#[tauri::command]
#[specta::specta]
pub async fn list_job_history(
    app: AppHandle,
    before: Option<PageCursor>,
    limit: Option<u32>,
) -> Result<JobHistoryPage, String> {
    run_blocking(move || {
        job_history(
            &app,
            &app.state::<AppState>(),
            before,
            limit.unwrap_or(HISTORY_PAGE),
        )
    })
    .await
}

fn job_history(
    app: &AppHandle,
    state: &AppState,
    before: Option<PageCursor>,
    limit: u32,
) -> Result<JobHistoryPage, String> {
    let (jobs, next, gallery, (total, purgeable)) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let (jobs, next) = db.list_history_page(before, limit)?;
        let ids: Vec<String> = jobs.iter().map(|j| j.id.clone()).collect();
        let gallery = db.list_gallery_for_jobs(&ids)?;
        (jobs, next, gallery, db.count_history()?)
    };
    let mut label_cache = HashMap::new();
    let items = pair_history_gallery(jobs, gallery, |job| {
        gpu_jobs::label_for_job_cached(app, job, &mut label_cache)
    });
    Ok(JobHistoryPage {
        items,
        next,
        total,
        purgeable,
    })
}

/// Give each job its own gallery rows (kept in the order given), a `label`, and the summary
/// History shows (read from its params and first image).
fn pair_history_gallery(
    jobs: Vec<Job>,
    gallery: Vec<GalleryItem>,
    mut label: impl FnMut(&Job) -> String,
) -> Vec<JobHistoryItem> {
    let mut gallery_by_job: HashMap<String, Vec<GalleryItem>> = HashMap::new();
    for item in gallery {
        if let Some(job_id) = item.job_id.clone() {
            gallery_by_job.entry(job_id).or_default().push(item);
        }
    }
    jobs.into_iter()
        .map(|job| {
            let gallery_items = gallery_by_job.remove(&job.id).unwrap_or_default();
            let summary = gpu_jobs::history_summary(
                job.kind,
                job.status,
                &job.params_json,
                gallery_items.first(),
            );
            JobHistoryItem {
                label: label(&job),
                gallery_items,
                summary,
                job_id: job.id,
                kind: job.kind,
                status: job.status,
                error: job.error,
                created_at: job.created_at,
                updated_at: job.updated_at,
            }
        })
        .collect()
}

/// Pause the running GPU job. It holds the lane until resumed or cancelled.
#[tauri::command]
#[specta::specta]
pub async fn pause_job(app: AppHandle, id: String) -> Result<Job, String> {
    run_blocking(move || gpu_jobs::pause(&app, &id)).await
}

/// Put a paused GPU job back at the front of the queue.
#[tauri::command]
#[specta::specta]
pub async fn resume_job(app: AppHandle, id: String) -> Result<Job, String> {
    run_blocking(move || gpu_jobs::resume(&app, &id)).await
}

/// Move one waiting GPU job to `to_index` among the waiting jobs and return the queue after
/// the move. Fails when the job is no longer waiting.
#[tauri::command]
#[specta::specta]
pub fn reorder_job_queue(
    app: AppHandle,
    job_id: String,
    to_index: u32,
) -> Result<crate::ipc::JobQueueSnapshot, String> {
    gpu_jobs::reorder(&app, &job_id, to_index as usize)
}

/// Cancel the waiting GPU jobs and, unless `waiting_only`, the running and paused job too.
/// Returns the queue after the clear.
#[tauri::command]
#[specta::specta]
pub async fn clear_job_queue(
    app: AppHandle,
    waiting_only: bool,
) -> Result<crate::ipc::JobQueueSnapshot, String> {
    run_blocking(move || gpu_jobs::clear(&app, waiting_only)).await
}

fn delete_history_inner(
    app: &AppHandle,
    state: &AppState,
    id: &str,
    delete_gallery: bool,
) -> Result<(), String> {
    let roots = std::sync::Arc::new(gallery_file_roots(app)?);
    // Check-then-delete in one transaction under one lock, so an active or
    // missing job never loses its gallery rows.
    let gallery_items = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.delete_history_job(id, delete_gallery)?
            .ok_or_else(|| "history job not found".to_string())?
    };

    for item in gallery_items {
        let _ = GalleryDeleted(item.id.clone()).emit(app);
        let roots = roots.clone();
        std::thread::spawn(move || {
            remove_gallery_files(&item, &roots);
        });
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn delete_job_history_item(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    delete_gallery: bool,
) -> Result<(), String> {
    delete_history_inner(&app, &state, &id, delete_gallery)?;
    gpu_jobs::emit_history_changed(&app);
    Ok(())
}

/// Remove cancelled / failed history rows only. Completed jobs are never bulk-deleted.
#[tauri::command]
#[specta::specta]
pub fn clear_job_history(
    app: AppHandle,
    state: State<'_, AppState>,
    delete_gallery: bool,
) -> Result<(), String> {
    let ids: Vec<String> = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_history_jobs()?
            .into_iter()
            .filter(|j| matches!(j.status, JobStatus::Cancelled | JobStatus::Failed))
            .map(|j| j.id)
            .collect()
    };
    for id in ids {
        let _ = delete_history_inner(&app, &state, &id, delete_gallery);
    }
    gpu_jobs::emit_history_changed(&app);
    Ok(())
}
