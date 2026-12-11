//! The turn driver: runs each chat turn's [`TurnMachine`] against the real queue, in Rust,
//! so leaving the Chat page never stops a turn (spec #391, 4.5).
//!
//! A turn starts when a command writes the user's message and an empty assistant message
//! ([`super::start`]); [`Driver::start`] then feeds the machine the user's message. After
//! that it is driven by job endings: one thread listens on the chat channel
//! ([`crate::chat::events`]) and hands each ending to [`Driver::job_ended`]. Each
//! [`Action`] the machine asks for is run here:
//!
//! - a model call builds the conversation from the branch ([`History`], this turn's
//!   [`ChatPart`]s and the tool schemas, within the token budget) and queues a chat model
//!   job on the shared `prompt_tools_model`;
//! - a tool call is planned and queued with [`crate::chat::tools`];
//! - an inpaint's follow-up first copies the mask into `chat/<thread>/inputs/` and lists it
//!   on the message as `mask`, so the upload sweep can't delete it, then queues the inpaint
//!   with the copy;
//! - a job that finished becomes `output` assets (its gallery rows, by job id) and new
//!   picture handles, and the step's `<tool_response>` names them with their size, and says
//!   whether they have the aspect ratio the call asked for ([`shape_fields`]), and when the
//!   size it asked for was rounded, capped at the Blueprint's largest or won over the
//!   aspect (`size_note`, [`SizeChoice::note`]);
//! - a tool whose model isn't installed (WeVisOne-VL, an upscaler, a Blueprint) gets an
//!   `installModel` part, which the chat shows as an Install card (#476), and its
//!   `<tool_response>` names the model (`needs_model`).
//!
//! Every job goes next in line, ahead of waiting Image work (decision 11), and is listed in
//! `chat_turn_jobs`. Only those jobs drive a turn: a job retried from History or the queue
//! rail carries the chat marker but isn't listed, so it never wakes a turn that ended.
//!
//! Before each step it checks that the chat model, and the Blueprint the step runs on, are
//! still installed, and tells the machine when one isn't ([`Input::Missing`]).
//!
//! # Stop, pause and moving the library (spec 4.5)
//!
//! - [`Driver::stop`] (the `chat_stop` command) stops a thread's turn. A cancel or a clear
//!   from the queue rail reaches the turn as a cancelled job ending, which counts as Stop
//!   too. Either way the machine cancels the step's open jobs, and once the turn ends every
//!   job listed for it in `chat_turn_jobs` that is still waiting, running or paused is
//!   cancelled as well, so nothing is left behind. Finished results stay.
//! - A paused job holds the turn: its next step waits until the job is resumed and ends.
//! - While a library move holds the gate ([`crate::relocating::is_held`]) a turn starts no
//!   new step. The move's drain waits for the driver ([`Driver::hold_for_move`]), so no step
//!   is half done when the files move. A move that failed reopens the gate and the turns
//!   carry on ([`Driver::carry_on_after_move`]); a move that worked restarts the app, and
//!   startup recovery ([`super::recover`]) marks the turns interrupted.
//!
//! The message is written once per batch of actions, never per token: its status, text,
//! parts (handles only, never paths) and error, then `chat://message-updated`.

use super::history::{made_by, output_meta, History};
use super::machine::{
    Action, CallReason, Input, ModelCall, Outcome, Rules, TurnEnd, TurnMachine, INTERRUPTED_LINE,
};
use super::parts::{parts_json, ChatPart, InstallModelPart, ToolResultPart};
use crate::blueprints::Blueprint;
use crate::chat::agent::context::{build_conversation, estimate_tokens, sampling, ContextInput};
use crate::chat::agent::conversation::ToolCall;
use crate::chat::agent::handles::PictureRef;
use crate::chat::choice::edit::is_installed;
use crate::chat::choice::missing::NeedsModel;
use crate::chat::events::{ChatJobEnded, ChatJobEnding};
use crate::chat::job::ChatLlmParams;
use crate::chat::store::{self, ChatThreadSettings, MESSAGE_GONE, THREAD_GONE};
use crate::chat::tools::aspect::Aspect;
use crate::chat::tools::host::{AppToolHost, ToolHost};
use crate::chat::tools::schema::tool_schemas;
use crate::chat::tools::size::SizeChoice;
use crate::chat::tools::{self, FollowUp, JobSpec, Queued, ToolContext, ToolResult, ToolStep};
use crate::commands::AppState;
use crate::db::{
    AssetRole, ChatMessage, ChatMessageUpdate, ChatStatus, Db, Job, JobKind, JobStatus,
};
use crate::ipc::{ChatJobRef, ChatMessageUpdated, KeepUntouchedRecord};
use crate::prompt_tools::PromptToolsModelId;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// The queue chip's label for a chat model call.
pub(crate) const CHAT_JOB_LABEL: &str = "Chat";

/// What a `<tool_response>` says when a safety check blocked the step.
pub(crate) const BLOCKED_RESULT: &str = "Blocked by a safety check.";

/// Why a thread or a branch can't be deleted: a turn of its thread is running.
pub(crate) const DELETE_WHILE_RUNNING: &str =
    "Chat is still answering in this thread. Stop it first, then delete.";

/// Why the Blueprint button can't change a thread's Blueprint: a turn of the thread is running,
/// and it keeps the Blueprint it started with.
pub(crate) const PICK_WHILE_RUNNING: &str =
    "Chat is still answering in this thread. Wait for it to finish, or Stop it, then pick a model.";

