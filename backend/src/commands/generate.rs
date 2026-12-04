use super::util::run_blocking;
use crate::blueprints;
use crate::db::Job;
use crate::generate;
use crate::gpu_jobs::{self, JobKind};
use crate::ipc::GenerateParams;
use tauri::AppHandle;

/// Queue a generate job: returns immediately; the GPU worker runs it when its turn comes.
#[tauri::command]
#[specta::specta]
pub async fn generate_image(
    app: AppHandle,
    blueprint_id: String,
    values: crate::JsonMap,
) -> Result<Job, String> {
    run_blocking(move || queue_generate(&app, blueprint_id, values)).await
}

fn queue_generate(
    app: &AppHandle,
    blueprint_id: String,
    values: crate::JsonMap,
) -> Result<Job, String> {
    let mut values = values.0;
    // Resolve seed:0 → concrete seed before the job is stored, so queue chips and
    // pause/resume use the same seed the run will.
    let _ = generate::resolve_random_seeds(&mut values);

    let detail = blueprints::get_detail(app, &blueprint_id)?;
    if detail.model_count > 0 && detail.models_ready < detail.model_count {
        return Err(format!(
            "Install blueprint models first ({}/{})",
            detail.models_ready, detail.model_count
        ));
    }
    // A bad setting or a missing LoRA or upscaler would fail only once the job's turn came.
    generate::check_before_queue(app, &blueprint_id, &values)?;

    let params = GenerateParams {
        blueprint_id,
        values: values.into(),
    }
    .to_json();

    let label = if detail.name.is_empty() {
        "Generate image".into()
    } else {
        detail.name
    };
    gpu_jobs::enqueue(app, JobKind::Generate, &params, label)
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
