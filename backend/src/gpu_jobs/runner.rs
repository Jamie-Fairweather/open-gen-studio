//! The job runner: runs one GPU job for the worker (generate or Prompt Tools) and records how
//! it ended. A panic is caught here and always ends the running job as failed, so it can't
//! kill the worker or leave the job "running".

use super::control::{emit_history_changed, installed_runtime};
use super::lane::CancelToken;
use super::queue::JobKind;
use crate::commands::AppState;
use crate::db::{Db, Job, JobStatus, Transition};
use crate::generate::{self, GenerateOutput};
use crate::ipc::{JobProgress, JobUpdated};
use crate::prompt_tools::{self, PromptToolResult, RunImageToPromptArgs, RunPromptEnhanceArgs};
use serde_json::Value;
use std::any::Any;
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// What a finished run produced.
pub(super) enum JobOutput {
    /// Generate: the gallery rows it saved (and a note when part of the batch is missing).
    Images(GenerateOutput),
    /// Prompt Tools: the prompt it wrote.
    Prompt(PromptToolResult),
}

/// How a run ended, which decides the job's final status.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ending<T> {
    /// It finished: `running` → `completed`.
    Completed(T),
    /// It failed or crashed: `running` → `failed` with this message.
    Failed(String),
    /// The user paused or cancelled it. That command already changed the status.
    Stopped,
}

/// Run `work`, turning a panic into `Err(message)` (the outer error) so nothing unwinds past
/// the worker.
pub(super) fn guarded<T>(
    work: impl FnOnce() -> Result<T, String>,
) -> Result<Result<T, String>, String> {
    catch_unwind(AssertUnwindSafe(work)).map_err(panic_message)
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    let detail = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned());
    match detail {
        Some(detail) => format!("The job crashed: {detail}"),
        None => "The job crashed".into(),
    }
}

/// Decide how a run ended. A crash always fails the job; an error after Pause or Cancel is
/// just the job stopping.
pub(super) fn ending<T>(run: Result<Result<T, String>, String>, cancelled: bool) -> Ending<T> {
    match run {
        Err(crash) => Ending::Failed(crash),
        Ok(Ok(output)) => Ending::Completed(output),
        Ok(Err(_)) if cancelled => Ending::Stopped,
        Ok(Err(err)) => Ending::Failed(err),
    }
}

/// Write `ending` to the job row. `note` is stored as a completed job's message (a partly
/// saved batch says which images are missing). Returns the updated row, or `None` when there
/// is nothing to write or the status had already moved on (e.g. the user cancelled while it
/// finished, so it must stay cancelled).
pub(super) fn record_ending<T>(
    db: &Db,
    job_id: &str,
    ending: &Ending<T>,
    note: Option<&str>,
) -> Option<Job> {
    let (to, error) = match ending {
        Ending::Completed(_) => (JobStatus::Completed, note),
        Ending::Failed(err) => (JobStatus::Failed, Some(err.as_str())),
        Ending::Stopped => return None,
    };
    match db.transition_job(job_id, to, error) {
        Ok(Transition::Moved { job, .. }) => Some(job),
        Ok(Transition::Refused(job)) => {
            log::info!(
                "job {job_id} is already {}; not marking it {}",
                job.status.as_str(),
                to.as_str()
            );
            None
        }
        Err(e) => {
            log::warn!("job {job_id}: could not record the end of the run: {e}");
            None
        }
    }
}

/// Run `job` (already marked running) to the end and record how it ended.
pub(super) fn run(app: &AppHandle, job: &Job, cancel: &CancelToken) {
    let result = guarded(|| dispatch(app, job, cancel));
    let ending = ending(result, cancel.is_cancelled());
    finish(app, job, ending);
    if job.kind == JobKind::Generate.as_str() {
        generate::cleanup_job_previews(app, &job.id);
    }
}

