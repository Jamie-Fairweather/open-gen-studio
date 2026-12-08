//! The turn state machine: what happens next in one chat turn (spec #391, 4.2, 4.4 and
//! 4.5).
//!
//! [`TurnMachine::step`] takes one [`Input`] (the user's message, a model reply, a job
//! ending, a stop, …) and returns the [`Action`]s to take, in order. It holds no app state
//! and does no I/O: the driver ([`super::driver`]) runs each action and feeds back what came
//! of it.
//!
//! # A turn
//!
//! 1. The user's message calls the model ([`Action::CallModel`]).
//! 2. A reply with no tool call ends the turn with its text.
//! 3. A reply with a call hands the call to the driver ([`Action::RunTool`]), which plans
//!    and queues it with [`crate::chat::tools`] and answers with [`Input::ToolQueued`].
//!    Only the reply's first call counts: the parser drops the rest.
//! 4. Once every job of the call has ended, the step succeeded or failed:
//!    - **Success** ends the turn with the reply's text, with no second model call to say
//!      "done" (every model call after a picture job means reloading the chat model). With
//!      [`Rules::continue_after_success`] the model is called again instead.
//!    - **Failure** (a plain tool result, a failed job) calls the model again with the
//!      error, so it can tell the user or try another way. A missing upscaler
//!      ([`ToolResult::NeedsUpscaler`]) is one too: the driver adds the Install button.
//!
//! The text of a reply whose step failed is dropped: it promised something that didn't
//! happen.
//!
//! # Limits
//!
//! - At most [`TOOL_CALLS_MAX`] tool calls and [`MODEL_CALLS_MAX`] model calls per turn.
//!   Every retry counts. An `inpaint` is one tool call, though it queues two jobs.
//! - A **bad call** (a reply that doesn't parse, or a call whose arguments are wrong) gets
//!   exactly one retry per turn, with the error sent back to the model. After that the turn
//!   ends with [`BAD_CALL_LINE`].
//! - **Out of room** ([`ReplyError::OutOfRoom`]: the reasoning used up the answer length)
//!   gets one retry with thinking off, and thinking stays off for the rest of the turn. If
//!   the retry fails too, the turn ends with [`OUT_OF_ROOM_LINE`].
//!
//! # Safety
//!
//! A safety block ([`is_safety_block`], at queue time or from a job that ran) ends the turn
//! at once. The turn's other open jobs are cancelled and no model call follows, so nothing
//! more is generated on any Blueprint, Official or Mine (spec section 9).
//!
//! # What the driver checks
//!
//! Before it runs each step ([`Action::starts_step`]), the driver re-checks that the step's
//! Blueprint and the chat model are still installed. When one isn't, it sends
//! [`Input::Missing`] instead, and the turn ends with [`uninstalled_line`].
//!
//! # Stop, pause and moving the library
//!
//! These are pure transitions here; the driver ([`super::driver`]) feeds them from real
//! events.
//! - [`Input::Stop`] ends the turn as cancelled. Finished results are kept
//!   ([`TurnEnd::results`]) and every open job is cancelled.
//! - [`Input::Pause`] holds the turn: the next step waits until [`Input::Resume`].
//! - [`Input::RelocationStarted`] starts no new step until [`Input::RelocationEnded`]; then
//!   the turn carries on, or [`Input::Interrupt`] ends it as interrupted.

use crate::chat::agent::conversation::ToolCall;
use crate::chat::agent::parse::{AgentReply, ReplyError};
use crate::chat::choice::blueprint::Terms;
use crate::chat::events::{ChatJobEnded, ChatJobEnding};
use crate::chat::tools::{is_safety_block, FollowUp, Queued, ToolResult};
use crate::db::{ChatStatus, JobKind};

/// The most tool calls one turn makes (spec 4.4). Each model reply makes at most one, so
/// with [`MODEL_CALLS_MAX`] at 3 this is a backstop rather than the limit that bites.
pub(crate) const TOOL_CALLS_MAX: u32 = 4;

/// The most model calls one turn makes, retries included (spec 4.4).
pub(crate) const MODEL_CALLS_MAX: u32 = 3;