/// What a `<tool_response>` says when the user stopped the step.
const STOPPED_RESULT: &str = "Stopped by the user.";

/// What the driver needs from the app. A trait so the tests run turns against a throwaway
/// DB and fake jobs; [`AppDriverHost`] is the app's version.
pub(crate) trait DriverHost {
    /// The tools' view of the app for one turn.
    type Tools<'a>: ToolHost
    where
        Self: 'a;

    /// The library's DB.
    fn db(&self) -> &Mutex<Db>;

    /// The library folder.
    ///
    /// # Errors
    /// When it can't be found.
    fn library(&self) -> Result<PathBuf, String>;

    /// The tools' host for the turn of chat message `chat`, whose jobs keep the user's
    /// words `instruction`.
    fn tools<'a>(&'a self, chat: &ChatJobRef, instruction: Option<&str>) -> Self::Tools<'a>;

    /// The chat model a new turn runs on: the shared `prompt_tools_model` choice.
    ///
    /// # Errors
    /// In plain words when no chat model is installed.
    fn chat_model(&self) -> Result<PromptToolsModelId, String>;

    /// True while `model` is installed.
    fn chat_model_ready(&self, model: PromptToolsModelId) -> bool;

    /// Queue a job of `kind` first in line, ahead of every waiting job
    /// ([`crate::gpu_jobs::enqueue_next`]).
    ///
    /// # Errors
    /// The queue's refusal.
    fn enqueue_next(&self, kind: JobKind, params_json: &str, label: &str) -> Result<Job, String>;

    /// Cancel job `job_id`, waiting or running.
    fn cancel_job(&self, job_id: &str);

    /// Tell the screens `message` changed.
    fn message_updated(&self, message: &ChatMessage);

    /// True while a library move holds the gate ([`crate::relocating::is_held`]): no turn
    /// starts a new step.
    fn relocating(&self) -> bool;
}

/// The app's [`DriverHost`].
pub(crate) struct AppDriverHost<'a> {
    /// The app.
    app: &'a AppHandle,
}

impl<'a> AppDriverHost<'a> {
    /// The host for `app`.
    pub(crate) fn new(app: &'a AppHandle) -> Self {
        Self { app }
    }
}

impl DriverHost for AppDriverHost<'_> {
    type Tools<'b>
        = AppToolHost<'b>
    where
        Self: 'b;

    fn db(&self) -> &Mutex<Db> {
        &self.app.state::<AppState>().inner().db
    }

    fn library(&self) -> Result<PathBuf, String> {
        crate::app_paths::app_data_dir(self.app)
    }

    fn tools<'b>(&'b self, chat: &ChatJobRef, instruction: Option<&str>) -> AppToolHost<'b> {
        AppToolHost::new(self.app, chat.clone(), instruction.map(str::to_string))
    }

    fn chat_model(&self) -> Result<PromptToolsModelId, String> {
        crate::prompt_tools::model_for_run(self.app, None)
    }

    fn chat_model_ready(&self, model: PromptToolsModelId) -> bool {
        crate::prompt_tools::model_ready(self.app, model)
    }

    fn enqueue_next(&self, kind: JobKind, params_json: &str, label: &str) -> Result<Job, String> {
        crate::gpu_jobs::enqueue_next(self.app, kind, params_json, label.to_string())
    }

    fn cancel_job(&self, job_id: &str) {
        if let Err(e) = crate::gpu_jobs::cancel(self.app, job_id) {
            log::warn!("chat turn: couldn't cancel job {job_id}: {e}");
        }
    }

    fn message_updated(&self, message: &ChatMessage) {
        let _ = ChatMessageUpdated {
            thread_id: message.thread_id.clone(),
            message: message.clone(),
        }
        .emit(self.app);
    }

    fn relocating(&self) -> bool {
        crate::relocating::is_held()
    }
}

/// The running turns. The app keeps one ([`with_driver`]).
#[derive(Default)]
pub(crate) struct Driver {
    /// Each running turn, by its assistant message.
    turns: HashMap<String, RunningTurn>,
}

/// What a new turn starts from.
#[derive(Debug, Clone)]
pub(crate) struct TurnStart {
    /// The thread and the (empty) assistant message the turn writes.
    pub(crate) chat: ChatJobRef,
    /// The user's message it answers.
    pub(crate) user_message_id: String,
    /// Chat's thinking switch.
    pub(crate) thinking: bool,
    /// The Blueprint the user's message approved, when it answers a licence question.
    pub(crate) approved_blueprint_id: Option<String>,
    /// The chat model to run on.
    pub(crate) model: PromptToolsModelId,
}

impl Driver {
    /// True while a turn of thread `thread_id` is running.
    pub(crate) fn is_running(&self, thread_id: &str) -> bool {
        self.turns
            .values()
            .any(|turn| turn.chat.thread_id == thread_id)
    }

    /// Start the turn `start` describes. When it can't start, its message is marked failed
    /// with the reason.
    ///
    /// # Errors
    /// When the thread, the user's message or the branch can't be read.
    pub(crate) fn start(&mut self, host: &impl DriverHost, start: TurnStart) -> Result<(), String> {
        let turn = match RunningTurn::new(host, &start) {
            Ok(turn) => turn,
            Err(e) => {
                fail_message(host, &start.chat.message_id, &e);
                return Err(e);
            }
        };
        let id = start.chat.message_id.clone();
        self.turns.insert(id.clone(), turn);
        if let Some(turn) = self.turns.get_mut(&id) {
            turn.run(
                host,
                [Input::UserMessage {
                    thinking: start.thinking,
                    approved_blueprint_id: start.approved_blueprint_id,
                }],
            );
        }
        self.settle(host, &id);
        Ok(())
    }

