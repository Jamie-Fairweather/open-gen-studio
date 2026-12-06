//! The job runner: runs one GPU job for the worker (generate, upscale, Prompt Tools, Select
//! by name, Remove background or a chat model call) and records how it ended. A panic is
//! caught here and always ends the running job as failed, so it can't kill the worker or
//! leave the job "running". A job a chat turn queued also reports its ending on the chat
//! channel ([`crate::chat::events`]).

use super::control::{emit_history_changed, installed_runtime, CANCELLED_BY_USER};
use super::lane::CancelToken;
use crate::chat::events::{self as chat_events, ChatJobEnding};
use crate::chat::job::{run_chat_llm, ChatLlmParams, ChatReply};
use crate::commands::AppState;
use crate::db::JobKind;
use crate::db::{Db, Job, JobStatus, Transition};
use crate::download;
use crate::generate::{self, GenerateOutput, SelectMaskOutcome};
use crate::ipc::{
    GenerateParams, JobProgress, JobStage, JobStopRequest, JobUpdated, RemoveBackgroundParams,
    SelectMaskParams, UpscaleImageParams,
};
use crate::prompt_tools::{
    self, PromptToolsOutput, PromptToolsResult, RunImageToPromptArgs, RunPromptEnhanceArgs,
};
use serde_json::Value;
use std::any::Any;
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// What a finished run produced.
pub(super) enum JobOutput {
    /// Generate, upscale or Remove background: the gallery rows it saved (and a note when
    /// part of a batch is missing).
    Images(GenerateOutput),
    /// Prompt Tools: the prompt it wrote, and the model's reasoning when it thought first.
    Prompt(PromptToolsOutput),
    /// Select by name: the mask it made, or that nothing matched.
    Mask(SelectMaskOutcome),
    /// A chat model call: the reply (its reasoning included), or why the answer can't be
    /// used. Neither is saved with the job; both go to the chat channel.
    Chat(ChatReply),
}

/// How a run ended, which decides the job's final status. The worker records it; Pause and
/// Cancel only asked the run to stop.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ending<T> {
    /// It finished: `running` -> `completed`. Also when a pause landed after the work was
    /// done: a late pause is a no-op.
    Completed(T),
    /// It failed or crashed: `running` -> `failed` with this message.
    Failed(String),
    /// It stopped because the user paused it: `running` -> `paused` (parked, holding the
    /// lane until resumed or cancelled).
    Paused,
    /// The user cancelled it: `running` -> `cancelled`.
    Cancelled,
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

/// Decide how a run ended from what the work returned and what the user asked for while it
/// ran (`request`, read after the work returned).
///
/// - A crash always fails the job.
/// - Cancel always ends it cancelled, even when the work got to the end first.
/// - Pause parks it only when the work actually stopped. Work that finished anyway completes:
///   a pause that lands after the work is done is a no-op.
/// - An error after Pause is the job stopping, not a failure.
pub(super) fn ending<T>(
    run: Result<Result<T, String>, String>,
    request: Option<JobStopRequest>,
) -> Ending<T> {
    match (run, request) {
        (Err(crash), _) => Ending::Failed(crash),
        (Ok(_), Some(JobStopRequest::Cancel)) => Ending::Cancelled,
        (Ok(Ok(output)), _) => Ending::Completed(output),
        (Ok(Err(_)), Some(JobStopRequest::Pause)) => Ending::Paused,
        (Ok(Err(err)), None) => Ending::Failed(err),
    }
}