/// Call the model again after every tool call that succeeded, so it can take a next step
/// it promised ("…then add the umbrella in a separate edit"). Off: the reply sent with the
/// call is the turn's answer, which saves a model swap (a few seconds) and one of the
/// [`MODEL_CALLS_MAX`] calls. The system prompt (#400) tells the model to make every change
/// in one call instead of promising a next one. The choice is still open: once it's made,
/// record it in spec 4.4 and set this to match.
pub(crate) const CONTINUE_AFTER_SUCCESS: bool = false;

/// What the thread says when the model's second bad call in a turn ends it.
pub(crate) const BAD_CALL_LINE: &str =
    "My reply didn't work twice in a row, so I stopped. Try asking again in other words.";

/// What the thread says when thinking used up the answer length, even after a retry with
/// thinking off.
pub(crate) const OUT_OF_ROOM_LINE: &str =
    "The model used up its answer length while thinking. Try again, or turn thinking off.";

/// What the thread says when a safety check blocked a step.
pub(crate) const BLOCKED_LINE: &str = "That was blocked by a safety check, so I stopped.";

/// What the thread says when the model asks for more tool calls than one turn makes.
pub(crate) const TOOL_LIMIT_LINE: &str =
    "That's as many steps as I take in one go, so I stopped here. Ask me to carry on.";

/// What the thread says when moving the library interrupted the turn.
pub(crate) const INTERRUPTED_LINE: &str = "This turn was interrupted when the library moved.";

/// What the thread says when a tool's Select by name job made no mask and said nothing.
const NO_MASK: &str = "Selecting the area made no mask.";

/// What the thread says when a tool queued no job and gave no reason.
const NOTHING_QUEUED: &str = "Nothing was queued.";

/// What the thread says when `name` (a Blueprint or the chat model) was uninstalled before
/// the turn's next step.
pub(crate) fn uninstalled_line(name: &str) -> String {
    format!("{name} was uninstalled, so I stopped.")
}

/// The limits and choices one turn runs with. [`Rules::V1`] is what the app uses; the tests
/// change single fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rules {
    /// The most tool calls in a turn.
    pub(crate) tool_calls_max: u32,
    /// The most model calls in a turn, retries included.
    pub(crate) model_calls_max: u32,
    /// Call the model again after a tool call succeeds ([`CONTINUE_AFTER_SUCCESS`]).
    pub(crate) continue_after_success: bool,
}

impl Rules {
    /// The v1 rules: [`TOOL_CALLS_MAX`], [`MODEL_CALLS_MAX`] and [`CONTINUE_AFTER_SUCCESS`].
    pub(crate) const V1: Self = Self {
        tool_calls_max: TOOL_CALLS_MAX,
        model_calls_max: MODEL_CALLS_MAX,
        continue_after_success: CONTINUE_AFTER_SUCCESS,
    };
}

impl Default for Rules {
    /// [`Rules::V1`].
    fn default() -> Self {
        Self::V1
    }
}

/// Something that happened, for [`TurnMachine::step`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Input {
    /// The user's message starts the turn.
    UserMessage {
        /// The chat's thinking setting (decision 7: on by default).
        thinking: bool,
        /// The Blueprint the user said yes to, when this message answers a
        /// [`Outcome::NeedsConfirmation`].
        approved_blueprint_id: Option<String>,
    },
    /// The model answered, or its answer can't be used.
    ModelReplied(Result<AgentReply, ReplyError>),
    /// The model call itself failed (ComfyUI couldn't run it): the job's error.
    ModelFailed(String),
    /// What came of [`Action::RunTool`]: the queued jobs or the tool's result, or a bad
    /// call's error for the model's retry ([`crate::chat::tools::plan`]).
    ToolQueued(Result<Queued, String>),
    /// What came of [`Action::QueueFollowUp`].
    FollowUpQueued(Queued),
    /// A job of the current step ended.
    JobEnded {
        /// The job.
        job_id: String,
        /// How it ended.
        end: JobEnd,
    },
    /// The driver's check before a step found `name` (the step's Blueprint or the chat
    /// model) no longer installed.
    Missing {
        /// The Blueprint's or the model's name, as the screens show it.
        name: String,
    },
    /// The user stopped the turn, or cancelled or cleared one of its jobs from the queue.
    Stop,
    /// One of the turn's jobs was paused.
    Pause,
    /// The paused job was resumed.
    Resume,
    /// A library move started: start no new step.
    RelocationStarted,
    /// The library move finished: carry on.
    RelocationEnded,
    /// End the turn as interrupted (a library move that can't let it finish).
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "a move that worked restarts the app with the library closed, so startup \
                      recovery (`turn::recover`) marks its turns interrupted instead"
        )
    )]
    Interrupt,
}

