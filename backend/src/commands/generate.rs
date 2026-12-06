use super::state::AppState;
use super::util::run_blocking;
use crate::db::{Db, Job, JobStatus};
use crate::generate::{self, QueueGenerate};
use crate::gpu_jobs::{self, JobKind};
use crate::ipc::{GenerateParams, RemoveBackgroundParams, UpscaleImageParams};
use std::sync::Mutex;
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
        let db = &app.state::<AppState>().db;
        queue_and_record(db, blueprint_id, values, count, |req| {
            generate::queue_generate(&app, req)
        })
    })
    .await
}

/// The body of [`generate_images`]: queue the Generate with `queue`, wildcards on, then put
/// its prompt and negative, as typed, at the top of the prompt library's recent list. Only
/// Image mode's Generate records its prompt; [`generate::queue_generate`] itself never does.
fn queue_and_record(
    db: &Mutex<Db>,
    blueprint_id: String,
    values: crate::JsonMap,
    count: u32,
    queue: impl FnOnce(QueueGenerate) -> Result<Vec<Job>, String>,
) -> Result<Vec<Job>, String> {
    // Read before the jobs expand the wildcards: the library keeps what was typed.
    let (prompt, negative) = (
        text_value(&values, "prompt"),
        text_value(&values, "negative"),
    );
    let jobs = queue(QueueGenerate {
        blueprint_id,
        values,
        count,
        wildcards: true,
        chat: None,
        instruction: None,
        keep_untouched: None,
    })?;
    let recorded = db
        .lock()
        .map_err(|e| e.to_string())
        .and_then(|db| db.record_prompt(&prompt, &negative));
    // The jobs are queued: a library that can't be written must not fail the Generate.
    if let Err(e) = recorded {
        log::warn!("could not add the prompt to the recent list: {e}");
    }
    Ok(jobs)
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

/// Queue a failed or cancelled generate or upscale job again, as a new job with the same
/// params (a generate keeps its seed, so it makes the same image). The old job stays in
/// History. Runs the same checks as a new job, so a Blueprint or model that is gone fails
/// here, not once the job's turn comes. A job Chat queued comes back as an ordinary Image
/// job, without its chat marker or the user's words.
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
            Retry::Generate(params) => queue_retry(&app, params),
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

/// Queue retried generate `params` on `host`: one job with the stored values, no longer part
/// of the old job's batch. Wildcards stay off: the stored prompt is the one that ran (an
/// Image job's picks were made when it was queued, and a chat job's braces were the agent's
/// own text), so the retry runs those words again.
fn queue_retry(host: &impl generate::QueueHost, params: GenerateParams) -> Result<Job, String> {
    generate::queue_generate_on(
        host,
        QueueGenerate {
            blueprint_id: params.blueprint_id,
            values: params.values,
            count: 1,
            wildcards: false,
            chat: params.chat,
            instruction: params.instruction,
            keep_untouched: params.keep_untouched,
        },
    )?
    .pop()
    .ok_or_else(|| "Nothing was queued.".to_string())
}

/// What a retried job queues again.
#[derive(Debug)]
enum Retry {
    Generate(GenerateParams),
    Upscale(UpscaleImageParams),
    RemoveBackground(RemoveBackgroundParams),
}

/// The params to queue `job` again with: only a failed or cancelled image job (generate,
/// upscale or Remove background) can be retried. The retry is an ordinary Image job, so the
/// chat marker and the user's words are dropped: a retried picture never wakes up a turn
/// that already ended.
fn retry_params(job: &Job) -> Result<Retry, String> {
    let parse: fn(&str) -> Result<Retry, String> = match job.kind {
        JobKind::Generate => |p| GenerateParams::parse(p).map(Retry::Generate),
        JobKind::Upscale => |p| UpscaleImageParams::parse(p).map(Retry::Upscale),
        JobKind::RemoveBackground => {
            |p| RemoveBackgroundParams::parse(p).map(Retry::RemoveBackground)
        }
        // Prompt Tools and Select by name hand their result to a screen, and a chat reply
        // belongs to its turn: none of them has anything to queue again from History.
        JobKind::PromptTools | JobKind::SelectMask | JobKind::Chat => {
            return Err("Only image jobs can be retried.".into());
        }
    };
    if !matches!(job.status, JobStatus::Failed | JobStatus::Cancelled) {
        return Err("Only a failed or cancelled job can be retried.".into());
    }
    parse(&job.params_json).map(Retry::without_chat)
}

impl Retry {
    /// The params with everything that ties the job to a chat turn dropped.
    fn without_chat(self) -> Self {
        match self {
            Self::Generate(params) => Self::Generate(GenerateParams {
                chat: None,
                instruction: None,
                // Only a chat Edit runs the pass; the retry is an ordinary Edit.
                keep_untouched: None,
                ..params
            }),
            Self::Upscale(params) => Self::Upscale(UpscaleImageParams {
                chat: None,
                instruction: None,
                ..params
            }),
            Self::RemoveBackground(params) => Self::RemoveBackground(RemoveBackgroundParams {
                chat: None,
                instruction: None,
                ..params
            }),
        }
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
    fn generate_images_records_the_typed_prompt_and_expands_its_wildcards() {
        use generate::queue_tests::{library, queued_prompts, TestHost};
        let (t, _) = crate::db::job_tests::shared_db_with(&[]);
        let values: crate::JsonMap =
            serde_json::from_str(r#"{"prompt":"a {red|blue} fox","negative":"blur","seed":3}"#)
                .unwrap();
        let jobs = queue_and_record(&t.db, "b".into(), values, 4, |req| {
            assert!(req.wildcards, "Image mode expands wildcards");
            generate::queue_generate_on(&TestHost::new(&t.db), req)
        })
        .unwrap();
        assert_eq!(jobs.len(), 4);
        // Each job runs one pick; the recent list keeps the prompt as typed.
        let prompts = queued_prompts(&t.db);
        assert_eq!(prompts.len(), 4);
        assert!(
            prompts
                .iter()
                .all(|p| p == "a red fox" || p == "a blue fox"),
            "{prompts:?}"
        );
        assert_eq!(library(&t.db), vec!["a {red|blue} fox"]);
        let recent =
            t.db.lock()
                .unwrap()
                .list_prompts(crate::db::PromptList::Recent, "", 10)
                .unwrap();
        assert_eq!(recent[0].negative, "blur");
    }

    #[test]
    fn a_generate_that_queues_nothing_records_nothing() {
        let (t, _) = crate::db::job_tests::shared_db_with(&[]);
        let values: crate::JsonMap = serde_json::from_str(r#"{"prompt":"a fox"}"#).unwrap();
        let err = queue_and_record(&t.db, "b".into(), values, 1, |_| Err("no".into())).unwrap_err();
        assert_eq!(err, "no");
        assert!(generate::queue_tests::library(&t.db).is_empty());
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

    #[test]
    fn a_retried_chat_picture_job_is_an_ordinary_image_job() {
        const CHAT: &str =
            r#""chat":{"threadId":"t1","messageId":"m1"},"instruction":"make it red""#;
        let generate = format!(
            r#"{{"blueprintId":"b","values":{{"prompt":"a red fox","seed":42}},"keepUntouched":{{"on":true}},{CHAT}}}"#
        );
        assert!(GenerateParams::parse(&generate)
            .unwrap()
            .keep_untouched
            .is_some());
        let Retry::Generate(params) =
            retry_params(&job(JobKind::Generate, JobStatus::Failed, &generate)).unwrap()
        else {
            panic!("a generate is retried as a generate");
        };
        assert_eq!(params.chat, None);
        assert_eq!(params.instruction, None);
        // A retried chat Edit is an ordinary Edit: no "keep untouched areas" pass.
        assert_eq!(params.keep_untouched, None);
        // Everything else is kept, so the retry makes the same picture.
        assert_eq!(params.values.0["prompt"], "a red fox");
        assert_eq!(params.values.0["seed"], 42);

        let upscale = format!(
            r#"{{"sourceId":"g1","sourcePath":"a.png","upscale":{{"modelId":"x"}},{CHAT}}}"#
        );
        let Retry::Upscale(params) =
            retry_params(&job(JobKind::Upscale, JobStatus::Cancelled, &upscale)).unwrap()
        else {
            panic!("an upscale is retried as an upscale");
        };
        assert_eq!((params.chat, params.instruction), (None, None));
        assert_eq!(params.source_id, "g1");

        let cutout = format!(r#"{{"sourceId":"g1","sourcePath":"a.png",{CHAT}}}"#);
        let Retry::RemoveBackground(params) =
            retry_params(&job(JobKind::RemoveBackground, JobStatus::Failed, &cutout)).unwrap()
        else {
            panic!("a Remove background is retried as one");
        };
        assert_eq!((params.chat, params.instruction), (None, None));
    }

    #[test]
    fn a_retry_runs_the_stored_prompt_as_written() {
        use generate::queue_tests::{queued_prompts, TestHost};
        let (t, _) = crate::db::job_tests::shared_db_with(&[]);
        // A chat Edit's prompt, written by the agent, with literal braces in it.
        let chat = r#"{"blueprintId":"b","values":{"prompt":"a sign that says {open|closed}","seed":42},"chat":{"threadId":"t1","messageId":"m1"}}"#;
        let Retry::Generate(params) =
            retry_params(&job(JobKind::Generate, JobStatus::Failed, chat)).unwrap()
        else {
            panic!("a generate is retried as a generate");
        };
        let retried = queue_retry(&TestHost::new(&t.db), params).unwrap();
        // Expanded, it would read "open" or "closed".
        assert_eq!(queued_prompts(&t.db), ["a sign that says {open|closed}"]);
        assert_eq!(
            GenerateParams::parse(&retried.params_json)
                .unwrap()
                .values
                .0["seed"],
            42
        );
        // Nothing records a retry's prompt in the library.
        assert!(generate::queue_tests::library(&t.db).is_empty());
    }

    #[test]
    fn a_chat_reply_is_never_retried() {
        // Not even with params a generate could read: it belongs to its turn.
        for status in [JobStatus::Failed, JobStatus::Cancelled] {
            let err = retry_params(&job(JobKind::Chat, status, PARAMS)).unwrap_err();
            assert_eq!(err, "Only image jobs can be retried.");
        }
    }
}