    /// Job `event.job_id` ended. Only a job listed in `chat_turn_jobs` for the message the
    /// event names drives that message's turn; anything else is ignored.
    pub(crate) fn job_ended(&mut self, host: &impl DriverHost, event: ChatJobEnded) {
        let id = event.chat.message_id.clone();
        if !self.turns.contains_key(&id) {
            return;
        }
        let owner = lock(host.db()).and_then(|db| db.chat_message_for_job(&event.job_id));
        match owner {
            Ok(Some(message)) if message.id == id => {}
            Ok(_) => return,
            Err(e) => {
                log::warn!("chat turn: couldn't look up job {}: {e}", event.job_id);
                return;
            }
        }
        if let Some(turn) = self.turns.get_mut(&id) {
            turn.job_ended(host, event);
        }
        self.settle(host, &id);
    }

    /// Stop thread `thread_id`'s turn (Stop, spec 4.4): its running and waiting jobs are
    /// cancelled and its message ends as cancelled. Pictures it already made stay. Does
    /// nothing when no turn of the thread is running.
    pub(crate) fn stop(&mut self, host: &impl DriverHost, thread_id: &str) {
        for id in self.turn_ids(|turn| turn.chat.thread_id == thread_id) {
            if let Some(turn) = self.turns.get_mut(&id) {
                turn.run(host, [Input::Stop]);
            }
            self.settle(host, &id);
        }
    }

    /// Delete thread `thread_id` (`chat_delete_thread`): its messages and its folder.
    /// Returns whether there was such a thread. Runs under the driver's lock, so no turn of
    /// the thread can start while it is deleted.
    ///
    /// # Errors
    /// [`DELETE_WHILE_RUNNING`] while a turn of the thread runs, or the DB can't be written.
    pub(crate) fn delete_thread(
        &self,
        host: &impl DriverHost,
        thread_id: &str,
    ) -> Result<bool, String> {
        self.refuse_while_running(thread_id)?;
        store::delete_thread(host.db(), &host.library()?, thread_id)
    }

    /// Delete message `message_id` and everything below it (`chat_delete_branch`). Returns
    /// its thread's id. Runs under the driver's lock, like [`Self::delete_thread`].
    ///
    /// # Errors
    /// [`DELETE_WHILE_RUNNING`] while a turn of its thread runs, the message is gone, or
    /// the DB can't be written.
    pub(crate) fn delete_branch(
        &self,
        host: &impl DriverHost,
        message_id: &str,
    ) -> Result<String, String> {
        let thread_id = lock(host.db())?
            .get_chat_message(message_id)?
            .ok_or(MESSAGE_GONE)?
            .thread_id;
        self.refuse_while_running(&thread_id)?;
        store::delete_branch(host.db(), &host.library()?, message_id)
    }

    /// Pick `blueprint_id` with the composer's Blueprint button for thread `thread_id` (`None`:
    /// no chat open, so only new threads take it), from the Blueprints the app lists
    /// (`blueprints`): [`store::set_thread_blueprint`]. Runs under the driver's lock, so no
    /// turn of the thread starts meanwhile; the next one runs on it.
    ///
    /// # Errors
    /// [`PICK_WHILE_RUNNING`] while a turn of the thread runs; else as
    /// [`store::set_thread_blueprint`].
    pub(crate) fn set_thread_blueprint(
        &self,
        host: &impl DriverHost,
        thread_id: Option<&str>,
        blueprint_id: &str,
        blueprints: &[Blueprint],
    ) -> Result<(), String> {
        if thread_id.is_some_and(|id| self.is_running(id)) {
            return Err(PICK_WHILE_RUNNING.into());
        }
        store::set_thread_blueprint(&*lock(host.db())?, thread_id, blueprint_id, blueprints)
    }

    /// [`DELETE_WHILE_RUNNING`] while a turn of thread `thread_id` runs. The screens grey out
    /// Delete then too; this holds when they miss it.
    fn refuse_while_running(&self, thread_id: &str) -> Result<(), String> {
        if self.is_running(thread_id) {
            Err(DELETE_WHILE_RUNNING.into())
        } else {
            Ok(())
        }
    }

    /// A library move is about to close the library: every turn starts no new step until
    /// [`Self::carry_on_after_move`]. Runs under the driver's lock, so once it returns no
    /// step is half done.
    pub(crate) fn hold_for_move(&mut self) {
        for turn in self.turns.values_mut() {
            turn.hold_for_move();
        }
    }

    /// The library move is over and its gate open again (the move failed or was called
    /// off): the turns take the steps they held back. Does nothing while the gate is still
    /// held.
    pub(crate) fn carry_on_after_move(&mut self, host: &impl DriverHost) {
        if host.relocating() {
            return;
        }
        for id in self.turn_ids(|turn| turn.moving) {
            if let Some(turn) = self.turns.get_mut(&id) {
                turn.moving = false;
                turn.run(host, [Input::RelocationEnded]);
            }
            self.settle(host, &id);
        }
    }