impl From<ChatJobEnded> for Input {
    /// How a chat job ending reads to its turn: a chat model job's reply or failure, a tool
    /// job's end, a pause, or a cancel from outside the chat (which counts as Stop).
    fn from(event: ChatJobEnded) -> Self {
        let job_id = event.job_id;
        match event.ending {
            ChatJobEnding::Reply(reply) => Self::ModelReplied(Ok(reply)),
            ChatJobEnding::BadReply(err) => Self::ModelReplied(Err(err)),
            ChatJobEnding::Failed(err) if event.kind == JobKind::Chat => Self::ModelFailed(err),
            ChatJobEnding::Failed(err) => Self::JobEnded {
                job_id,
                end: JobEnd::Failed(err),
            },
            ChatJobEnding::Completed { mask_path, message } => Self::JobEnded {
                job_id,
                end: JobEnd::Completed { mask_path, message },
            },
            ChatJobEnding::Paused => Self::Pause,
            ChatJobEnding::Cancelled => Self::Stop,
        }
    }
}

/// How one tool job ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum JobEnd {
    /// It finished.
    Completed {
        /// The mask a Select by name job made; `None` when it found nothing, and for every
        /// other kind of job.
        mask_path: Option<String>,
        /// The job's closing status line ("Couldn't find …" when Select by name found
        /// nothing).
        message: String,
    },
    /// It failed with this error, which may be a safety block ([`is_safety_block`]).
    Failed(String),
}

/// Something to do, from [`TurnMachine::step`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    /// Show where the turn is on its message.
    UpdateMessage(Progress),
    /// Queue a chat model call; answer with [`Input::ModelReplied`] or
    /// [`Input::ModelFailed`].
    CallModel(ModelCall),
    /// Plan and queue this tool call ([`crate::chat::tools::plan`], then
    /// [`crate::chat::tools::queue`]); answer with [`Input::ToolQueued`].
    RunTool {
        /// The call, as the model wrote it.
        call: ToolCall,
        /// The Blueprint the user approved for this turn, for the tool's context.
        approved_blueprint_id: Option<String>,
    },
    /// Queue the second half of a tool call (the inpaint after its mask); answer with
    /// [`Input::FollowUpQueued`].
    QueueFollowUp {
        /// What to queue.
        follow_up: FollowUp,
        /// The mask the first job made.
        mask_path: String,
    },
    /// Cancel the turn's jobs that haven't ended.
    CancelJobs {
        /// The tool jobs still waiting or running.
        job_ids: Vec<String>,
        /// A chat model call is running too.
        model_call: bool,
    },
    /// The turn is over: write its message's final state.
    EndTurn(TurnEnd),
}

impl Action {
    /// True for the actions that start a step: the driver checks that the step's Blueprint
    /// and the chat model are installed before it runs one, and a paused turn holds them.
    pub(crate) fn starts_step(&self) -> bool {
        matches!(
            self,
            Self::CallModel(_) | Self::RunTool { .. } | Self::QueueFollowUp { .. }
        )
    }
}

/// Where a running turn is, for its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Progress {
    /// What it is doing.
    pub(crate) phase: Phase,
    /// The reply text so far.
    pub(crate) text: String,
}

/// What a running turn is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// The chat model is reading and answering ("Thinking…").
    Thinking,
    /// A tool's jobs are running ("Making…").
    Making,
}

/// One model call to queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModelCall {
    /// Think before answering. Off after the reasoning ran out of room once.
    pub(crate) thinking: bool,
    /// Why it is called: what the conversation ends with.
    pub(crate) reason: CallReason,
}

/// Why the model is called, which says what the driver adds to the conversation first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CallReason {
    /// To answer the user's message.
    UserMessage,
    /// To retry after a bad call: send this error back.
    BadCall(String),
    /// To retry with thinking off, after the reasoning used up the answer length.
    OutOfRoom,
    /// The tool call didn't work: send this result back.
    ToolFailed(String),
    /// The tool call worked ([`Rules::continue_after_success`]): send its results back.
    ToolDone,
}

