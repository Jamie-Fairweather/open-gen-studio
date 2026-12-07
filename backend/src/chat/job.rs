//! One chat model call as a GPU job (`JobKind::Chat`), on the one job queue like every other
//! job that needs ComfyUI.
//!
//! The job's params ([`ChatLlmParams`]) hold the whole conversation, the chat model, and the
//! pictures to show it. A run starts ComfyUI, frees the card only when another kind of model
//! (or something unknown) is on it ([`vram::make_room`]: back-to-back chat calls keep the
//! model loaded), stages the pictures, each shrunk to the size the token budget gave it, and
//! makes one call ([`run_conversation`], which picks a fresh seed every time). The job runner sends the reply on to the chat channel
//! ([`super::events`]); the reasoning rides only there, never on the job row.
//!
//! Its status lines go on `jobs://progress` with the job's chat marker:
//! - "Loading models…" while the card is freed or the chat model loads;
//! - "Reading the conversation…" before the first token, when the model is already loaded;
//! - "Thinking…" with the tokens written so far.

use super::agent::conversation::Conversation;
use super::agent::graph::ChatSampling;
use super::agent::parse::{AgentReply, ReplyError};
use super::agent::run::{run_conversation, RunError};
use crate::comfy::supervisor::StartReason;
use crate::comfy::{self, ProcessState};
use crate::db::{Db, Job, RuntimeInstall};
use crate::gpu_jobs::vram::{self, ModelKind};
use crate::gpu_jobs::CancelToken;
use crate::ipc::{ChatJobRef, JobProgress, JobStage};
use crate::prompt_tools::{self, PromptToolsModelId, StagedInput};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::AppHandle;
use tauri_specta::Event;

/// The status line before the first token while the chat model is already loaded.
const READING: &str = "Reading the conversation…";
/// The status line while the model writes, with the tokens written so far.
const THINKING: &str = "Thinking…";

/// What a chat model job stores in `jobs.params_json`.
///
/// `imagePaths` is the key Image to Prompt uses, so the library stores the paths relative to
/// its folder (`JOB_PATH_FIELDS`) and the upload sweep keeps every file a waiting chat job
/// still shows.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChatLlmParams {
    /// The assistant message whose turn queued the call. Every event of the job carries it.
    pub(crate) chat: ChatJobRef,
    /// The chat model (a Prompt Tools model). Uninstalling it is refused while the job waits.
    pub(crate) model: PromptToolsModelId,
    /// Let the model reason before it answers.
    pub(crate) thinking: bool,
    /// Most tokens the answer may take, reasoning included.
    pub(crate) max_length: u32,
    /// The pictures to show the model, in the order of the conversation's picture markers
    /// ([`Conversation::picture_handles`]).
    #[serde(default)]
    pub(crate) image_paths: Vec<String>,
    /// The conversation so far.
    pub(crate) conversation: Conversation,
}

impl ChatLlmParams {
    /// Read a chat model job's stored params.
    ///
    /// # Errors
    /// When the text is not a chat model job's params.
    pub(crate) fn parse(params_json: &str) -> Result<Self, String> {
        serde_json::from_str(params_json).map_err(|e| format!("invalid chat job params: {e}"))
    }

    /// The params as stored in `jobs.params_json`.
    pub(crate) fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }

    /// Each picture to stage, in marker order: its file and the longest side the token
    /// budget sends it at ([`super::agent::conversation::PicturePart::max_side`]). The paths
    /// and the conversation's pictures are written together, in the same order; should they
    /// ever differ in number, the extra paths get no size, and the call refuses the count.
    fn pictures(&self) -> Vec<(String, Option<u32>)> {
        let sizes = self.conversation.pictures();
        self.image_paths
            .iter()
            .enumerate()
            .map(|(i, path)| (path.clone(), sizes.get(i).and_then(|p| p.max_side)))
            .collect()
    }

    /// How the call samples.
    fn sampling(&self) -> ChatSampling {
        ChatSampling {
            thinking: self.thinking,
            max_length: self.max_length,
        }
    }
}

