use super::state::AppState;
use super::util::run_blocking;
use crate::blueprints;
use crate::db::{Job, JobStatus};
use crate::generate;
use crate::gpu_jobs::{self, JobKind};
use crate::ipc::{GenerateParams, RemoveBackgroundParams, UpscaleImageParams};
use tauri::{AppHandle, Manager};

/// Queue `count` generate jobs (a batch count from the prompt bar), each with its own seed
/// (random for a random seed, else the next seed) and its own pick for each wildcard. Returns at once with the queued jobs in order; the GPU
/// worker runs them when their turn comes. The prompt, as typed, goes to the top of the
/// prompt library's recent list.
#[tauri::command]
#[specta::specta]
pub async fn generate_images(
    app: AppHandle,
    blueprint_id: String,
    values: crate::JsonMap,
    count: u32,
) -> Result<Vec<Job>, String> {
    run_blocking(move || {
        // Read before the jobs expand the wildcards: the library keeps what was typed.
        let (prompt, negative) = (
            text_value(&values, "prompt"),
            text_value(&values, "negative"),
        );
        let jobs = queue_generate(&app, blueprint_id, values, count)?;
        let recorded = app
            .state::<AppState>()
            .db
            .lock()
            .map_err(|e| e.to_string())
            .and_then(|db| db.record_prompt(&prompt, &negative));
        // The jobs are queued: a library that can't be written must not fail the Generate.
        if let Err(e) = recorded {
            log::warn!("could not add the prompt to the recent list: {e}");
        }
        Ok(jobs)
    })
    .await
}

/// The text value `key` of a Generate's values, or empty when it is missing or not text.
fn text_value(values: &crate::JsonMap, key: &str) -> String {
    values
        .0
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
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
            Retry::RemoveBackground(params) => {
                generate::queue_remove_background(&app, &params.source_id)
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
    RemoveBackground(RemoveBackgroundParams),
}

/// The params to queue `job` again with: only a failed or cancelled image job (generate,
/// upscale or Remove background) can be retried.
fn retry_params(job: &Job) -> Result<Retry, String> {
    if !matches!(
        job.kind,
        JobKind::Generate | JobKind::Upscale | JobKind::RemoveBackground
    ) {
        return Err("Only image jobs can be retried.".into());
    }
    if !matches!(job.status, JobStatus::Failed | JobStatus::Cancelled) {
        return Err("Only a failed or cancelled job can be retried.".into());
    }
    match job.kind {
        JobKind::Upscale => UpscaleImageParams::parse(&job.params_json).map(Retry::Upscale),
        JobKind::RemoveBackground => {
            RemoveBackgroundParams::parse(&job.params_json).map(Retry::RemoveBackground)
        }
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
    fn the_library_reads_the_prompt_and_negative_as_text() {
        let values: crate::JsonMap =
            serde_json::from_str(r#"{"prompt":"a {red|blue} fox","negative":"blur","seed":3}"#)
                .unwrap();
        assert_eq!(text_value(&values, "prompt"), "a {red|blue} fox");
        assert_eq!(text_value(&values, "negative"), "blur");
        // Missing or not text: nothing to record.
        assert_eq!(text_value(&values, "seed"), "");
        assert_eq!(text_value(&values, "style"), "");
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
        assert!(retry_params(&job(JobKind::PromptTools, JobStatus::Failed, PARAMS)).is_err());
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

    #[test]
    fn a_failed_or_cancelled_remove_background_is_retried_on_the_same_image() {
        const CUTOUT: &str = r#"{"sourceId":"g1","sourcePath":"a.png","prompt":"a fox"}"#;
        for status in [JobStatus::Failed, JobStatus::Cancelled] {
            let Retry::RemoveBackground(params) =
                retry_params(&job(JobKind::RemoveBackground, status, CUTOUT)).unwrap()
            else {
                panic!("a Remove background is retried as one");
            };
            assert_eq!(params.source_id, "g1");
        }
        assert!(retry_params(&job(
            JobKind::RemoveBackground,
            JobStatus::Completed,
            CUTOUT
        ))
        .is_err());
        // Select by name hands its mask to the editor: nothing to retry from History.
        let select = r#"{"imagePath":"a.png","query":"the dog"}"#;
        assert!(retry_params(&job(JobKind::SelectMask, JobStatus::Failed, select)).is_err());
    }
}