/// How a turn ended.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TurnEnd {
    /// Why it ended.
    pub(crate) outcome: Outcome,
    /// The reply text to show: the text of each reply whose step went through, in order.
    pub(crate) text: String,
    /// The tool jobs that finished, in the order they ended. Their pictures stay in the
    /// thread however the turn ended.
    pub(crate) results: Vec<String>,
}

impl TurnEnd {
    /// The message's status for this ending.
    pub(crate) fn status(&self) -> ChatStatus {
        match self.outcome {
            Outcome::Replied | Outcome::NeedsConfirmation { .. } => ChatStatus::Done,
            Outcome::Failed(_) | Outcome::Blocked { .. } => ChatStatus::Failed,
            Outcome::Stopped => ChatStatus::Cancelled,
            Outcome::Interrupted => ChatStatus::Interrupted,
        }
    }

    /// The plain line the message shows as its error, if any.
    pub(crate) fn error(&self) -> Option<String> {
        match &self.outcome {
            Outcome::Failed(line) => Some(line.clone()),
            Outcome::Blocked { .. } => Some(BLOCKED_LINE.to_string()),
            Outcome::Interrupted => Some(INTERRUPTED_LINE.to_string()),
            Outcome::Replied | Outcome::NeedsConfirmation { .. } | Outcome::Stopped => None,
        }
    }
}

/// Why a turn ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The agent answered.
    Replied,
    /// An Edit would move the picture onto stricter licence terms: the message asks first
    /// (a confirm part). The message that says yes carries `to` as its
    /// `approved_blueprint_id`.
    NeedsConfirmation {
        /// The thread's Blueprint.
        from: String,
        /// The Blueprint the Edit would run on.
        to: String,
        /// The thread's Blueprint's terms.
        from_terms: Terms,
        /// The stricter terms of `to`.
        to_terms: Terms,
    },
    /// It stopped with this plain line.
    Failed(String),
    /// A safety check blocked a step.
    Blocked {
        /// The check's own words ([`crate::safety::prompt_filter::PROMPT_REFUSED`] or
        /// [`crate::safety::image_check::IMAGE_BLOCKED`]).
        reason: String,
    },
    /// The user stopped it.
    Stopped,
    /// A library move interrupted it.
    Interrupted,
}

/// Where the turn is.
#[derive(Debug, Clone, PartialEq)]
enum State {
    /// Waiting for the user's message.
    Ready,
    /// A model call is queued or running.
    Thinking,
    /// Between steps: the last one ended and the next hasn't started.
    Between,
    /// A tool call was handed to the driver to plan and queue.
    Planning,
    /// A tool call's jobs are running.
    Making(Making),
    /// The second half of a tool call was handed to the driver to queue.
    FollowingUp,
    /// The turn is over; nothing more happens.
    Ended,
}

/// The jobs of the current tool call.
#[derive(Debug, Clone, PartialEq)]
struct Making {
    /// The jobs that haven't ended.
    open: Vec<String>,
    /// What to queue once they all finished (the inpaint after its mask).
    then: Option<FollowUp>,
    /// The mask the Select by name job made.
    mask_path: Option<String>,
    /// The first error, when a job failed or made no mask.
    failure: Option<String>,
}

/// One chat turn's state (see the module docs).
#[derive(Debug, Clone)]
pub(crate) struct TurnMachine {
    /// The limits it runs with.
    rules: Rules,
    /// Where it is.
    state: State,
    /// Model calls think first.
    thinking: bool,
    /// The Blueprint the user approved, for every tool call of the turn.
    approved_blueprint_id: Option<String>,
    /// Model calls made, retries included.
    model_calls: u32,
    /// Tool calls made (an inpaint pair is one).
    tool_calls: u32,
    /// The one bad-call retry was used.
    bad_call_retried: bool,
    /// The one out-of-room retry was used.
    out_of_room_retried: bool,
    /// The running model call is the out-of-room retry.
    awaiting_out_of_room_retry: bool,
    /// The text of each reply whose step went through.
    shown: Vec<String>,
    /// The text of the reply whose tool call is running.
    pending_text: Option<String>,
    /// The tool jobs that finished.
    finished: Vec<String>,
    /// A job of the turn is paused.
    paused: bool,
    /// The library is moving.
    relocating: bool,
    /// Step actions waiting for the pause or the move to end.
    held: Vec<Action>,
}