    /// The ids of the running turns `pick` picks.
    fn turn_ids(&self, pick: impl Fn(&RunningTurn) -> bool) -> Vec<String> {
        self.turns
            .iter()
            .filter(|(_, turn)| pick(turn))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Forget turn `id` once it ended. A turn whose message was deleted under it is stopped,
    /// so its jobs are cancelled.
    fn settle(&mut self, host: &impl DriverHost, id: &str) {
        let Some(turn) = self.turns.get_mut(id) else {
            return;
        };
        if turn.gone && !turn.machine.is_ended() {
            turn.run(host, [Input::Stop]);
        }
        if turn.machine.is_ended() {
            self.turns.remove(id);
        }
    }
}

/// The app's driver.
fn driver() -> &'static Mutex<Driver> {
    static DRIVER: OnceLock<Mutex<Driver>> = OnceLock::new();
    DRIVER.get_or_init(Mutex::default)
}

/// Run `f` with the app's driver, under its lock. Commands start turns through here, and
/// the listener feeds it job endings, so they never interleave.
pub(crate) fn with_driver<R>(f: impl FnOnce(&mut Driver) -> R) -> R {
    let mut driver = driver()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&mut driver)
}

/// Start listening for chat job endings. Called once at startup, before the GPU worker
/// starts, so no ending is missed.
pub(crate) fn listen(app: AppHandle) {
    let endings = crate::chat::events::subscribe();
    let spawned = std::thread::Builder::new()
        .name("chat-turns".into())
        .spawn(move || {
            let host = AppDriverHost::new(&app);
            for event in endings {
                with_driver(|driver| driver.job_ended(&host, event));
            }
        });
    if let Err(e) = spawned {
        log::error!("chat turns: couldn't start the listener: {e}");
    }
}

/// The tool call whose result the model hasn't been sent yet.
#[derive(Debug, Clone)]
struct OpenCall {
    /// The tool, as the model called it.
    tool: String,
    /// The Blueprint its job runs on.
    blueprint_id: Option<String>,
    /// The handles of the pictures it made so far.
    images: Vec<String>,
    /// How "keep untouched areas" went on its first picture that ran the pass.
    kept: Option<KeepUntouchedRecord>,
    /// The aspect ratio the call asked for (`generate_image`'s `aspect`), checked against
    /// what it made. With a size, only when the size has it ([`SizeChoice::aspect`]).
    aspect: Option<Aspect>,
    /// The size the call asked for and what it became (`generate_image`'s `size`).
    size: Option<SizeChoice>,
    /// The model the call needed and found missing: the result names it, and the message
    /// gets its Install card.
    install: Option<NeedsModel>,
}

/// One running turn.
struct RunningTurn {
    /// What happens next.
    machine: TurnMachine,
    /// The thread and the assistant message.
    chat: ChatJobRef,
    /// The user's words, kept with each job.
    instruction: Option<String>,
    /// The thread's settings when the turn started.
    settings: ChatThreadSettings,
    /// The chat model.
    model: PromptToolsModelId,
    /// The thread's Blueprint, when it was installed at the start: it must stay installed.
    watched: Option<String>,
    /// The branch up to the user's message, with the pictures this turn made.
    history: History,
    /// This turn's parts so far.
    parts: Vec<ChatPart>,
    /// The tool call waiting for its result.
    call: Option<OpenCall>,
    /// The chat model job queued or running.
    model_job: Option<String>,
    /// The message's status.
    status: ChatStatus,
    /// The message's text.
    content: String,
    /// The message's error.
    error: Option<String>,
    /// The message was deleted under the turn.
    gone: bool,
    /// The turn's jobs that are paused.
    paused: HashSet<String>,
    /// The machine heard that a library move started, and not yet that it ended.
    moving: bool,
    /// The jobs this turn already asked the queue to cancel.
    cancelled: HashSet<String>,
}

impl RunningTurn {
    /// The turn `start` describes, with its branch read.
    fn new(host: &impl DriverHost, start: &TurnStart) -> Result<Self, String> {
        let (settings, user, history) = {
            let db = lock(host.db())?;
            let thread = db
                .get_chat_thread(&start.chat.thread_id)?
                .ok_or(THREAD_GONE)?;
            let user = db
                .get_chat_message(&start.user_message_id)?
                .ok_or(MESSAGE_GONE)?;
            let branch = db.chat_branch(&user.id)?;
            let history = History::read(&db, &branch)?;
            (
                ChatThreadSettings::parse(&thread.settings_json),
                user,
                history,
            )
        };
        let blueprints = host
            .tools(&start.chat, None)
            .blueprints()
            .unwrap_or_default();
        let watched = settings
            .blueprint_id
            .clone()
            .filter(|id| blueprints.iter().any(|bp| bp.id == *id && is_installed(bp)));
        Ok(Self {
            machine: TurnMachine::new(Rules::V1),
            chat: start.chat.clone(),
            instruction: Some(user.content.trim().to_string()).filter(|text| !text.is_empty()),
            settings,
            model: start.model,
            watched,
            history,
            parts: Vec::new(),
            call: None,
            model_job: None,
            status: ChatStatus::Pending,
            content: String::new(),
            error: None,
            gone: false,
            paused: HashSet::new(),
            moving: false,
            cancelled: HashSet::new(),
        })
    }