/// What a chat model call gave back: the reply, or why the model's answer can't be used
/// (the turn retries once with that error, so it stays typed).
pub(crate) type ChatReply = Result<AgentReply, ReplyError>;

/// Run chat model job `job` with `params` to the end, reporting its steps on the job.
///
/// # Errors
/// When the chat model isn't installed, ComfyUI can't start or run the graph, a picture
/// can't be staged, or the run stopped (`"cancelled"`). An answer that can't be used is no
/// error here: it comes back as `Ok(Err(…))`.
pub(crate) fn run_chat_llm(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    cancel: &CancelToken,
    job: &Job,
    params: &ChatLlmParams,
    runtime: &RuntimeInstall,
) -> Result<ChatReply, String> {
    let warm = !vram::needs_free(vram::global().loaded(), ModelKind::Chat);
    report(app, job, JobStage::Start, waiting_line(warm));
    let model = prompt_tools::model_for_run(app, Some(params.model))?;
    let port = comfy::supervisor::ensure_running(app, db, processes, runtime, |reason| {
        report(app, job, JobStage::Start, start_line(reason));
    })?;
    if cancel.stop_requested() {
        return Err("cancelled".into());
    }
    let warm = vram::make_room(port, ModelKind::Chat);
    // Deleted from ComfyUI's input folder when this run ends, however it ends.
    let staged = prompt_tools::stage_chat_images(app, &params.pictures())?;
    let filenames: Vec<String> = staged.iter().map(StagedInput::filename).collect();

    report(app, job, JobStage::Run, waiting_line(warm));
    let run = run_conversation(
        port,
        model,
        &params.conversation,
        &filenames,
        params.sampling(),
        cancel,
        &mut |written, most| {
            let _ = thinking_progress(job, written, most).emit(app);
        },
    );
    settle(run, || comfy::crash_message(processes))
}

/// The status line before the first token: the chat model is loaded already (`warm`), or
/// it has to load first.
fn waiting_line(warm: bool) -> &'static str {
    if warm {
        READING
    } else {
        vram::LOADING_MODELS
    }
}

/// The status line while ComfyUI starts or restarts for the call.
fn start_line(reason: StartReason) -> &'static str {
    match reason {
        StartReason::NotRunning => "Starting runtime…",
        StartReason::NodesChanged => "Restarting runtime to load new nodes…",
        StartReason::LaunchOptionsChanged => "Restarting runtime with your new settings…",
    }
}

/// Send `message` at `stage` on the job's progress events.
fn report(app: &AppHandle, job: &Job, stage: JobStage, message: &str) {
    let _ = JobProgress::new(job, stage, message).emit(app);
}

/// The "Thinking…" step event: `written` tokens of at most `most`.
fn thinking_progress(job: &Job, written: u32, most: u32) -> JobProgress {
    JobProgress {
        step: Some(written),
        max: Some(most),
        ..JobProgress::new(job, JobStage::Step, THINKING)
    }
}