impl TurnMachine {
    /// A turn waiting for the user's message, with `rules`.
    pub(crate) fn new(rules: Rules) -> Self {
        Self {
            rules,
            state: State::Ready,
            thinking: false,
            approved_blueprint_id: None,
            model_calls: 0,
            tool_calls: 0,
            bad_call_retried: false,
            out_of_room_retried: false,
            awaiting_out_of_room_retry: false,
            shown: Vec::new(),
            pending_text: None,
            finished: Vec::new(),
            paused: false,
            relocating: false,
            held: Vec::new(),
        }
    }

    /// Model calls made so far, retries included.
    #[cfg_attr(not(test), expect(dead_code, reason = "the limit tests read it"))]
    pub(crate) fn model_calls(&self) -> u32 {
        self.model_calls
    }

    /// Tool calls made so far; an inpaint's two jobs are one.
    #[cfg_attr(not(test), expect(dead_code, reason = "the limit tests read it"))]
    pub(crate) fn tool_calls(&self) -> u32 {
        self.tool_calls
    }

    /// True once the turn has ended.
    pub(crate) fn is_ended(&self) -> bool {
        self.state == State::Ended
    }

    /// True while a pause or a library move holds the turn's next step.
    pub(crate) fn is_held(&self) -> bool {
        self.paused || self.relocating
    }

    /// What to do after `input`, in order. Inputs that don't fit where the turn is (a
    /// reply nobody asked for, a job of another step, anything after the end) do nothing,
    /// except that jobs queued after the turn ended are cancelled.
    pub(crate) fn step(&mut self, input: Input) -> Vec<Action> {
        let mut out = Vec::new();
        if self.state == State::Ended {
            self.after_end(input, &mut out);
            return out;
        }
        match input {
            Input::Stop => self.end(Outcome::Stopped, &mut out),
            Input::Interrupt => self.end(Outcome::Interrupted, &mut out),
            Input::Missing { name } => {
                // The driver didn't run the step it was checking, so nothing of it is open.
                if self.state != State::Ready && !matches!(self.state, State::Making(_)) {
                    self.state = State::Between;
                }
                self.end(Outcome::Failed(uninstalled_line(&name)), &mut out);
            }
            Input::Pause => self.paused = true,
            Input::Resume => {
                self.paused = false;
                self.release(&mut out);
            }
            Input::RelocationStarted => self.relocating = true,
            Input::RelocationEnded => {
                self.relocating = false;
                self.release(&mut out);
            }
            Input::UserMessage {
                thinking,
                approved_blueprint_id,
            } if self.state == State::Ready => {
                self.thinking = thinking;
                self.approved_blueprint_id = approved_blueprint_id;
                if !self.call_model(CallReason::UserMessage, &mut out) {
                    // Only a turn allowed no model calls at all gets here.
                    self.end(Outcome::Failed(BAD_CALL_LINE.into()), &mut out);
                }
            }
            Input::ModelReplied(reply) if self.state == State::Thinking => {
                self.state = State::Between;
                self.on_reply(reply, &mut out);
            }
            Input::ModelFailed(err) if self.state == State::Thinking => {
                self.state = State::Between;
                self.end(Outcome::Failed(err), &mut out);
            }
            Input::ToolQueued(queued) if self.state == State::Planning => match queued {
                Ok(queued) => self.on_queued(queued, &mut out),
                Err(err) => self.bad_call(err, &mut out),
            },
            Input::FollowUpQueued(queued) if self.state == State::FollowingUp => {
                self.on_queued(queued, &mut out);
            }
            Input::JobEnded { job_id, end } => self.on_job_ended(job_id, end, &mut out),
            _ => {}
        }
        out
    }

    /// After the end, only jobs queued too late matter: they are cancelled.
    fn after_end(&mut self, input: Input, out: &mut Vec<Action>) {
        let late = match input {
            Input::ToolQueued(Ok(queued)) | Input::FollowUpQueued(queued) => queued,
            _ => return,
        };
        let job_ids = match late {
            Queued::Jobs(ids) => ids,
            Queued::JobThen { job_id, .. } => vec![job_id],
            Queued::Result(_) => return,
        };
        if !job_ids.is_empty() {
            out.push(Action::CancelJobs {
                job_ids,
                model_call: false,
            });
        }
    }