    /// Job `event.job_id` of this turn ended.
    fn job_ended(&mut self, host: &impl DriverHost, event: ChatJobEnded) {
        if event.kind == JobKind::Chat {
            // Only the model call the turn is waiting for.
            if self.model_job.as_deref() != Some(event.job_id.as_str()) {
                return;
            }
            match &event.ending {
                ChatJobEnding::Paused => {}
                ChatJobEnding::Reply(reply) => {
                    self.model_job = None;
                    self.parts.push(ChatPart::reply(reply));
                }
                _ => self.model_job = None,
            }
        } else if matches!(event.ending, ChatJobEnding::Completed { .. }) {
            self.add_outputs(host, &event.job_id);
        }
        let mut inputs = Vec::new();
        if event.ending == ChatJobEnding::Paused {
            self.paused.insert(event.job_id.clone());
        } else if self.paused.remove(&event.job_id) && self.paused.is_empty() {
            // A paused job only ends once it was resumed (a cancel stops the turn anyway), so
            // the turn may take its next step again.
            inputs.push(Input::Resume);
        }
        inputs.push(Input::from(event));
        self.run(host, inputs);
    }

    /// Feed `inputs`, run every action that comes of them, and write the message once.
    /// While a library move holds the gate the machine hears it first, so it holds back
    /// each new step instead of meeting the queue's refusal.
    fn run(&mut self, host: &impl DriverHost, inputs: impl IntoIterator<Item = Input>) {
        let mut inputs: VecDeque<Input> = inputs.into_iter().collect();
        while let Some(input) = inputs.pop_front() {
            if !self.moving && host.relocating() {
                self.hold_for_move();
            }
            for action in self.machine.step(input) {
                inputs.extend(self.act(host, action));
            }
        }
        self.save(host);
    }

    /// Tell the machine a library move started: it starts no new step until it hears the
    /// move ended.
    fn hold_for_move(&mut self) {
        if !self.moving {
            self.moving = true;
            // A move starting only sets the hold: it never asks for an action.
            let actions = self.machine.step(Input::RelocationStarted);
            debug_assert!(actions.is_empty(), "{actions:?}");
        }
    }

    /// Run `action`; the input that came of it, if any.
    fn act(&mut self, host: &impl DriverHost, action: Action) -> Option<Input> {
        if action.starts_step() {
            if let Some(name) = self.missing(host, &action) {
                return Some(Input::Missing { name });
            }
        }
        match action {
            Action::UpdateMessage(progress) => {
                self.status = ChatStatus::Running;
                self.content = progress.text;
                None
            }
            Action::CallModel(call) => {
                self.answer(&call.reason);
                match self.call_model(host, &call) {
                    Ok(job_id) => {
                        self.model_job = Some(job_id);
                        None
                    }
                    Err(e) => Some(Input::ModelFailed(e)),
                }
            }
            Action::RunTool {
                call,
                approved_blueprint_id,
            } => Some(Input::ToolQueued(self.run_tool(
                host,
                &call,
                approved_blueprint_id.as_deref(),
            ))),
            Action::QueueFollowUp {
                follow_up,
                mask_path,
            } => Some(Input::FollowUpQueued(
                self.follow_up(host, follow_up, &mask_path),
            )),
            Action::CancelJobs {
                job_ids,
                model_call,
            } => {
                for job_id in job_ids {
                    self.cancel(host, job_id);
                }
                if model_call {
                    if let Some(job_id) = self.model_job.take() {
                        self.cancel(host, job_id);
                    }
                }
                None
            }
            Action::EndTurn(end) => {
                self.end(&end);
                self.cancel_leftovers(host);
                None
            }
        }
    }

    /// The name of what `action` needs that is no longer installed: the chat model, the
    /// thread's Blueprint (when it was installed at the start), or the Blueprint an
    /// inpaint follow-up runs on. `None` when all of them are there, or the Blueprints
    /// can't be read (the queue then refuses a job that can't run).
    fn missing(&self, host: &impl DriverHost, action: &Action) -> Option<String> {
        if !host.chat_model_ready(self.model) {
            return Some(self.model.name().to_string());
        }
        let mut needed: Vec<&str> = self.watched.iter().map(String::as_str).collect();
        if let Action::QueueFollowUp {
            follow_up: FollowUp::InpaintAfterMask(after),
            ..
        } = action
        {
            needed.push(&after.blueprint_id);
        }
        if needed.is_empty() {
            return None;
        }
        let blueprints = host.tools(&self.chat, None).blueprints().ok()?;
        needed
            .into_iter()
            .find_map(|id| match blueprints.iter().find(|bp| bp.id == id) {
                Some(bp) if is_installed(bp) => None,
                Some(bp) => Some(bp.name.clone()),
                None => Some(id.to_string()),
            })
    }

    /// Send the model what `reason` says it must hear first: the open call's result, or a
    /// bad answer's error.
    fn answer(&mut self, reason: &CallReason) {
        match reason {
            CallReason::BadCall(err) if self.call.is_none() => {
                // An answer that couldn't be read made no call to answer.
                self.parts.push(ChatPart::ToolResult(ToolResultPart {
                    tool: None,
                    blueprint_id: None,
                    ok: false,
                    images: Vec::new(),
                    response: failure(err, &[]),
                }));
            }
            CallReason::BadCall(err) | CallReason::ToolFailed(err) => self.close_failed(err),
            CallReason::ToolDone => self.close_ok(),
            CallReason::UserMessage | CallReason::OutOfRoom => {}
        }
    }

