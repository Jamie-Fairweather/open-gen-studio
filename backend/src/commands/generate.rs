use super::util::run_blocking;
use crate::blueprints;
use crate::db::Job;
use crate::generate;
use crate::gpu_jobs::{self, JobKind};
use crate::ipc::GenerateParams;
use tauri::AppHandle;

/// Queue `count` generate jobs (a batch count from the prompt bar), each with the next seed.
/// Returns at once with the queued jobs in order; the GPU worker runs them when their turn
/// comes.
#[tauri::command]
#[specta::specta]
pub async fn generate_images(
    app: AppHandle,
    blueprint_id: String,
    values: crate::JsonMap,
    count: u32,
) -> Result<Vec<Job>, String> {
    run_blocking(move || queue_generate(&app, blueprint_id, values, count)).await
}

fn queue_generate(
    app: &AppHandle,
    blueprint_id: String,
    values: crate::JsonMap,
    count: u32,
) -> Result<Vec<Job>, String> {
    // Resolve seed:0 → concrete seeds before the jobs are stored, so queue chips and
    // pause/resume use the seeds the runs will.
    let jobs = generate::plan_batch(values.0, count)?;

    let detail = blueprints::get_detail(app, &blueprint_id)?;
    if detail.model_count > 0 && detail.models_ready < detail.model_count {
        return Err(format!(
            "Install blueprint models first ({}/{})",
            detail.models_ready, detail.model_count
        ));
    }
    // A bad setting or a missing LoRA or upscaler would fail only once the job's turn came.
    // Check every job before queuing any, so a batch is queued whole or not at all.
    for job in &jobs {
        generate::check_before_queue(app, &blueprint_id, &job.values)?;
    }

    let label = if detail.name.is_empty() {
        "Generate image".to_string()
    } else {
        detail.name
    };
    jobs.into_iter()
        .map(|job| {
            let params = GenerateParams {
                blueprint_id: blueprint_id.clone(),
                values: job.values.into(),
                batch: job.batch,
            }
            .to_json();
            gpu_jobs::enqueue(app, JobKind::Generate, &params, label.clone())
        })
        .collect()
}

/// Cancel a queued, running or paused GPU job. A finished job is returned unchanged.
#[tauri::command]
#[specta::specta]
pub async fn cancel_job(app: AppHandle, id: String) -> Result<Job, String> {
    run_blocking(move || gpu_jobs::cancel(&app, &id)).await
}

/// The GPU queue: the running or paused job first, then the waiting jobs in order.
#[tauri::command]
#[specta::specta]
pub async fn list_job_queue(app: AppHandle) -> Result<crate::ipc::JobQueueSnapshot, String> {
    run_blocking(move || gpu_jobs::snapshot(&app)).await
}