    /// The model's `reply`.
    fn on_reply(&mut self, reply: Result<AgentReply, ReplyError>, out: &mut Vec<Action>) {
        let was_out_of_room_retry = std::mem::take(&mut self.awaiting_out_of_room_retry);
        let reply = match reply {
            Ok(reply) => reply,
            Err(_) if was_out_of_room_retry => {
                return self.end(Outcome::Failed(OUT_OF_ROOM_LINE.into()), out);
            }
            Err(ReplyError::OutOfRoom) => return self.out_of_room(out),
            Err(ReplyError::Parse(err)) => return self.bad_call(err, out),
        };
        let Some(call) = reply.call else {
            self.show(reply.text);
            return self.end(Outcome::Replied, out);
        };
        if self.tool_calls >= self.rules.tool_calls_max {
            return self.end(Outcome::Failed(TOOL_LIMIT_LINE.into()), out);
        }
        self.tool_calls += 1;
        self.pending_text = Some(reply.text).filter(|text| !text.is_empty());
        self.state = State::Planning;
        self.emit(
            Action::RunTool {
                call,
                approved_blueprint_id: self.approved_blueprint_id.clone(),
            },
            out,
        );
    }

    /// The reasoning used up the answer length: retry once with thinking off.
    fn out_of_room(&mut self, out: &mut Vec<Action>) {
        if !self.thinking || self.out_of_room_retried {
            return self.end(Outcome::Failed(OUT_OF_ROOM_LINE.into()), out);
        }
        self.out_of_room_retried = true;
        self.thinking = false;
        if self.call_model(CallReason::OutOfRoom, out) {
            self.awaiting_out_of_room_retry = true;
        } else {
            self.end(Outcome::Failed(OUT_OF_ROOM_LINE.into()), out);
        }
    }

    /// The model's call was bad (`err` says why): retry once, then stop.
    fn bad_call(&mut self, err: String, out: &mut Vec<Action>) {
        self.pending_text = None;
        if !self.bad_call_retried && self.call_model(CallReason::BadCall(err), out) {
            self.bad_call_retried = true;
        } else {
            self.end(Outcome::Failed(BAD_CALL_LINE.into()), out);
        }
    }

    /// What the driver queued for the current tool call.
    fn on_queued(&mut self, queued: Queued, out: &mut Vec<Action>) {
        let (open, then) = match queued {
            Queued::Jobs(ids) if ids.is_empty() => return self.tool_failed(NOTHING_QUEUED, out),
            Queued::Jobs(ids) => (ids, None),
            Queued::JobThen { job_id, then } => (vec![job_id], Some(then)),
            Queued::Result(ToolResult::Message(msg)) => return self.tool_failed(&msg, out),
            // The driver shows the Install button; the model hears why and answers the user.
            Queued::Result(ToolResult::NeedsUpscaler(needs)) => {
                return self.tool_failed(&needs.message(), out);
            }
            Queued::Result(ToolResult::Blocked { reason }) => {
                return self.end(Outcome::Blocked { reason }, out);
            }
            Queued::Result(ToolResult::NeedsConfirmation {
                from,
                to,
                from_terms,
                to_terms,
            }) => {
                // The reply's text announced an Edit that waits for the user's answer.
                self.pending_text = None;
                let outcome = Outcome::NeedsConfirmation {
                    from,
                    to,
                    from_terms,
                    to_terms,
                };
                return self.end(outcome, out);
            }
        };
        self.state = State::Making(Making {
            open,
            then,
            mask_path: None,
            failure: None,
        });
        out.push(Action::UpdateMessage(self.progress(Phase::Making)));
    }

    /// Job `job_id` of the current step ended as `end`.
    fn on_job_ended(&mut self, job_id: String, end: JobEnd, out: &mut Vec<Action>) {
        let State::Making(making) = &mut self.state else {
            return;
        };
        let Some(at) = making.open.iter().position(|id| *id == job_id) else {
            return;
        };
        making.open.remove(at);
        match end {
            JobEnd::Failed(err) if is_safety_block(&err) => {
                return self.end(Outcome::Blocked { reason: err }, out);
            }
            JobEnd::Failed(err) => {
                making.failure.get_or_insert(err);
            }
            JobEnd::Completed { mask_path, message } => {
                if making.then.is_some() && making.mask_path.is_none() {
                    match mask_path {
                        Some(path) => making.mask_path = Some(path),
                        None => {
                            let msg = Some(message).filter(|m| !m.trim().is_empty());
                            making
                                .failure
                                .get_or_insert(msg.unwrap_or_else(|| NO_MASK.into()));
                        }
                    }
                }
                self.finished.push(job_id);
            }
        }
        let State::Making(making) = &self.state else {
            return;
        };
        if making.open.is_empty() {
            let State::Making(making) = std::mem::replace(&mut self.state, State::Between) else {
                unreachable!("checked above");
            };
            self.step_done(making, out);
        }
    }