/// Write `ending` to the running job's row. `note` is stored as a completed job's message (a
/// partly saved batch says which images are missing). Returns the updated row, or `None` when
/// the status had already moved on (nothing else changes a running job, so this is only a
/// safety net) or on a DB error.
pub(super) fn record_ending<T>(
    db: &Db,
    job_id: &str,
    ending: &Ending<T>,
    note: Option<&str>,
) -> Option<Job> {
    let (to, error) = match ending {
        Ending::Completed(_) => (JobStatus::Completed, note),
        Ending::Failed(err) => (JobStatus::Failed, Some(err.as_str())),
        Ending::Paused => (JobStatus::Paused, None),
        Ending::Cancelled => (JobStatus::Cancelled, Some(CANCELLED_BY_USER)),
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

thread_local! {
    /// True on the worker thread while it runs a job.
    static ON_JOB_THREAD: Cell<bool> = const { Cell::new(false) };
}

/// True when the calling code runs inside a GPU job. That job owns ComfyUI, so it may stop
/// it at once, and must never wait for the running job (itself) to finish.
pub fn on_job_thread() -> bool {
    ON_JOB_THREAD.with(Cell::get)
}

/// Marks this thread as running a job until dropped.
struct JobThread;

impl JobThread {
    fn enter() -> Self {
        ON_JOB_THREAD.with(|c| c.set(true));
        Self
    }
}

impl Drop for JobThread {
    fn drop(&mut self) {
        ON_JOB_THREAD.with(|c| c.set(false));
    }
}

/// Run `job` (already marked running) to the end and record how it ended.
pub(super) fn run(app: &AppHandle, job: &Job, cancel: &CancelToken) {
    // The token is also this thread's download control while the job runs, so a node install,
    // pip run or transfer inside the job stops on Pause / Cancel too.
    let result = {
        let _job_thread = JobThread::enter();
        guarded(|| download::with_control(cancel.control(), || dispatch(app, job, cancel)))
    };
    let ending = ending(result, cancel.request());
    finish(app, job, ending);
    // Live previews, and the result a Select by name or Remove background run checks first.
    if matches!(
        job.kind,
        JobKind::Generate | JobKind::Upscale | JobKind::SelectMask | JobKind::RemoveBackground
    ) {
        generate::cleanup_job_previews(app, &job.id);
    }
}

fn dispatch(app: &AppHandle, job: &Job, cancel: &CancelToken) -> Result<JobOutput, String> {
    let state = app.state::<AppState>();
    let runtime = installed_runtime(&state.db)?;
    match job.kind {
        JobKind::Generate => {
            let params = GenerateParams::parse(&job.params_json)?;
            generate::run_generate(
                app,
                &state.db,
                &state.processes,
                cancel,
                job,
                &params,
                &runtime,
            )
            .map(JobOutput::Images)
        }
        JobKind::Upscale => {
            let params = UpscaleImageParams::parse(&job.params_json)?;
            generate::run_upscale(
                app,
                &state.db,
                &state.processes,
                cancel,
                job,
                &params,
                &runtime,
            )
            .map(JobOutput::Images)
        }
        JobKind::PromptTools => {
            if let Ok(args) = RunImageToPromptArgs::parse(&job.params_json) {
                return prompt_tools::run_image_to_prompt(
                    app,
                    &job.id,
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
                    &job.id,
                    &state.db,
                    &state.processes,
                    cancel,
                    &args,
                    &runtime,
                )
                .map(JobOutput::Prompt);
            }
            Err("Prompt Tools job has unrecognized params".into())
        }
        JobKind::SelectMask => {
            let params = SelectMaskParams::parse(&job.params_json)?;
            generate::run_select_mask(
                app,
                &state.db,
                &state.processes,
                cancel,
                job,
                &params,
                &runtime,
            )
            .map(JobOutput::Mask)
        }
        JobKind::RemoveBackground => {
            let params = RemoveBackgroundParams::parse(&job.params_json)?;
            generate::run_remove_background(
                app,
                &state.db,
                &state.processes,
                cancel,
                job,
                &params,
                &runtime,
            )
            .map(JobOutput::Images)
        }
        JobKind::Chat => {
            let params = ChatLlmParams::parse(&job.params_json)?;
            run_chat_llm(
                app,
                &state.db,
                &state.processes,
                cancel,
                job,
                &params,
                &runtime,
            )
            .map(JobOutput::Chat)
        }
    }
}

/// Record the ending and send the one final event for it: "done" (with the Prompt Tools
/// result, or Select by name's mask), "error", "paused" or "cancelled". Pause and Cancel only
/// sent "pausing" / "cancelling"; this is where the job really stopped. A job a chat turn
/// queued also tells the chat channel how it ended ([`chat_ending`]).
fn finish(app: &AppHandle, job: &Job, ending: Ending<JobOutput>) {
    let state = app.state::<AppState>();
    // A partly saved batch still completes; its note says what is missing.
    let note = match &ending {
        Ending::Completed(JobOutput::Images(output)) => output.warning.as_deref(),
        _ => None,
    };
    let updated = match state.db.lock() {
        Ok(db) => match unusable_reply(&ending) {
            Some(failed) => record_ending(&db, &job.id, &failed, None),
            None => record_ending(&db, &job.id, &ending, note),
        },
        Err(e) => {
            log::warn!("job {}: {e}", job.id);
            None
        }
    };
    let Some(mut updated) = updated else {
        return;
    };
    let chat = chat_ending(&ending);
    let progress = match ending {
        Ending::Completed(JobOutput::Images(output)) => {
            log::info!("job {} saved {} image(s)", job.id, output.items.len());
            JobProgress::new(job, JobStage::Done, output.message)
        }
        Ending::Completed(JobOutput::Prompt(output)) => {
            // Keep the result on the job so History can show the prompt after a restart. The
            // reasoning is not part of it: it rides only on the "done" event.
            if let Some(job) = save_prompt_result(&state.db, &updated, &output.result) {
                updated = job;
            }
            prompt_done(job, output)
        }
        Ending::Completed(JobOutput::Mask(outcome)) => JobProgress {
            mask_path: outcome.mask_path,
            ..JobProgress::new(job, JobStage::Done, outcome.message)
        },
        Ending::Completed(JobOutput::Chat(Ok(_))) => chat_done(job),
        Ending::Completed(JobOutput::Chat(Err(err))) => {
            log::warn!("chat job {}: the answer can't be used: {err}", job.id);
            JobProgress::new(job, JobStage::Error, err.to_string())
        }
        Ending::Failed(err) => {
            log::error!("{} job {} failed: {err}", job.kind.as_str(), job.id);
            JobProgress::new(job, JobStage::Error, err)
        }
        Ending::Paused => {
            // Parked, not finished: History does not change.
            let _ = JobUpdated::new(updated.clone()).emit(app);
            let _ = JobProgress::new(job, JobStage::Paused, "Paused").emit(app);
            chat_events::job_ended(&updated, chat);
            return;
        }
        Ending::Cancelled => JobProgress::new(job, JobStage::Cancelled, "Cancelled"),
    };
    let _ = progress.emit(app);
    let _ = JobUpdated::new(updated.clone()).emit(app);
    emit_history_changed(app);
    chat_events::job_ended(&updated, chat);
}

/// The failed ending the job row records for a chat call whose answer can't be used (the
/// reason is its error); `None` for every other ending, which is recorded as it is.
fn unusable_reply(ending: &Ending<JobOutput>) -> Option<Ending<()>> {
    match ending {
        Ending::Completed(JobOutput::Chat(Err(err))) => Some(Ending::Failed(err.to_string())),
        _ => None,
    }
}

/// How the chat channel hears of `ending`. Only a job with a chat marker sends it
/// ([`chat_events::job_ended`]).
fn chat_ending(ending: &Ending<JobOutput>) -> ChatJobEnding {
    match ending {
        Ending::Completed(JobOutput::Chat(Ok(reply))) => ChatJobEnding::Reply(reply.clone()),
        Ending::Completed(JobOutput::Chat(Err(err))) => ChatJobEnding::BadReply(err.clone()),
        Ending::Completed(JobOutput::Images(output)) => ChatJobEnding::Completed {
            mask_path: None,
            message: output.message.clone(),
        },
        Ending::Completed(JobOutput::Mask(outcome)) => ChatJobEnding::Completed {
            mask_path: outcome.mask_path.clone(),
            message: outcome.message.clone(),
        },
        // Chat never queues Prompt Tools jobs.
        Ending::Completed(JobOutput::Prompt(_)) => ChatJobEnding::Completed {
            mask_path: None,
            message: String::new(),
        },
        Ending::Failed(err) => ChatJobEnding::Failed(err.clone()),
        Ending::Paused => ChatJobEnding::Paused,
        Ending::Cancelled => ChatJobEnding::Cancelled,
    }
}

/// The "done" event of a chat model call. The reply and its reasoning go to the chat channel
/// only ([`chat_ending`]): the event and the job row carry neither.
fn chat_done(job: &Job) -> JobProgress {
    JobProgress::new(job, JobStage::Done, "Reply ready")
}

/// The "done" event of a Prompt Tools job: its prompt, its result, and the reasoning (the
/// only place the reasoning goes).
fn prompt_done(job: &Job, output: PromptToolsOutput) -> JobProgress {
    let PromptToolsOutput { result, reasoning } = output;
    let message = if result.format == "enhance" {
        "Enhanced prompt ready"
    } else {
        "Prompt ready"
    };
    JobProgress {
        text: Some(result.prompt.clone()),
        result: Some(result),
        reasoning,
        ..JobProgress::new(job, JobStage::Done, message)
    }
}

fn save_prompt_result(
    db: &std::sync::Mutex<Db>,
    job: &Job,
    result: &PromptToolsResult,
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
    use JobStopRequest::{Cancel, Pause};

    fn status(db: &Db, id: &str) -> JobStatus {
        db.get_job(id).unwrap().unwrap().status
    }

    #[test]
    fn a_panic_becomes_an_error_and_always_fails_the_job() {
        let run = guarded::<()>(|| panic!("boom"));
        assert_eq!(run, Err("The job crashed: boom".to_string()));
        // Even after Cancel: a crash is never "just stopping".
        assert_eq!(
            ending(run, Some(Cancel)),
            Ending::Failed("The job crashed: boom".into())
        );
        let run = guarded::<()>(|| panic!("{}", String::from("formatted")));
        assert_eq!(run, Err("The job crashed: formatted".to_string()));
    }

    #[test]
    fn errors_after_pause_or_cancel_are_a_stop_not_a_failure() {
        assert_eq!(
            ending::<()>(Ok(Err("cancelled".into())), Some(Pause)),
            Ending::Paused
        );
        assert_eq!(
            ending::<()>(Ok(Err("cancelled".into())), Some(Cancel)),
            Ending::Cancelled
        );
        assert_eq!(
            ending::<()>(Ok(Err("Comfy died".into())), None),
            Ending::Failed("Comfy died".into())
        );
        assert_eq!(ending(Ok(Ok(3)), None), Ending::Completed(3));
    }

    #[test]
    fn a_pause_that_lands_after_the_work_finished_is_a_no_op() {
        // The work saved its images and returned OK, but Pause arrived meanwhile.
        assert_eq!(ending(Ok(Ok(3)), Some(Pause)), Ending::Completed(3));

        let t = temp_db();
        let late = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        let next = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, late);

        let done = record_ending(&t.db, &late, &Ending::Completed(()), None).unwrap();
        assert_eq!(done.status, JobStatus::Completed);
        assert_eq!(
            t.db.start_next_job().unwrap().unwrap().id,
            next,
            "nothing is parked, so the queue moves on"
        );
    }

    #[test]
    fn only_work_that_stopped_on_pause_is_parked() {
        let t = temp_db();
        let paused = t.db.create_job(JobKind::Generate, "{}").unwrap().id;
        t.db.create_job(JobKind::Generate, "{}").unwrap();
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, paused);
        // Until the worker records the ending the job is still running.
        assert_eq!(status(&t.db, &paused), JobStatus::Running);

        let ending = ending::<()>(Ok(Err("cancelled".into())), Some(Pause));
        let parked = record_ending(&t.db, &paused, &ending, None).unwrap();
        assert_eq!(parked.status, JobStatus::Paused);
        assert_eq!(parked.error, None);
        assert!(
            t.db.start_next_job().unwrap().is_none(),
            "the parked job holds the lane until resumed or cancelled"
        );
    }

    #[test]
    fn cancel_ends_the_job_cancelled_even_when_the_work_finished_first() {
        assert_eq!(ending(Ok(Ok(3)), Some(Cancel)), Ending::Cancelled);

        let t = temp_db();
        t.db.create_job(JobKind::Generate, "{}").unwrap();
        let job = t.db.start_next_job().unwrap().unwrap();
        let cancelled = record_ending::<()>(&t.db, &job.id, &Ending::Cancelled, None).unwrap();
        assert_eq!(cancelled.status, JobStatus::Cancelled);
        assert_eq!(cancelled.error.as_deref(), Some(CANCELLED_BY_USER));
    }

    #[test]
    fn a_crashed_run_leaves_the_job_failed_not_running() {
        let t = temp_db();
        let created = t.db.create_job(JobKind::Generate, "{}").unwrap();
        let job = t.db.start_next_job().unwrap().unwrap();
        assert_eq!(job.id, created.id);

        let ending = ending(guarded::<()>(|| panic!("index out of bounds")), None);
        // A note only belongs on a completed job; a failure keeps its own message.
        let failed = record_ending(&t.db, &job.id, &ending, Some("ignored")).unwrap();
        assert_eq!(failed.status, JobStatus::Failed);
        assert_eq!(
            failed.error.as_deref(),
            Some("The job crashed: index out of bounds")
        );
    }

    #[test]
    fn an_ending_never_rewrites_a_finished_job() {
        let t = temp_db();
        t.db.create_job(JobKind::Generate, "{}").unwrap();
        let job = t.db.start_next_job().unwrap().unwrap();
        t.db.transition_job(&job.id, JobStatus::Cancelled, Some(CANCELLED_BY_USER))
            .unwrap();

        assert!(record_ending(&t.db, &job.id, &Ending::Completed(()), None).is_none());
        assert!(record_ending::<()>(&t.db, &job.id, &Ending::Paused, None).is_none());
        let job = t.db.get_job(&job.id).unwrap().unwrap();
        assert_eq!(job.status, JobStatus::Cancelled);
        assert_eq!(job.error.as_deref(), Some(CANCELLED_BY_USER));
    }

    #[test]
    fn a_partly_saved_batch_completes_with_its_note() {
        let t = temp_db();
        t.db.create_job(JobKind::Generate, "{}").unwrap();
        let job = t.db.start_next_job().unwrap().unwrap();
        let note = "Saved 1 of 2 images. Not saved: b.png: HTTP 404";

        let done = record_ending(&t.db, &job.id, &Ending::Completed(()), Some(note)).unwrap();
        assert_eq!(done.status, JobStatus::Completed);
        assert_eq!(done.error.as_deref(), Some(note));
    }

    #[test]
    fn the_reasoning_rides_on_the_done_event_and_is_never_saved_with_the_job() {
        let output = PromptToolsOutput {
            result: PromptToolsResult {
                prompt: "A red fox in snow.".into(),
                negative: None,
                provider: "qwen3.5-9b".into(),
                format: "enhance".into(),
                target: "flux".into(),
            },
            reasoning: Some("The user wants a fox.".into()),
        };

        let (shared, ids) = crate::db::job_tests::shared_db_with(&[JobKind::PromptTools]);
        let job = shared.db.lock().unwrap().get_job(&ids[0]).unwrap().unwrap();
        let saved = save_prompt_result(&shared.db, &job, &output.result).unwrap();
        assert!(saved.params_json.contains("A red fox in snow."));
        assert!(!saved.params_json.contains("The user wants a fox."));

        let done = prompt_done(&job, output);
        assert_eq!(done.stage, JobStage::Done);
        assert_eq!(done.message, "Enhanced prompt ready");
        assert_eq!(done.text.as_deref(), Some("A red fox in snow."));
        assert_eq!(done.reasoning.as_deref(), Some("The user wants a fox."));
    }

    /// A running chat model job in `t`.
    fn running_chat_job(t: &crate::db::job_tests::TempDb) -> Job {
        let params = r#"{"chat":{"threadId":"t1","messageId":"m1"},"model":"qwen3.5-9b",
            "thinking":true,"maxLength":4096,"imagePaths":[],"conversation":{}}"#;
        t.db.create_job(JobKind::Chat, params).unwrap();
        t.db.start_next_job().unwrap().unwrap()
    }

    #[test]
    fn a_chat_reply_and_its_reasoning_go_only_to_the_chat_channel() {
        let reply = crate::chat::AgentReply {
            text: "Making the coat red.".into(),
            reasoning: Some("One edit will do.".into()),
            call: None,
            echo: "Making the coat red.".into(),
            dropped_tail: false,
        };
        let t = temp_db();
        let job = running_chat_job(&t);
        let ending = Ending::Completed(JobOutput::Chat(Ok(reply.clone())));

        assert!(unusable_reply(&ending).is_none());
        let done = record_ending(&t.db, &job.id, &ending, None).unwrap();
        assert_eq!(done.status, JobStatus::Completed);
        assert_eq!(done.error, None);
        assert!(!done.params_json.contains("One edit will do."));
        assert!(!done.params_json.contains("Making the coat red."));

        let event = chat_done(&job);
        assert_eq!(event.stage, JobStage::Done);
        assert_eq!((event.text, event.reasoning), (None, None));
        assert!(event.result.is_none());
        assert_eq!(event.chat.unwrap().message_id, "m1");

        assert_eq!(chat_ending(&ending), ChatJobEnding::Reply(reply));
    }

    #[test]
    fn an_answer_that_cant_be_used_fails_the_job_and_stays_typed_for_the_turn() {
        let t = temp_db();
        let job = running_chat_job(&t);
        let ending = Ending::Completed(JobOutput::Chat(Err(crate::chat::ReplyError::OutOfRoom)));

        let failed = unusable_reply(&ending).unwrap();
        let row = record_ending(&t.db, &job.id, &failed, None).unwrap();
        assert_eq!(row.status, JobStatus::Failed);
        assert_eq!(
            row.error.as_deref(),
            Some("The reasoning used up the answer length.")
        );
        assert_eq!(
            chat_ending(&ending),
            ChatJobEnding::BadReply(crate::chat::ReplyError::OutOfRoom)
        );
    }

    #[test]
    fn every_ending_of_a_tool_job_reaches_the_chat_channel() {
        let mask = Ending::Completed(JobOutput::Mask(SelectMaskOutcome {
            mask_path: Some("C:/lib/prompt-tools/upload_m.png".into()),
            message: "Selected".into(),
        }));
        assert_eq!(
            chat_ending(&mask),
            ChatJobEnding::Completed {
                mask_path: Some("C:/lib/prompt-tools/upload_m.png".into()),
                message: "Selected".into(),
            }
        );
        let images = Ending::Completed(JobOutput::Images(GenerateOutput {
            items: Vec::new(),
            warning: None,
            message: "Saved 1 image".into(),
        }));
        assert_eq!(
            chat_ending(&images),
            ChatJobEnding::Completed {
                mask_path: None,
                message: "Saved 1 image".into(),
            }
        );
        assert_eq!(
            chat_ending(&Ending::Failed("Comfy died".into())),
            ChatJobEnding::Failed("Comfy died".into())
        );
        assert_eq!(chat_ending(&Ending::Paused), ChatJobEnding::Paused);
        assert_eq!(chat_ending(&Ending::Cancelled), ChatJobEnding::Cancelled);
    }

    #[test]
    fn the_job_runs_with_its_token_as_the_thread_control() {
        let token = CancelToken::default();
        let checked = download::with_control(token.control(), || {
            assert_eq!(download::checkpoint(), Ok(()));
            token.pause();
            download::checkpoint()
        });
        assert_eq!(checked, Err(download::StepError::Paused));
        assert_eq!(download::checkpoint(), Ok(()), "only while the job runs");
    }
}