fn dispatch(app: &AppHandle, job: &Job, cancel: &CancelToken) -> Result<JobOutput, String> {
    let state = app.state::<AppState>();
    let runtime = installed_runtime(&state.db)?;
    match JobKind::parse(&job.kind) {
        Some(JobKind::Generate) => {
            let params: Value =
                serde_json::from_str(&job.params_json).map_err(|e| e.to_string())?;
            let blueprint_id = params
                .get("blueprintId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "generate job missing blueprintId".to_string())?;
            let values: HashMap<String, Value> = match params.get("values") {
                Some(Value::Object(map)) => map.clone().into_iter().collect(),
                _ => HashMap::new(),
            };
            generate::run_generate(
                app,
                &state.db,
                &state.processes,
                cancel,
                job,
                blueprint_id,
                values,
                &runtime,
            )
            .map(JobOutput::Images)
        }
        Some(JobKind::PromptTool) => {
            if let Ok(args) = serde_json::from_str::<RunImageToPromptArgs>(&job.params_json) {
                return prompt_tools::run_image_to_prompt(
                    app,
                    &state.db,
                    &state.processes,
                    cancel,
                    &args,
                    &runtime,
                )
                .map(JobOutput::Prompt);
            }
            if let Ok(args) = serde_json::from_str::<RunPromptEnhanceArgs>(&job.params_json) {
                return prompt_tools::run_prompt_enhance(
                    app,
                    &state.db,
                    &state.processes,
                    cancel,
                    &args,
                    &runtime,
                )
                .map(JobOutput::Prompt);
            }
            Err("prompt-tool job has unrecognized params".into())
        }
        None => Err(format!("unsupported job kind: {}", job.kind)),
    }
}

/// Record the ending and send the one final event for it: "done" (with the Prompt Tools
/// result) or "error". Pause and Cancel already sent theirs.
fn finish(app: &AppHandle, job: &Job, ending: Ending<JobOutput>) {
    let state = app.state::<AppState>();
    // A partly saved batch still completes; its note says what is missing.
    let note = match &ending {
        Ending::Completed(JobOutput::Images(output)) => output.warning.as_deref(),
        _ => None,
    };
    let updated = match state.db.lock() {
        Ok(db) => record_ending(&db, &job.id, &ending, note),
        Err(e) => {
            log::warn!("job {}: {e}", job.id);
            None
        }
    };
    let Some(mut updated) = updated else {
        return;
    };
    let progress = match ending {
        Ending::Completed(JobOutput::Images(output)) => {
            log::info!("job {} saved {} image(s)", job.id, output.items.len());
            JobProgress::new(&job.id, "done", output.message)
        }
        Ending::Completed(JobOutput::Prompt(result)) => {
            // Keep the result on the job so History can show the prompt after a restart.
            if let Some(job) = save_prompt_result(&state.db, &updated, &result) {
                updated = job;
            }
            let message = if result.format == "enhance" {
                "Enhanced prompt ready"
            } else {
                "Prompt ready"
            };
            JobProgress {
                text: Some(result.prompt.clone()),
                result: Some(result),
                ..JobProgress::new(&job.id, "done", message)
            }
        }
        Ending::Failed(err) => {
            log::error!("{} job {} failed: {err}", job.kind, job.id);
            JobProgress::new(&job.id, "error", err)
        }
        Ending::Stopped => return,
    };
    let _ = progress.emit(app);
    let _ = JobUpdated(updated).emit(app);
    emit_history_changed(app);
}

fn save_prompt_result(
    db: &std::sync::Mutex<Db>,
    job: &Job,
    result: &PromptToolResult,
) -> Option<Job> {
    let mut params: Value =
        serde_json::from_str(&job.params_json).unwrap_or_else(|_| serde_json::json!({}));
    let obj = params.as_object_mut()?;
    obj.insert("result".into(), serde_json::to_value(result).ok()?);
    let db = db.lock().ok()?;
    db.update_job_params(&job.id, &params.to_string()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::temp_db;

    #[test]
    fn a_panic_becomes_an_error_and_always_fails_the_job() {
        let run = guarded::<()>(|| panic!("boom"));
        assert_eq!(run, Err("The job crashed: boom".to_string()));
        // Even after Cancel: a crash is never "just stopping".
        assert_eq!(
            ending(run, true),
            Ending::Failed("The job crashed: boom".into())
        );
        let run = guarded::<()>(|| panic!("{}", String::from("formatted")));
        assert_eq!(run, Err("The job crashed: formatted".to_string()));
    }

    #[test]
    fn errors_after_pause_or_cancel_are_a_stop_not_a_failure() {
        assert_eq!(
            ending::<()>(Ok(Err("cancelled".into())), true),
            Ending::Stopped
        );
        assert_eq!(
            ending::<()>(Ok(Err("Comfy died".into())), false),
            Ending::Failed("Comfy died".into())
        );
        assert_eq!(ending(Ok(Ok(3)), false), Ending::Completed(3));
    }

    #[test]
    fn a_crashed_run_leaves_the_job_failed_not_running() {
        let t = temp_db();
        let created = t.db.create_job("generate", "{}").unwrap();
        let job = t.db.start_next_job().unwrap().unwrap();
        assert_eq!(job.id, created.id);

        let ending = ending(guarded::<()>(|| panic!("index out of bounds")), false);
        // A note only belongs on a completed job; a failure keeps its own message.
        let failed = record_ending(&t.db, &job.id, &ending, Some("ignored")).unwrap();
        assert_eq!(failed.status, JobStatus::Failed);
        assert_eq!(
            failed.error.as_deref(),
            Some("The job crashed: index out of bounds")
        );
    }

    #[test]
    fn a_run_that_finishes_after_cancel_stays_cancelled() {
        let t = temp_db();
        t.db.create_job("generate", "{}").unwrap();
        let job = t.db.start_next_job().unwrap().unwrap();
        t.db.transition_job(&job.id, JobStatus::Cancelled, Some("Cancelled by user"))
            .unwrap();

        assert!(record_ending(&t.db, &job.id, &Ending::Completed(()), None).is_none());
        assert!(record_ending::<()>(&t.db, &job.id, &Ending::Stopped, None).is_none());
        let job = t.db.get_job(&job.id).unwrap().unwrap();
        assert_eq!(job.status, JobStatus::Cancelled);
        assert_eq!(job.error.as_deref(), Some("Cancelled by user"));
    }

    #[test]
    fn a_partly_saved_batch_completes_with_its_note() {
        let t = temp_db();
        t.db.create_job("generate", "{}").unwrap();
        let job = t.db.start_next_job().unwrap().unwrap();
        let note = "Saved 1 of 2 images. Not saved: b.png: HTTP 404";

        let done = record_ending(&t.db, &job.id, &Ending::Completed(()), Some(note)).unwrap();
        assert_eq!(done.status, JobStatus::Completed);
        assert_eq!(done.error.as_deref(), Some(note));
    }
}
