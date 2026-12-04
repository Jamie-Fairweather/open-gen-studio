use super::gallery::{gallery_file_roots, remove_gallery_files};
use super::state::AppState;
use super::util::run_blocking;
use crate::db::{Job, JobStatus};
use crate::gpu_jobs;
use crate::ipc::JobHistoryItem;
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
#[specta::specta]
pub fn list_jobs(state: State<'_, AppState>) -> Result<Vec<Job>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_jobs()
}

#[tauri::command]
#[specta::specta]
pub async fn list_job_history(app: AppHandle) -> Result<Vec<JobHistoryItem>, String> {
    run_blocking(move || job_history(&app, &app.state::<AppState>())).await
}

fn job_history(app: &AppHandle, state: &AppState) -> Result<Vec<JobHistoryItem>, String> {
    let (jobs, gallery_by_job) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let jobs = db.list_history_jobs()?;
        let mut gallery_by_job: std::collections::HashMap<String, Vec<_>> =
            std::collections::HashMap::new();
        for item in db.list_gallery_with_job()? {
            if let Some(job_id) = item.job_id.clone() {
                gallery_by_job.entry(job_id).or_default().push(item);
            }
        }
        (jobs, gallery_by_job)
    };
    let mut gallery_by_job = gallery_by_job;
    let mut label_cache: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut out = Vec::with_capacity(jobs.len());
    for job in jobs {
        let gallery_items = gallery_by_job.remove(&job.id).unwrap_or_default();
        let label = gpu_jobs::label_for_job_cached(app, &job, &mut label_cache);
        out.push(JobHistoryItem {
            job_id: job.id,
            kind: job.kind,
            label,
            status: job.status,
            error: job.error,
            params_json: job.params_json,
            created_at: job.created_at,
            updated_at: job.updated_at,
            gallery_items,
        });
    }
    Ok(out)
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

/// Reorder the waiting GPU jobs; the order is stored for the whole queue.
#[tauri::command]
#[specta::specta]
pub fn reorder_job_queue(
    app: AppHandle,
    ordered_ids: Vec<String>,
) -> Result<crate::ipc::JobQueueSnapshot, String> {
    gpu_jobs::reorder(&app, &ordered_ids)
}

/// Cancel every queued, running and paused GPU job.
#[tauri::command]
#[specta::specta]
pub async fn clear_job_queue(app: AppHandle) -> Result<(), String> {
    run_blocking(move || gpu_jobs::cancel_all(&app)).await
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
        let _ = app.emit("gallery://deleted", &item.id);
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
