use super::state::AppState;
use super::util::run_blocking;
use crate::blueprints;
use crate::db::{Job, JobStatus};
use crate::generate;
use crate::gpu_jobs::{self, JobKind};
use crate::ipc::{GenerateParams, UpscaleImageParams};
use tauri::{AppHandle, Manager};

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

/// Queue a failed or cancelled generate or upscale job again, as a new job with the same
/// params (a generate keeps its seed, so it makes the same image). The old job stays in
/// History. Runs the same checks as a new job, so a Blueprint or model that is gone fails
/// here, not once the job's turn comes.
#[tauri::command]
#[specta::specta]
pub async fn retry_job(app: AppHandle, id: String) -> Result<Job, String> {
    run_blocking(move || {
        let job = {
            let state = app.state::<AppState>();
            let db = state.db.lock().map_err(|e| e.to_string())?;
            db.get_job(&id)?
                .ok_or_else(|| "That job is no longer in History.".to_string())?
        };
        match retry_params(&job)? {
            // One job with the stored values: not part of the old job's batch any more.
            Retry::Generate(params) => queue_generate(&app, params.blueprint_id, params.values, 1)?
                .pop()
                .ok_or_else(|| "Nothing was queued.".to_string()),
            Retry::Upscale(params) => {
                generate::queue_upscale(&app, &params.source_id, params.upscale)
            }
        }
    })
    .await
}

/// What a retried job queues again.
#[derive(Debug)]
enum Retry {
    Generate(GenerateParams),
    Upscale(UpscaleImageParams),
}

/// The params to queue `job` again with: only a failed or cancelled image job (generate or
/// upscale) can be retried.
fn retry_params(job: &Job) -> Result<Retry, String> {
    if !matches!(job.kind, JobKind::Generate | JobKind::Upscale) {
        return Err("Only image jobs can be retried.".into());
    }
    if !matches!(job.status, JobStatus::Failed | JobStatus::Cancelled) {
        return Err("Only a failed or cancelled job can be retried.".into());
    }
    match job.kind {
        JobKind::Upscale => UpscaleImageParams::parse(&job.params_json).map(Retry::Upscale),
        _ => GenerateParams::parse(&job.params_json).map(Retry::Generate),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn job(kind: JobKind, status: JobStatus, params_json: &str) -> Job {
        Job {
            id: "j1".into(),
            status,
            kind,
            params_json: params_json.into(),
            error: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    const PARAMS: &str = r#"{"blueprintId":"b","values":{"prompt":"a fox","seed":42},"batch":{"id":"x","index":1,"count":4}}"#;

    #[test]
    fn a_failed_or_cancelled_generate_is_retried_with_its_stored_params() {
        for status in [JobStatus::Failed, JobStatus::Cancelled] {
            let Retry::Generate(params) =
                retry_params(&job(JobKind::Generate, status, PARAMS)).unwrap()
            else {
                panic!("a generate is retried as a generate");
            };
            assert_eq!(params.blueprint_id, "b");
            assert_eq!(params.values.0["prompt"], "a fox");
            // The seed it was queued with, so the retry makes the same image.
            assert_eq!(params.values.0["seed"], 42);
        }
    }

    #[test]
    fn other_jobs_are_not_retried() {
        for status in [
            JobStatus::Queued,
            JobStatus::Running,
            JobStatus::Paused,
            JobStatus::Completed,
        ] {
            assert!(retry_params(&job(JobKind::Generate, status, PARAMS)).is_err());
        }
        assert!(retry_params(&job(JobKind::PromptTool, JobStatus::Failed, PARAMS)).is_err());
        assert!(retry_params(&job(JobKind::Generate, JobStatus::Failed, "{}")).is_err());
        assert!(retry_params(&job(JobKind::Upscale, JobStatus::Completed, UPSCALE)).is_err());
        assert!(retry_params(&job(JobKind::Upscale, JobStatus::Failed, PARAMS)).is_err());
    }

    const UPSCALE: &str = r#"{"sourceId":"g1","sourcePath":"a.png","upscale":{"modelId":"4x-ultrasharp","usdu":true}}"#;

    #[test]
    fn a_failed_or_cancelled_upscale_is_retried_on_the_same_image() {
        for status in [JobStatus::Failed, JobStatus::Cancelled] {
            let Retry::Upscale(params) =
                retry_params(&job(JobKind::Upscale, status, UPSCALE)).unwrap()
            else {
                panic!("an upscale is retried as an upscale");
            };
            assert_eq!(params.source_id, "g1");
            assert_eq!(params.upscale.model_id, "4x-ultrasharp");
            assert!(params.upscale.usdu);
        }
    }
}