/// The job's result from what the call returned. A stop is `"cancelled"` (the runner then
/// records the pause or cancel), and a ComfyUI that died under the call says so with its log
/// tail (`crashed`) instead of the socket error it left behind.
fn settle(
    run: Result<AgentReply, RunError>,
    crashed: impl FnOnce() -> Option<String>,
) -> Result<ChatReply, String> {
    match run {
        Ok(reply) => Ok(Ok(reply)),
        Err(RunError::Reply(err)) => Ok(Err(err)),
        Err(RunError::Cancelled) => Err("cancelled".into()),
        Err(RunError::Comfy(err)) => Err(crashed().unwrap_or(err)),
        Err(err @ RunError::PictureCount { .. }) => Err(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::agent::conversation::{PicturePart, Turn, UserPart};
    use crate::db::{JobKind, JobStatus};

    fn params() -> ChatLlmParams {
        ChatLlmParams {
            chat: ChatJobRef {
                thread_id: "t1".into(),
                message_id: "m1".into(),
            },
            model: PromptToolsModelId::Qwen9B,
            thinking: true,
            max_length: 4096,
            image_paths: vec!["C:/lib/chat/t1/inputs/a.png".into()],
            conversation: Conversation {
                turns: vec![Turn::User(vec![
                    UserPart::Picture("img_1".into()),
                    UserPart::Text("Make the coat red".into()),
                ])],
                ..Conversation::default()
            },
        }
    }

    #[test]
    fn the_params_parse_back_with_the_conversation_and_the_marker() {
        let json = params().to_json();
        assert!(json.contains(r#""imagePaths":["#), "{json}");
        assert!(json.contains(r#""maxLength":4096"#), "{json}");
        let back = ChatLlmParams::parse(&json).unwrap();
        assert_eq!(back.model, PromptToolsModelId::Qwen9B);
        assert_eq!(back.image_paths, params().image_paths);
        assert_eq!(back.conversation.picture_handles(), ["img_1"]);
        assert_eq!(
            back.sampling(),
            ChatSampling {
                thinking: true,
                max_length: 4096
            }
        );

        // Every event of the job carries the chat marker.
        let job = Job {
            id: "j".into(),
            status: JobStatus::Running,
            kind: JobKind::Chat,
            params_json: json,
            error: None,
            created_at: 0,
            updated_at: 0,
        };
        let event = thinking_progress(&job, 12, 4096);
        assert_eq!(event.kind, JobKind::Chat);
        assert_eq!(event.chat, Some(params().chat));
        assert_eq!(
            (event.stage, event.message.as_str()),
            (JobStage::Step, THINKING)
        );
        assert_eq!((event.step, event.max), (Some(12), Some(4096)));

        assert!(ChatLlmParams::parse(r#"{"blueprintId":"b"}"#)
            .unwrap_err()
            .starts_with("invalid chat job params"));
    }

    #[test]
    fn each_picture_is_staged_at_the_size_the_budget_gave_it() {
        let mut p = params();
        p.image_paths = vec!["a.png".into(), "b.png".into(), "c.png".into()];
        p.conversation.turns = vec![Turn::User(vec![
            UserPart::Picture(PicturePart {
                handle: "img_1".into(),
                max_side: Some(512),
            }),
            UserPart::Text("Blend them".into()),
            UserPart::Picture(PicturePart {
                handle: "img_2".into(),
                max_side: Some(1024),
            }),
            UserPart::Picture("img_3".into()),
        ])];
        assert_eq!(
            p.pictures(),
            [
                ("a.png".to_string(), Some(512)),
                ("b.png".to_string(), Some(1024)),
                ("c.png".to_string(), None),
            ]
        );
        // A path with no picture marker gets no size (the call then refuses the count).
        p.image_paths.push("d.png".into());
        assert_eq!(p.pictures()[3], ("d.png".to_string(), None));
    }

    #[test]
    fn the_line_before_the_first_token_says_whether_the_model_loads() {
        assert_eq!(waiting_line(true), "Reading the conversation…");
        assert_eq!(waiting_line(false), "Loading models…");
    }

    #[test]
    fn an_unusable_answer_stays_typed_and_a_stop_is_cancelled() {
        let no_crash = || None;
        assert_eq!(
            settle(Err(RunError::Reply(ReplyError::OutOfRoom)), no_crash),
            Ok(Err(ReplyError::OutOfRoom))
        );
        assert_eq!(
            settle(Err(RunError::Cancelled), no_crash),
            Err("cancelled".into())
        );
        assert_eq!(
            settle(Err(RunError::Comfy("socket closed".into())), no_crash),
            Err("socket closed".into())
        );
        assert_eq!(
            settle(Err(RunError::Comfy("socket closed".into())), || Some(
                "ComfyUI stopped: out of memory".into()
            )),
            Err("ComfyUI stopped: out of memory".into())
        );
        assert_eq!(
            settle(
                Err(RunError::PictureCount {
                    markers: 1,
                    images: 0
                }),
                no_crash
            ),
            Err("The conversation shows 1 pictures but 0 images were sent.".into())
        );
    }
}