    /// Every job of the current tool call has ended.
    fn step_done(&mut self, making: Making, out: &mut Vec<Action>) {
        if let Some(err) = making.failure {
            return self.tool_failed(&err, out);
        }
        match (making.then, making.mask_path) {
            (Some(follow_up), Some(mask_path)) => {
                self.state = State::FollowingUp;
                self.emit(
                    Action::QueueFollowUp {
                        follow_up,
                        mask_path,
                    },
                    out,
                );
            }
            (Some(_), None) => self.tool_failed(NO_MASK, out),
            (None, _) => self.tool_succeeded(out),
        }
    }

    /// The tool call didn't work (`msg` says why): the model hears it, or, with no model
    /// calls left, the thread does.
    fn tool_failed(&mut self, msg: &str, out: &mut Vec<Action>) {
        self.pending_text = None;
        if !self.call_model(CallReason::ToolFailed(msg.to_string()), out) {
            self.end(Outcome::Failed(msg.to_string()), out);
        }
    }

    /// The tool call worked: its reply's text is the answer, unless the rules call the
    /// model again.
    fn tool_succeeded(&mut self, out: &mut Vec<Action>) {
        if let Some(text) = self.pending_text.take() {
            self.show(text);
        }
        if !(self.rules.continue_after_success && self.call_model(CallReason::ToolDone, out)) {
            self.end(Outcome::Replied, out);
        }
    }

    /// Call the model for `reason`, unless the turn has made all its model calls. Returns
    /// whether it did.
    fn call_model(&mut self, reason: CallReason, out: &mut Vec<Action>) -> bool {
        if self.model_calls >= self.rules.model_calls_max {
            return false;
        }
        self.model_calls += 1;
        self.state = State::Thinking;
        out.push(Action::UpdateMessage(self.progress(Phase::Thinking)));
        self.emit(
            Action::CallModel(ModelCall {
                thinking: self.thinking,
                reason,
            }),
            out,
        );
        true
    }

    /// Push `action`, or hold it while a pause or a move holds the turn's steps.
    fn emit(&mut self, action: Action, out: &mut Vec<Action>) {
        if action.starts_step() && self.is_held() {
            self.held.push(action);
        } else {
            out.push(action);
        }
    }

    /// Let the held steps go once nothing holds the turn.
    fn release(&mut self, out: &mut Vec<Action>) {
        if !self.is_held() {
            out.append(&mut self.held);
        }
    }

    /// Add a reply's `text` to what the turn shows (once, when a retry repeats it).
    fn show(&mut self, text: String) {
        let text = text.trim();
        if !text.is_empty() && self.shown.last().map(String::as_str) != Some(text) {
            self.shown.push(text.to_string());
        }
    }

    /// The text shown so far, with the running step's reply.
    fn text(&self) -> String {
        let mut parts: Vec<&str> = self.shown.iter().map(String::as_str).collect();
        if let Some(pending) = &self.pending_text {
            parts.push(pending);
        }
        parts.join("\n\n")
    }

    /// The message's progress in `phase`.
    fn progress(&self, phase: Phase) -> Progress {
        Progress {
            phase,
            text: self.text(),
        }
    }

    /// End the turn with `outcome`, cancelling whatever is still open.
    fn end(&mut self, outcome: Outcome, out: &mut Vec<Action>) {
        let model_running = self.state == State::Thinking && self.held.is_empty();
        let job_ids = match &self.state {
            State::Making(making) => making.open.clone(),
            _ => Vec::new(),
        };
        if model_running || !job_ids.is_empty() {
            out.push(Action::CancelJobs {
                job_ids,
                model_call: model_running,
            });
        }
        // A reply whose step never finished promised nothing that happened.
        self.pending_text = None;
        self.held.clear();
        self.state = State::Ended;
        out.push(Action::EndTurn(TurnEnd {
            outcome,
            text: self.text(),
            results: self.finished.clone(),
        }));
    }
}