    /// Queue a chat model job for `call`; its id.
    fn call_model(&self, host: &impl DriverHost, call: &ModelCall) -> Result<String, String> {
        let blueprints = host
            .tools(&self.chat, None)
            .blueprints()
            .unwrap_or_default();
        let mut turns = self.history.turns.clone();
        turns.extend(super::parts::turns_from_parts(&self.parts));
        let conversation = build_conversation(ContextInput {
            turns,
            blueprints: &blueprints,
            thread_blueprint: self.settings.blueprint_id.as_deref(),
            handles: &self.history.handles,
            pictures: &self.history.pictures,
            keep_untouched: self.settings.keep_untouched,
            thinking: call.thinking,
            tools: tool_schemas(),
        });
        let image_paths = conversation
            .picture_handles()
            .into_iter()
            .map(|handle| {
                self.history
                    .paths
                    .get(handle)
                    .cloned()
                    .ok_or_else(|| format!("The picture {handle} is gone."))
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Logged so the budget's numbers can be checked against real threads (open
        // question 13).
        log::info!(
            "chat turn {}: model call with about {} prompt tokens",
            self.chat.message_id,
            estimate_tokens(&conversation, call.thinking, &self.history.pictures)
        );
        let sampling = sampling(call.thinking);
        let params = ChatLlmParams {
            chat: self.chat.clone(),
            model: self.model,
            thinking: sampling.thinking,
            max_length: sampling.max_length,
            image_paths,
            conversation,
        };
        let job = host.enqueue_next(JobKind::Chat, &params.to_json(), CHAT_JOB_LABEL)?;
        self.record_jobs(host, std::slice::from_ref(&job.id));
        Ok(job.id)
    }

    /// Plan and queue `call`.
    fn run_tool(
        &mut self,
        host: &impl DriverHost,
        call: &ToolCall,
        approved_blueprint_id: Option<&str>,
    ) -> Result<Queued, String> {
        let tools = host.tools(&self.chat, self.instruction.as_deref());
        let ctx = ToolContext {
            handles: &self.history.handles,
            settings: &self.settings,
            approved_blueprint_id,
        };
        let planned = tools::plan(call, &ctx, &tools);
        let size = planned.as_ref().ok().and_then(step_size);
        let aspect = match &size {
            Some(size) => size.aspect,
            None => tools::args::check(call).ok().and_then(|args| args.aspect()),
        };
        self.call = Some(OpenCall {
            tool: call.name.clone(),
            blueprint_id: planned.as_ref().ok().and_then(step_blueprint),
            images: Vec::new(),
            kept: None,
            aspect,
            size,
            install: None,
        });
        let queued = tools::queue(planned?, &tools);
        if let (Queued::Result(ToolResult::NeedsModel(needs)), Some(call)) =
            (&queued, &mut self.call)
        {
            call.install = Some(needs.clone());
        }
        self.record_jobs(host, &queued_ids(&queued));
        Ok(queued)
    }

    /// Queue the second half of a tool call: the inpaint, with the mask Select by name made
    /// at `mask_path` copied into the thread first.
    fn follow_up(
        &mut self,
        host: &impl DriverHost,
        follow_up: FollowUp,
        mask_path: &str,
    ) -> Queued {
        let FollowUp::InpaintAfterMask(after) = follow_up;
        let mask = match self.keep_mask(host, mask_path) {
            Ok(mask) => mask,
            Err(e) => return Queued::Result(ToolResult::Message(e)),
        };
        let tools = host.tools(&self.chat, self.instruction.as_deref());
        let queued = tools::queue(ToolStep::Queue(vec![after.job_spec(&mask)]), &tools);
        self.record_jobs(host, &queued_ids(&queued));
        queued
    }

    /// Copy the mask at `mask_path` (an upload, which the sweep deletes once no job reads
    /// it) into the thread's `inputs/` and list it on the message as `mask`. Returns the
    /// copy's path. Nothing is left behind when it fails.
    fn keep_mask(&self, host: &impl DriverHost, mask_path: &str) -> Result<String, String> {
        let library = host.library()?;
        let copy = store::import_input(
            &library,
            &self.chat.thread_id,
            Path::new(mask_path),
            AssetRole::Mask,
        )?;
        let path = copy.to_string_lossy().into_owned();
        let listed = lock(host.db()).and_then(|db| {
            db.add_chat_asset(
                &self.chat.message_id,
                AssetRole::Mask,
                None,
                Some(&path),
                "{}",
            )
        });
        if let Err(e) = listed {
            let _ = std::fs::remove_file(&copy);
            return Err(e);
        }
        Ok(path)
    }

    /// Ask the queue to cancel job `job_id`, once.
    fn cancel(&mut self, host: &impl DriverHost, job_id: String) {
        if !self.cancelled.contains(&job_id) {
            host.cancel_job(&job_id);
            self.cancelled.insert(job_id);
        }
    }

    /// The turn ended: cancel every job listed for it in `chat_turn_jobs` that is still
    /// waiting, running or paused, so it leaves no job behind however it ended.
    fn cancel_leftovers(&mut self, host: &impl DriverHost) {
        let open = lock(host.db()).and_then(|db| open_turn_jobs(&db, &self.chat.message_id));
        match open {
            Ok(jobs) => {
                for job in jobs {
                    self.cancel(host, job.id);
                }
            }
            Err(e) => log::warn!(
                "chat turn {}: couldn't read its jobs: {e}",
                self.chat.message_id
            ),
        }
    }

    /// List `job_ids` as this turn's jobs.
    fn record_jobs(&self, host: &impl DriverHost, job_ids: &[String]) {
        let Ok(db) = lock(host.db()) else {
            return;
        };
        for job_id in job_ids {
            if let Err(e) = db.add_chat_turn_job(&self.chat.message_id, job_id) {
                log::warn!("chat turn: couldn't list job {job_id}: {e}");
            }
        }
    }

    /// List the pictures job `job_id` made (its gallery rows, oldest first) as the message's
    /// outputs, and give each one a handle.
    fn add_outputs(&mut self, host: &impl DriverHost, job_id: &str) {
        let tool = self
            .call
            .as_ref()
            .map(|call| call.tool.clone())
            .unwrap_or_default();
        let items = {
            let Ok(db) = lock(host.db()) else {
                return;
            };
            let items = match db.list_gallery_by_job(job_id) {
                Ok(items) => items,
                Err(e) => {
                    log::warn!("chat turn: couldn't read job {job_id}'s pictures: {e}");
                    return;
                }
            };
            items
                .into_iter()
                .rev()
                .filter(|item| {
                    db.add_chat_asset(
                        &self.chat.message_id,
                        AssetRole::Output,
                        Some(&item.id),
                        None,
                        &output_meta(&tool, &item.id),
                    )
                    .map_err(|e| log::warn!("chat turn: couldn't list picture {}: {e}", item.id))
                    .is_ok()
                })
                .collect::<Vec<_>>()
        };
        for item in items {
            let handle = self.history.add_picture(
                PictureRef::Gallery(item.id.clone()),
                item.path,
                made_by(&tool),
            );
            if let Some(call) = &mut self.call {
                call.images.push(handle);
                if call.kept.is_none() {
                    call.kept = keep_untouched_record(&item.metadata_json);
                }
            }
        }
    }

    /// The turn ended as `end`: the open call gets its result, and the message its final
    /// state.
    fn end(&mut self, end: &TurnEnd) {
        match &end.outcome {
            Outcome::Replied => self.close_ok(),
            Outcome::NeedsConfirmation {
                from,
                to,
                from_terms,
                to_terms,
            } => {
                let mut response = Map::new();
                response.insert("ok".into(), json!(false));
                response.insert(
                    "needs_confirmation".into(),
                    json!(format!(
                        "Editing needs {to}, whose licence terms are stricter than {from}'s. \
                         The user was asked to approve it."
                    )),
                );
                self.close(false, Value::Object(response));
                self.parts
                    .push(ChatPart::confirm(from, to, *from_terms, *to_terms));
            }
            Outcome::Failed(line) => self.close_failed(line),
            Outcome::Blocked { .. } => self.close_failed(BLOCKED_RESULT),
            Outcome::Stopped => self.close_failed(STOPPED_RESULT),
            Outcome::Interrupted => self.close_failed(INTERRUPTED_LINE),
        }
        self.status = end.status();
        self.content = end.text.clone();
        self.error = end.error();
    }

    /// The open call worked: its result names the new pictures and how "keep untouched
    /// areas" went.
    fn close_ok(&mut self) {
        let Some(call) = &self.call else {
            return;
        };
        let mut response = Map::new();
        response.insert("ok".into(), json!(true));
        response.insert("new_images".into(), json!(call.images));
        if let Some(kept) = &call.kept {
            response.insert("kept_untouched".into(), json!(kept_note(kept)));
        }
        let size = call
            .images
            .first()
            .and_then(|handle| self.history.pictures.get(handle))
            .map(|info| (info.width, info.height))
            .filter(|(width, height)| *width > 0 && *height > 0);
        shape_fields(&mut response, size, call.aspect);
        if let Some(note) = call.size.and_then(|choice| choice.note(size)) {
            response.insert("size_note".into(), json!(note));
        }
        self.close(true, Value::Object(response));
    }

    /// The open call didn't work, for `err`. When it needed a model that isn't installed,
    /// its result names it and the message gets the Install card.
    fn close_failed(&mut self, err: &str) {
        let Some(call) = &self.call else {
            return;
        };
        let install = call.install.clone();
        let mut response = failure_map(err, &call.images);
        if let Some(needs) = &install {
            response.insert("needs_model".into(), json!(needs.name));
        }
        self.close(false, Value::Object(response));
        if let Some(needs) = install {
            self.parts
                .push(ChatPart::InstallModel(InstallModelPart::from(needs)));
        }
    }

    /// Send the open call's result `response` and close it.
    fn close(&mut self, ok: bool, response: Value) {
        self.close_with(ok, response.to_string());
    }

    /// [`Self::close`] with the response already as JSON text.
    fn close_with(&mut self, ok: bool, response: String) {
        let Some(call) = self.call.take() else {
            return;
        };
        self.parts.push(ChatPart::ToolResult(ToolResultPart {
            tool: Some(call.tool),
            blueprint_id: call.blueprint_id,
            ok,
            images: call.images,
            response,
        }));
    }

    /// Write the message: status, text, parts and error, and tell the screens.
    fn save(&mut self, host: &impl DriverHost) {
        let update = ChatMessageUpdate {
            status: Some(self.status),
            content: Some(self.content.clone()),
            parts_json: Some(parts_json(&self.parts)),
            error: Some(self.error.clone()),
        };
        let saved =
            lock(host.db()).and_then(|db| db.update_chat_message(&self.chat.message_id, &update));
        match saved {
            Ok(Some(message)) => host.message_updated(&message),
            Ok(None) => self.gone = true,
            Err(e) => log::warn!(
                "chat turn: couldn't write message {}: {e}",
                self.chat.message_id
            ),
        }
    }
}

/// A failed tool result: `err`, with the `images` made before it failed.
fn failure(err: &str, images: &[String]) -> String {
    Value::Object(failure_map(err, images)).to_string()
}

/// [`failure`] as a JSON object, for a result that says more.
fn failure_map(err: &str, images: &[String]) -> Map<String, Value> {
    let mut response = Map::new();
    response.insert("ok".into(), json!(false));
    response.insert("error".into(), json!(err));
    if !images.is_empty() {
        response.insert("new_images".into(), json!(images));
    }
    response
}

/// Add what a `<tool_response>` says about the shape of the pictures a call made (#450):
/// their `size` (`"1280x720"`, the first picture's, as a batch shares one), and, when the
/// call asked for `asked`, `aspect` when they have it or `aspect_note` when they don't, so
/// the reply never claims a shape it didn't get. Nothing is added for an unknown size.
fn shape_fields(
    response: &mut Map<String, Value>,
    size: Option<(u32, u32)>,
    asked: Option<Aspect>,
) {
    let Some((width, height)) = size else {
        return;
    };
    response.insert("size".into(), json!(format!("{width}x{height}")));
    match asked {
        Some(aspect) if aspect.matches(width, height) => {
            response.insert("aspect".into(), json!(aspect.to_string()));
        }
        Some(aspect) => {
            response.insert(
                "aspect_note".into(),
                json!(format!(
                    "It was asked for {aspect}, but the picture is {width}x{height}, which is \
                     not {aspect}. Tell the user its real shape."
                )),
            );
        }
        None => {}
    }
}

/// What a `<tool_response>` says about a "keep untouched areas" pass.
fn kept_note(kept: &KeepUntouchedRecord) -> String {
    match (&kept.skipped_reason, kept.changed_fraction) {
        (Some(reason), _) if !kept.applied => format!("skipped: {reason}"),
        (_, Some(fraction)) => format!("{:.0}% of the picture changed", fraction * 100.0),
        _ => "applied".into(),
    }
}

/// The "keep untouched areas" record in a gallery row's metadata, if it has one.
fn keep_untouched_record(metadata_json: &str) -> Option<KeepUntouchedRecord> {
    let metadata: Value = serde_json::from_str(metadata_json).ok()?;
    serde_json::from_value(metadata.get("keepUntouched")?.clone()).ok()
}

/// The Blueprint a planned step's job runs on, for the "What I did" fold.
fn step_blueprint(step: &ToolStep) -> Option<String> {
    match step {
        ToolStep::Queue(specs) => specs.iter().find_map(|spec| match spec {
            JobSpec::Generate(spec) => Some(spec.blueprint_id.clone()),
            _ => None,
        }),
        ToolStep::QueueThen {
            then: FollowUp::InpaintAfterMask(after),
            ..
        } => Some(after.blueprint_id.clone()),
        ToolStep::Result(_) => None,
    }
}

/// The size a planned `generate_image` step asked for, for its result.
fn step_size(step: &ToolStep) -> Option<SizeChoice> {
    match step {
        ToolStep::Queue(specs) => specs.iter().find_map(|spec| match spec {
            JobSpec::Generate(spec) => spec.size.as_deref().copied(),
            _ => None,
        }),
        _ => None,
    }
}

/// The job ids `queued` queued.
fn queued_ids(queued: &Queued) -> Vec<String> {
    match queued {
        Queued::Jobs(ids) => ids.clone(),
        Queued::JobThen { job_id, .. } => vec![job_id.clone()],
        Queued::Result(_) => Vec::new(),
    }
}

/// The jobs message `message_id`'s turn queued (`chat_turn_jobs`) that are still waiting,
/// running or paused, in the order it queued them.
///
/// # Errors
/// On a DB error.
pub(crate) fn open_turn_jobs(db: &Db, message_id: &str) -> Result<Vec<Job>, String> {
    let mut open = Vec::new();
    for listed in db.list_chat_turn_jobs(message_id)? {
        let Some(job_id) = listed.job_id else {
            continue;
        };
        if let Some(job) = db.get_job(&job_id)? {
            if matches!(
                job.status,
                JobStatus::Queued | JobStatus::Running | JobStatus::Paused
            ) {
                open.push(job);
            }
        }
    }
    Ok(open)
}

/// Mark message `message_id` failed with `err`: its turn couldn't start.
fn fail_message(host: &impl DriverHost, message_id: &str, err: &str) {
    let update = ChatMessageUpdate {
        status: Some(ChatStatus::Failed),
        error: Some(Some(err.to_string())),
        ..ChatMessageUpdate::default()
    };
    match lock(host.db()).and_then(|db| db.update_chat_message(message_id, &update)) {
        Ok(Some(message)) => host.message_updated(&message),
        Ok(None) => {}
        Err(e) => log::warn!("chat turn: couldn't write message {message_id}: {e}"),
    }
}

/// Lock the DB, in plain words when a panic poisoned it.
fn lock(db: &Mutex<Db>) -> Result<MutexGuard<'_, Db>, String> {
    db.lock().map_err(|e| e.to_string())
}
