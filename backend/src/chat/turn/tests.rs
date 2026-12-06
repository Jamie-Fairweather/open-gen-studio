//! The turn machine with a fake model and fake jobs.
//!
//! [`Harness`] plays the driver (#410) in miniature: it answers each model call with the
//! next canned answer (parsed as the real job parses it), plans and queues each tool call
//! with the real tools against [`FakeHost`], ends each job as the test says, and builds every
//! conversation with the real context builder, checking it fits the token budget. The stop,
//! pause and move tests drive [`TurnMachine`] by hand instead.

use super::machine::*;
use crate::blueprints::CommercialUse;
use crate::chat::agent::context::{
    build_conversation, estimate_tokens, prompt_budget, ContextInput, PictureInfo,
};
use crate::chat::agent::conversation::{AssistantTurn, ToolCall, Turn, UserPart};
use crate::chat::agent::handles::{HandleTable, PictureRef};
use crate::chat::agent::parse::{parse_reply, AgentReply, ReplyError};
use crate::chat::choice::blueprint::{Terms, NO_EDIT_BLUEPRINT};
use crate::chat::events::{ChatJobEnded, ChatJobEnding};
use crate::chat::store::ChatThreadSettings;
use crate::chat::tools::args::GALLERY_ONLY;
use crate::chat::tools::schema::tool_schemas;
use crate::chat::tools::tests::{licensed, FakeHost};
use crate::chat::tools::{self, FollowUp, JobSpec, Queued, ToolContext, ToolResult, ToolStep};
use crate::db::{ChatStatus, JobKind};
use crate::ipc::{CatalogOrigin, ChatJobRef};
use crate::safety::image_check::IMAGE_BLOCKED;
use crate::safety::prompt_filter::PROMPT_REFUSED;
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

/// The mask every fake Select by name job makes.
const MASK: &str = "C:/lib/chat/t1/inputs/mask_1.png";

/// How a fake job ends, from its id and what was queued.
type JobRule = fn(&str, &JobSpec) -> JobEnd;

/// Every job finishes; a Select by name job makes [`MASK`].
fn all_finish(_: &str, spec: &JobSpec) -> JobEnd {
    JobEnd::Completed {
        mask_path: matches!(spec, JobSpec::SelectMask { .. }).then(|| MASK.to_string()),
        message: "Done".into(),
    }
}

/// A turn run against fakes.
struct Harness {
    /// The machine under test.
    machine: TurnMachine,
    /// The installed things, and every job queued.
    host: FakeHost,
    /// The thread's pictures: `img_1` is dropped in, `img_2` is Gallery item `g-1`.
    handles: HandleTable,
    /// The thread's Blueprint, with "keep untouched areas" on.
    settings: ChatThreadSettings,
    /// Size and note of each picture, for the context builder.
    pictures: HashMap<String, PictureInfo>,
    /// The thread before this turn, oldest first.
    history: Vec<Turn>,
    /// This turn's turns so far: the user's message, then replies and tool responses.
    turn: Vec<Turn>,
    /// The chat's thinking setting.
    thinking: bool,
    /// The Blueprint the user's message approves.
    approved: Option<String>,
    /// The model's answers, in order.
    answers: VecDeque<String>,
    /// How each job ends.
    jobs: JobRule,
    /// Report `.1` missing at the `.0`th step (from 1) instead of running it.
    missing_at_step: Option<(usize, &'static str)>,
    /// Steps started so far.
    steps: usize,
    /// Every model call the machine asked for.
    calls: Vec<ModelCall>,
    /// Every action, in order.
    actions: Vec<Action>,
}

impl Harness {
    /// A turn in a thread on `blueprint`, where the user wrote `message` and the model will
    /// answer `answers` in turn.
    fn new(blueprint: Option<&str>, message: &str, answers: &[&str]) -> Self {
        let mut handles = HandleTable::new();
        handles.add(PictureRef::ChatAsset(PathBuf::from(
            "C:/lib/chat/t1/inputs/drop.png",
        )));
        handles.add(PictureRef::Gallery("g-1".into()));
        Self {
            machine: TurnMachine::new(Rules::V1),
            host: FakeHost::default(),
            handles,
            settings: ChatThreadSettings {
                blueprint_id: blueprint.map(str::to_string),
                keep_untouched: true,
            },
            pictures: HashMap::new(),
            history: Vec::new(),
            turn: vec![Turn::User(vec![UserPart::Text(message.into())])],
            thinking: false,
            approved: None,
            answers: answers.iter().map(|a| a.to_string()).collect(),
            jobs: all_finish,
            missing_at_step: None,
            steps: 0,
            calls: Vec::new(),
            actions: Vec::new(),
        }
    }

    /// The same harness running with `rules`.
    fn rules(mut self, rules: Rules) -> Self {
        self.machine = TurnMachine::new(rules);
        self
    }

    /// Send the user's message and run the turn until nothing more happens.
    fn run(mut self) -> Self {
        let message = Input::UserMessage {
            thinking: self.thinking,
            approved_blueprint_id: self.approved.clone(),
        };
        self.send(message);
        self
    }

    /// Feed `input`, then everything that comes of it.
    fn send(&mut self, input: Input) {
        let mut inputs = VecDeque::from([input]);
        while let Some(input) = inputs.pop_front() {
            for action in self.machine.step(input) {
                self.actions.push(action.clone());
                if action.starts_step() {
                    self.steps += 1;
                    if let Some((at, name)) = self.missing_at_step {
                        if at == self.steps {
                            inputs.push_back(Input::Missing { name: name.into() });
                            continue;
                        }
                    }
                }
                match action {
                    Action::CallModel(call) => inputs.push_back(self.model(call)),
                    Action::RunTool {
                        call,
                        approved_blueprint_id,
                    } => {
                        let ctx = ToolContext {
                            handles: &self.handles,
                            settings: &self.settings,
                            approved_blueprint_id: approved_blueprint_id.as_deref(),
                        };
                        let queued = tools::plan(&call, &ctx, &self.host)
                            .map(|step| tools::queue(step, &self.host));
                        let ended = match &queued {
                            Ok(queued) => self.run_jobs(queued),
                            Err(_) => Vec::new(),
                        };
                        inputs.push_back(Input::ToolQueued(queued));
                        inputs.extend(ended);
                    }
                    Action::QueueFollowUp {
                        follow_up: FollowUp::InpaintAfterMask(after),
                        mask_path,
                    } => {
                        let step = ToolStep::Queue(vec![after.job_spec(&mask_path)]);
                        let queued = tools::queue(step, &self.host);
                        let ended = self.run_jobs(&queued);
                        inputs.push_back(Input::FollowUpQueued(queued));
                        inputs.extend(ended);
                    }
                    Action::UpdateMessage(_) | Action::CancelJobs { .. } | Action::EndTurn(_) => {}
                }
            }
        }
    }

    /// Answer `call` with the next canned answer, after building its conversation.
    fn model(&mut self, call: ModelCall) -> Input {
        match &call.reason {
            CallReason::UserMessage | CallReason::OutOfRoom => {}
            CallReason::BadCall(err) | CallReason::ToolFailed(err) => {
                self.turn.push(Turn::ToolResponse(json!({ "error": err })))
            }
            CallReason::ToolDone => self.turn.push(Turn::ToolResponse(json!({ "ok": true }))),
        }
        self.check_budget(call.thinking);
        let answer = self
            .answers
            .pop_front()
            .unwrap_or_else(|| panic!("model call {} has no canned answer", self.calls.len() + 1));
        self.calls.push(call.clone());
        let reply = parse_reply(&answer, "", call.thinking);
        if let Ok(reply) = &reply {
            self.turn
                .push(Turn::Assistant(AssistantTurn::from(reply.clone())));
        }
        Input::ModelReplied(reply)
    }

    /// The conversation for the next call fits the token budget.
    fn check_budget(&self, thinking: bool) {
        let mut turns = self.history.clone();
        turns.extend(self.turn.iter().cloned());
        let conversation = build_conversation(ContextInput {
            turns,
            blueprints: &self.host.blueprints,
            thread_blueprint: self.settings.blueprint_id.as_deref(),
            handles: &self.handles,
            pictures: &self.pictures,
            keep_untouched: self.settings.keep_untouched,
            thinking,
            tools: tool_schemas(),
        });
        let estimate = estimate_tokens(&conversation, thinking, &self.pictures);
        assert!(
            estimate <= prompt_budget(thinking),
            "{estimate} tokens with thinking {thinking}"
        );
    }

    /// End every job `queued` queued, as [`Self::jobs`] says.
    fn run_jobs(&self, queued: &Queued) -> Vec<Input> {
        let ids = match queued {
            Queued::Jobs(ids) => ids.clone(),
            Queued::JobThen { job_id, .. } => vec![job_id.clone()],
            Queued::Result(_) => Vec::new(),
        };
        let specs = self.host.queued.borrow();
        ids.into_iter()
            .map(|job_id| {
                // The fake host's ids are `job-<n>-<i>`: the n-th spec queued.
                let n: usize = job_id.split('-').nth(1).unwrap().parse().unwrap();
                let end = (self.jobs)(&job_id, &specs[n - 1]);
                Input::JobEnded { job_id, end }
            })
            .collect()
    }

    /// How the turn ended.
    fn end(&self) -> &TurnEnd {
        assert!(self.machine.is_ended(), "the turn is still running");
        self.actions
            .iter()
            .find_map(|action| match action {
                Action::EndTurn(end) => Some(end),
                _ => None,
            })
            .expect("an EndTurn action")
    }

    /// Every spec queued, in order.
    fn queued(&self) -> Vec<JobSpec> {
        self.host.queued.borrow().clone()
    }

    /// Why each model call was made.
    fn reasons(&self) -> Vec<CallReason> {
        self.calls.iter().map(|call| call.reason.clone()).collect()
    }
}

/// A model answer: `text`, then a call to `tool` with `args`.
fn answer(text: &str, tool: &str, args: &[(&str, &str)]) -> String {
    let call = ToolCall {
        name: tool.into(),
        arguments: args
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    };
    format!("{text}\n\n{}", call.to_template_text())
}

/// A recorded gate answer from `agent/fixtures/recorded/`.
fn recorded(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/chat/agent/fixtures/recorded")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A recorded `edit_image` answer with its text argument renamed as the v1 schema names it:
/// the gate's test schema called it `prompt`, the v1 tool calls it `instruction`.
fn recorded_edit(name: &str) -> String {
    recorded(name).replace("<parameter=prompt>", "<parameter=instruction>")
}

/// The single Generate spec at `at` in `queued`.
fn generate(queued: &[JobSpec], at: usize) -> &tools::GenerateSpec {
    match &queued[at] {
        JobSpec::Generate(spec) => spec,
        other => panic!("{other:?}"),
    }
}

/// X2's text and X3's text, as the gate recorded them.
const X2_TEXT: &str = "I will change the raincoat to red leather and add a black umbrella.";
const X3_TEXT: &str =
    "I'll update the raincoat color and material first, then add the umbrella in a separate edit.";

// ---------------------------------------------------------------------------------------
// One canned answer per tool
// ---------------------------------------------------------------------------------------

#[test]
fn generate_image_runs_from_a_canned_answer_and_keeps_braces() {
    let prompt = "a {red|blue} fox in the snow";
    let run = Harness::new(
        Some("z-image-turbo"),
        "Make a fox",
        &[&answer(
            "Making a fox.",
            "generate_image",
            &[("prompt", prompt)],
        )],
    )
    .run();
    let queued = run.queued();
    assert_eq!(queued.len(), 1);
    let spec = generate(&queued, 0);
    assert_eq!(spec.blueprint_id, "z-image-turbo");
    assert_eq!(spec.values.0["prompt"], prompt);
    let end = run.end();
    assert_eq!(end.outcome, Outcome::Replied);
    assert_eq!(end.status(), ChatStatus::Done);
    assert_eq!(end.text, "Making a fox.");
    assert_eq!(end.results, ["job-1-0"]);
    assert_eq!(
        (run.machine.model_calls(), run.machine.tool_calls()),
        (1, 1)
    );
}

#[test]
fn edit_image_runs_the_x2_fixture_as_one_combined_edit_and_ends() {
    let run = Harness::new(
        Some("z-image-turbo"),
        "Make the raincoat red leather and give her a black umbrella",
        &[&recorded_edit("x2_text_plus_call_off.txt")],
    )
    .run();
    let queued = run.queued();
    assert_eq!(queued.len(), 1, "one combined edit");
    let spec = generate(&queued, 0);
    // The thread's Blueprint can't edit: the Edit switches to one that can.
    assert_eq!(spec.blueprint_id, "flux2-klein-4b");
    assert_eq!(
        spec.values.0["prompt"],
        "change the yellow raincoat to red leather and give her a black umbrella"
    );
    assert_eq!(
        spec.values.0["img2img"]["path"],
        "C:/lib/chat/t1/inputs/drop.png"
    );
    assert!(spec.keep_untouched.as_ref().unwrap().on);
    let end = run.end();
    assert_eq!(end.outcome, Outcome::Replied);
    assert_eq!(end.text, X2_TEXT);
    assert_eq!(run.calls.len(), 1, "no second model call");
}

#[test]
fn inpaint_runs_select_mask_then_the_inpaint_as_one_tool_call() {
    let run = Harness::new(
        Some("z-image-turbo"),
        "Make the sky stormy",
        &[&answer(
            "Repainting the sky.",
            "inpaint",
            &[
                ("image", "img_2"),
                ("area", "the sky"),
                ("prompt", "a stormy sky"),
            ],
        )],
    )
    .run();
    let queued = run.queued();
    assert_eq!(queued.len(), 2);
    assert_eq!(
        queued[0],
        JobSpec::SelectMask {
            image_path: "C:/lib/gallery/fox.png".into(),
            area: "the sky".into(),
        }
    );
    let inpaint = generate(&queued, 1);
    assert_eq!(inpaint.blueprint_id, "z-image-turbo");
    assert_eq!(inpaint.values.0["img2img"]["maskPath"], MASK);
    assert_eq!(inpaint.values.0["prompt"], "a stormy sky");
    assert_eq!(run.machine.tool_calls(), 1, "the pair is one call");
    let end = run.end();
    assert_eq!(end.text, "Repainting the sky.");
    assert_eq!(end.results, ["job-1-0", "job-2-0"]);
    assert_eq!(run.calls.len(), 1);
}

#[test]
fn remove_background_runs_on_a_gallery_picture_and_a_dropped_one_is_passed_on() {
    let run = Harness::new(
        Some("z-image-turbo"),
        "Cut her out",
        &[&answer(
            "Cutting her out.",
            "remove_background",
            &[("image", "img_2")],
        )],
    )
    .run();
    assert_eq!(
        run.queued(),
        [JobSpec::RemoveBackground {
            source_id: "g-1".into()
        }]
    );
    assert_eq!(run.end().text, "Cutting her out.");

    // A dropped picture: the plain refusal goes back to the model, which passes it on.
    let relay = "That only works on Gallery pictures. Want me to edit it first?";
    let run = Harness::new(
        Some("z-image-turbo"),
        "Cut her out",
        &[
            &answer(
                "Cutting her out.",
                "remove_background",
                &[("image", "img_1")],
            ),
            relay,
        ],
    )
    .run();
    assert!(run.queued().is_empty());
    assert_eq!(
        run.reasons(),
        [
            CallReason::UserMessage,
            CallReason::ToolFailed(GALLERY_ONLY.into())
        ]
    );
    let end = run.end();
    assert_eq!(end.outcome, Outcome::Replied);
    // The first reply promised something that didn't happen, so only the second shows.
    assert_eq!(end.text, relay);
}

#[test]
fn upscale_runs_with_refine() {
    let run = Harness::new(
        Some("z-image-turbo"),
        "Make it bigger and sharper",
        &[&answer(
            "Upscaling it.",
            "upscale",
            &[("image", "img_2"), ("refine", "true")],
        )],
    )
    .run();
    match run.queued().as_slice() {
        [JobSpec::Upscale { source_id, request }] => {
            assert_eq!(source_id, "g-1");
            assert!(request.usdu);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(run.end().text, "Upscaling it.");
}

// ---------------------------------------------------------------------------------------
// Reply plus call, and CONTINUE_AFTER_SUCCESS
// ---------------------------------------------------------------------------------------

#[test]
fn the_x3_fixture_ends_after_one_call_unless_continue_after_success_is_on() {
    // The app runs with the named const, off by default.
    assert_eq!(Rules::V1.continue_after_success, CONTINUE_AFTER_SUCCESS);
    assert_eq!(Rules::default(), Rules::V1);

    // Off: the promise of a second edit is shown, and the turn ends.
    let run = Harness::new(
        Some("flux2-klein-4b"),
        "Make the raincoat red leather and add an umbrella",
        &[&recorded_edit("x3_text_plus_call_on.txt")],
    )
    .rules(Rules {
        continue_after_success: false,
        ..Rules::V1
    });
    let mut run = Harness {
        thinking: true,
        ..run
    }
    .run();
    assert_eq!(run.calls.len(), 1);
    assert_eq!(run.queued().len(), 1);
    assert_eq!(run.end().text, X3_TEXT);
    assert_eq!(run.end().outcome, Outcome::Replied);
    run.send(Input::ModelReplied(Ok(AgentReply {
        text: "late".into(),
        reasoning: None,
        call: None,
        echo: "late".into(),
        dropped_tail: false,
    })));
    assert_eq!(run.calls.len(), 1, "nothing happens after the end");

    // On: the model is called again after each success and takes its next step.
    let umbrella = answer(
        "Now the umbrella.",
        "edit_image",
        &[
            ("image", "img_2"),
            ("instruction", "give her a black umbrella"),
        ],
    );
    let run = Harness::new(
        Some("flux2-klein-4b"),
        "Make the raincoat red leather and add an umbrella",
        &[
            &recorded_edit("x3_text_plus_call_on.txt"),
            &umbrella,
            "Done: a red leather raincoat and a black umbrella.",
        ],
    )
    .rules(Rules {
        continue_after_success: true,
        ..Rules::V1
    });
    let run = Harness {
        thinking: true,
        ..run
    }
    .run();
    assert_eq!(
        run.reasons(),
        [
            CallReason::UserMessage,
            CallReason::ToolDone,
            CallReason::ToolDone
        ]
    );
    assert!(run.calls.iter().all(|call| call.thinking));
    let queued = run.queued();
    assert_eq!(queued.len(), 2);
    assert_eq!(
        generate(&queued, 1).values.0["prompt"],
        "give her a black umbrella"
    );
    assert_eq!(
        run.end().text,
        format!(
            "{X3_TEXT}\n\nNow the umbrella.\n\nDone: a red leather raincoat and a black umbrella."
        )
    );
}

#[test]
fn text_after_the_call_is_ignored_and_reply_plus_call_needs_no_second_model_call() {
    let with_tail = format!(
        "{}\nDone! It is bigger now.",
        answer("On it.", "upscale", &[("image", "img_2")])
    );
    let run = Harness::new(Some("z-image-turbo"), "Bigger", &[&with_tail]).run();
    let end = run.end();
    assert_eq!(end.text, "On it.");
    assert!(!end.text.contains("Done!"));
    assert_eq!(run.calls.len(), 1);
    assert_eq!(run.queued().len(), 1);

    // One call per reply: a second call in the same reply never runs.
    let two = format!(
        "{}\n{}",
        answer(
            "Editing.",
            "edit_image",
            &[("image", "img_2"), ("instruction", "red")]
        ),
        answer("", "upscale", &[("image", "img_2")])
    );
    let run = Harness::new(Some("flux2-klein-4b"), "Red, then bigger", &[&two]).run();
    let queued = run.queued();
    assert_eq!(queued.len(), 1);
    assert!(matches!(queued[0], JobSpec::Generate(_)));
    assert_eq!(run.machine.tool_calls(), 1);
    assert_eq!(run.end().text, "Editing.");
}

// ---------------------------------------------------------------------------------------
// Retries
// ---------------------------------------------------------------------------------------

#[test]
fn a_bad_call_gets_one_retry_with_its_error_then_a_plain_error() {
    // The gate's own X2 answer names the text `prompt`: a bad call for the v1 schema. The
    // error goes back, and the retry works.
    let run = Harness::new(
        Some("flux2-klein-4b"),
        "Red leather and an umbrella",
        &[
            &recorded("x2_text_plus_call_off.txt"),
            &recorded_edit("x2_text_plus_call_off.txt"),
        ],
    )
    .run();
    match &run.reasons()[..] {
        [CallReason::UserMessage, CallReason::BadCall(err)] => {
            assert!(err.contains("instruction"), "{err}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(run.queued().len(), 1);
    assert_eq!(run.end().outcome, Outcome::Replied);
    assert_eq!(run.end().text, X2_TEXT, "shown once");

    // Two bad calls in a row: a reply that doesn't parse, then an unknown picture.
    let run = Harness::new(
        Some("flux2-klein-4b"),
        "Red",
        &[
            "Editing.\n<tool_call>\n<function=edit_image>\n",
            &answer(
                "Editing.",
                "edit_image",
                &[("image", "img_9"), ("instruction", "red")],
            ),
            "never asked",
        ],
    )
    .run();
    assert_eq!(run.calls.len(), 2);
    assert!(matches!(run.reasons()[1], CallReason::BadCall(_)));
    assert!(run.queued().is_empty());
    let end = run.end();
    assert_eq!(end.outcome, Outcome::Failed(BAD_CALL_LINE.into()));
    assert_eq!(end.status(), ChatStatus::Failed);
    assert_eq!(end.error().as_deref(), Some(BAD_CALL_LINE));
    assert_eq!(end.text, "");
}

#[test]
fn out_of_room_retries_once_with_thinking_off_then_says_so_plainly() {
    let edit = recorded_edit("x3_text_plus_call_on.txt");
    let run = Harness {
        thinking: true,
        ..Harness::new(Some("flux2-klein-4b"), "Red leather", &["", &edit])
    }
    .run();
    assert_eq!(
        run.calls,
        [
            ModelCall {
                thinking: true,
                reason: CallReason::UserMessage
            },
            ModelCall {
                thinking: false,
                reason: CallReason::OutOfRoom
            },
        ]
    );
    assert_eq!(run.end().outcome, Outcome::Replied);
    assert_eq!(run.queued().len(), 1);

    // The retry fails too: the plain line.
    let run = Harness {
        thinking: true,
        ..Harness::new(
            Some("flux2-klein-4b"),
            "Red leather",
            &["", "", "never asked"],
        )
    }
    .run();
    assert_eq!(run.calls.len(), 2);
    assert_eq!(run.end().outcome, Outcome::Failed(OUT_OF_ROOM_LINE.into()));
    assert_eq!(
        OUT_OF_ROOM_LINE,
        "The model used up its answer length while thinking. Try again, or turn thinking off."
    );
}

// ---------------------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------------------

/// An edit answer for step `n`.
fn edit_answer(n: usize) -> String {
    answer(
        &format!("Edit {n}."),
        "edit_image",
        &[("image", "img_2"), ("instruction", &format!("change {n}"))],
    )
}

#[test]
fn a_turn_never_makes_more_than_three_model_calls_or_four_tool_calls() {
    let answers: Vec<String> = (1..=10).map(edit_answer).collect();
    let answers: Vec<&str> = answers.iter().map(String::as_str).collect();

    // Every call works and the model keeps going: three model calls, three edits.
    let run = Harness::new(Some("flux2-klein-4b"), "Keep going", &answers)
        .rules(Rules {
            continue_after_success: true,
            ..Rules::V1
        })
        .run();
    assert_eq!(run.machine.model_calls(), MODEL_CALLS_MAX);
    assert_eq!(run.machine.tool_calls(), 3);
    assert_eq!(run.queued().len(), 3);
    assert_eq!(run.end().outcome, Outcome::Replied);

    // Every tool fails: three model calls, then the tool's own message.
    let run = Harness {
        host: FakeHost {
            blueprints: vec![licensed("z-image-turbo", "z-image", CommercialUse::Yes)],
            ..FakeHost::default()
        },
        ..Harness::new(Some("z-image-turbo"), "Keep trying", &answers)
    }
    .run();
    assert_eq!(run.machine.model_calls(), MODEL_CALLS_MAX);
    assert!(run.queued().is_empty());
    assert_eq!(run.end().outcome, Outcome::Failed(NO_EDIT_BLUEPRINT.into()));

    // With room for more model calls, the tool limit holds on its own.
    let run = Harness::new(Some("flux2-klein-4b"), "Keep going", &answers)
        .rules(Rules {
            model_calls_max: 10,
            continue_after_success: true,
            ..Rules::V1
        })
        .run();
    assert_eq!(run.machine.tool_calls(), TOOL_CALLS_MAX);
    assert_eq!(run.queued().len(), TOOL_CALLS_MAX as usize);
    assert_eq!(run.calls.len(), 5);
    assert_eq!(run.end().outcome, Outcome::Failed(TOOL_LIMIT_LINE.into()));
    // The four edits that ran are kept, with their text.
    assert_eq!(run.end().results.len(), 4);
    assert!(run.end().text.ends_with("Edit 4."));
}

#[test]
fn the_inpaint_pair_counts_as_one_tool_call() {
    let inpaint = answer(
        "Repainting the sky.",
        "inpaint",
        &[("image", "img_2"), ("area", "sky"), ("prompt", "storm")],
    );
    let run = Harness::new(Some("z-image-turbo"), "Storm", &[&inpaint, &edit_answer(2)])
        .rules(Rules {
            tool_calls_max: 1,
            continue_after_success: true,
            ..Rules::V1
        })
        .run();
    // Both jobs of the pair ran under a limit of one call; the next call is over it.
    assert_eq!(run.queued().len(), 2);
    assert_eq!(run.machine.tool_calls(), 1);
    assert_eq!(run.end().outcome, Outcome::Failed(TOOL_LIMIT_LINE.into()));
    assert_eq!(run.end().text, "Repainting the sky.");
}

#[test]
fn a_fifty_turn_thread_with_pictures_still_gets_an_answer() {
    let mut run = Harness::new(
        Some("z-image-turbo"),
        "One more fox, please",
        &[&answer(
            "Making one more.",
            "generate_image",
            &[("prompt", "a fox")],
        )],
    );
    let filler = "a long paragraph about the picture ".repeat(100);
    for step in 0..25 {
        let text = format!("message {step}: {filler}");
        if step % 3 == 0 {
            let handle = run
                .handles
                .add(PictureRef::Gallery(format!("g-{step}")))
                .to_string();
            run.pictures.insert(
                handle.clone(),
                PictureInfo {
                    width: 1920,
                    height: 1080,
                    note: format!("picture {step}"),
                },
            );
            run.history.push(Turn::User(vec![
                UserPart::Picture(handle.as_str().into()),
                UserPart::Text(text),
            ]));
        } else {
            run.history.push(Turn::User(vec![UserPart::Text(text)]));
        }
        run.history.push(Turn::Assistant(AssistantTurn {
            text: format!("reply {step}: {filler}"),
            ..AssistantTurn::default()
        }));
    }
    assert_eq!(run.history.len(), 50);
    // The harness checks every call's conversation fits the budget.
    let run = run.run();
    assert_eq!(run.calls.len(), 1);
    assert_eq!(run.end().outcome, Outcome::Replied);
    assert_eq!(run.end().text, "Making one more.");
}

// ---------------------------------------------------------------------------------------
// Safety, uninstalls and confirmations
// ---------------------------------------------------------------------------------------

/// The default install plus a Mine Flux.2 Blueprint, `my-flux`.
fn with_mine() -> FakeHost {
    let mut mine = licensed("my-flux", "flux2", CommercialUse::Yes);
    mine.source = CatalogOrigin::Mine;
    let mut host = FakeHost::default();
    host.blueprints.push(mine);
    host
}

#[test]
fn a_prompt_block_ends_the_turn_and_no_generate_follows_on_a_mine_blueprint() {
    let run = Harness {
        host: FakeHost {
            refuse: Some(PROMPT_REFUSED.into()),
            ..with_mine()
        },
        ..Harness::new(
            Some("z-image-turbo"),
            "Make it",
            &[
                &answer("Making it.", "generate_image", &[("prompt", "a picture")]),
                // What the model might try next, on the Mine Blueprint: never asked for.
                &answer(
                    "Trying again.",
                    "edit_image",
                    &[("image", "img_2"), ("instruction", "x")],
                ),
            ],
        )
    }
    // Even with room and a reason to call the model again.
    .rules(Rules {
        continue_after_success: true,
        ..Rules::V1
    })
    .run();
    assert_eq!(run.calls.len(), 1);
    assert_eq!(run.answers.len(), 1, "the model is never asked again");
    assert!(run.queued().is_empty());
    let end = run.end();
    assert_eq!(
        end.outcome,
        Outcome::Blocked {
            reason: PROMPT_REFUSED.into()
        }
    );
    assert_eq!(end.status(), ChatStatus::Failed);
    assert_eq!(end.error().as_deref(), Some(BLOCKED_LINE));
}

#[test]
fn an_image_block_from_a_job_ends_the_turn_and_cancels_the_rest() {
    fn first_blocked(job_id: &str, spec: &JobSpec) -> JobEnd {
        if job_id == "job-1-0" {
            JobEnd::Failed(IMAGE_BLOCKED.into())
        } else {
            all_finish(job_id, spec)
        }
    }
    let run = Harness {
        host: with_mine(),
        jobs: first_blocked,
        ..Harness::new(
            Some("my-flux"),
            "Two foxes",
            &[
                &answer(
                    "Making two.",
                    "generate_image",
                    &[("prompt", "a fox"), ("count", "2")],
                ),
                &edit_answer(2),
            ],
        )
    }
    .rules(Rules {
        continue_after_success: true,
        ..Rules::V1
    })
    .run();
    assert_eq!(generate(&run.queued(), 0).blueprint_id, "my-flux");
    assert!(run.actions.contains(&Action::CancelJobs {
        job_ids: vec!["job-1-1".into()],
        model_call: false,
    }));
    assert_eq!(run.calls.len(), 1);
    assert_eq!(run.queued().len(), 1, "no further generate");
    assert_eq!(
        run.end().outcome,
        Outcome::Blocked {
            reason: IMAGE_BLOCKED.into()
        }
    );
    assert!(run.end().results.is_empty());
}

#[test]
fn an_uninstall_mid_turn_ends_it_with_the_plain_line() {
    // The Blueprint goes between the mask and the inpaint (step 3).
    let run = Harness {
        missing_at_step: Some((3, "Flux.2 [klein] 4B")),
        ..Harness::new(
            Some("flux2-klein-4b"),
            "Storm",
            &[&answer(
                "Repainting the sky.",
                "inpaint",
                &[("image", "img_2"), ("area", "sky"), ("prompt", "storm")],
            )],
        )
    }
    .run();
    assert_eq!(run.queued().len(), 1, "no inpaint after the mask");
    let end = run.end();
    assert_eq!(
        end.outcome,
        Outcome::Failed("Flux.2 [klein] 4B was uninstalled, so I stopped.".into())
    );
    assert_eq!(end.results, ["job-1-0"]);
    assert_eq!(end.text, "");

    // The chat model goes before the first call: nothing was running to cancel.
    let run = Harness {
        missing_at_step: Some((1, "Qwen3.5 9B")),
        ..Harness::new(Some("flux2-klein-4b"), "Hi", &[])
    }
    .run();
    assert!(run.calls.is_empty());
    assert!(!run
        .actions
        .iter()
        .any(|a| matches!(a, Action::CancelJobs { .. })));
    assert_eq!(run.end().error(), Some(uninstalled_line("Qwen3.5 9B")));
}

#[test]
fn a_stricter_licence_ends_with_a_confirm_part_and_the_approved_follow_up_edits() {
    let host = || FakeHost {
        blueprints: vec![
            licensed("z-image-turbo", "z-image", CommercialUse::Yes),
            licensed("flux3-image-klein", "flux3", CommercialUse::RevenueCap),
        ],
        ..FakeHost::default()
    };
    let edit = answer(
        "Adding a hat.",
        "edit_image",
        &[("image", "img_2"), ("instruction", "add a hat")],
    );
    let run = Harness {
        host: host(),
        ..Harness::new(Some("z-image-turbo"), "Add a hat", &[&edit])
    }
    .run();
    assert!(run.queued().is_empty());
    let end = run.end();
    assert_eq!(
        end.outcome,
        Outcome::NeedsConfirmation {
            from: "z-image-turbo".into(),
            to: "flux3-image-klein".into(),
            from_terms: Terms::Licensed(CommercialUse::Yes),
            to_terms: Terms::Licensed(CommercialUse::RevenueCap),
        }
    );
    assert_eq!(end.status(), ChatStatus::Done);
    assert_eq!(end.error(), None);
    assert_eq!(end.text, "", "the Edit hasn't happened yet");

    // The user says yes: the next message carries the Blueprint, and the Edit runs on it.
    let run = Harness {
        host: host(),
        approved: Some("flux3-image-klein".into()),
        ..Harness::new(Some("z-image-turbo"), "Yes, go ahead", &[&edit])
    }
    .run();
    assert_eq!(generate(&run.queued(), 0).blueprint_id, "flux3-image-klein");
    assert_eq!(run.end().outcome, Outcome::Replied);
}

#[test]
fn with_no_edit_blueprint_the_plain_message_is_passed_on() {
    let relay = "No installed Blueprint can edit pictures. Install Flux.2 [klein] 4B to do that.";
    let run = Harness {
        host: FakeHost {
            blueprints: vec![licensed("z-image-turbo", "z-image", CommercialUse::Yes)],
            ..FakeHost::default()
        },
        ..Harness::new(
            Some("z-image-turbo"),
            "Add a hat",
            &[&edit_answer(1), relay],
        )
    }
    .run();
    assert_eq!(
        run.reasons()[1],
        CallReason::ToolFailed(NO_EDIT_BLUEPRINT.into())
    );
    assert_eq!(run.end().text, relay);
    assert_eq!(run.end().outcome, Outcome::Replied);
}

#[test]
fn a_select_by_name_that_finds_nothing_is_a_tool_failure() {
    fn nothing_found(_: &str, _: &JobSpec) -> JobEnd {
        JobEnd::Completed {
            mask_path: None,
            message: "Couldn't find the sky.".into(),
        }
    }
    let run = Harness {
        jobs: nothing_found,
        ..Harness::new(
            Some("z-image-turbo"),
            "Storm",
            &[
                &answer(
                    "Repainting.",
                    "inpaint",
                    &[("image", "img_2"), ("area", "sky"), ("prompt", "storm")],
                ),
                "I couldn't find a sky in that picture.",
            ],
        )
    }
    .run();
    assert_eq!(run.queued().len(), 1);
    assert_eq!(
        run.reasons()[1],
        CallReason::ToolFailed("Couldn't find the sky.".into())
    );
    assert_eq!(run.end().text, "I couldn't find a sky in that picture.");
}

// ---------------------------------------------------------------------------------------
// Stop, pause, resume and moving the library (driven by hand)
// ---------------------------------------------------------------------------------------

/// A started turn: the user's message has called the model.
fn started(rules: Rules) -> TurnMachine {
    let mut machine = TurnMachine::new(rules);
    let actions = machine.step(Input::UserMessage {
        thinking: true,
        approved_blueprint_id: None,
    });
    assert!(matches!(
        actions.as_slice(),
        [
            Action::UpdateMessage(Progress {
                phase: Phase::Thinking,
                ..
            }),
            Action::CallModel(_)
        ]
    ));
    machine
}

/// A parsed reply calling `generate_image`, with `text`.
fn generate_reply(text: &str) -> Result<AgentReply, ReplyError> {
    parse_reply(
        &answer(text, "generate_image", &[("prompt", "a fox")]),
        "",
        false,
    )
}

/// The EndTurn among `actions`.
fn ended(actions: &[Action]) -> &TurnEnd {
    match actions.last() {
        Some(Action::EndTurn(end)) => end,
        other => panic!("{other:?}"),
    }
}

fn finished(job_id: &str) -> Input {
    Input::JobEnded {
        job_id: job_id.into(),
        end: JobEnd::Completed {
            mask_path: None,
            message: "Done".into(),
        },
    }
}

#[test]
fn stop_while_thinking_cancels_the_model_call() {
    let mut machine = started(Rules::V1);
    let actions = machine.step(Input::Stop);
    assert_eq!(
        actions[0],
        Action::CancelJobs {
            job_ids: Vec::new(),
            model_call: true
        }
    );
    let end = ended(&actions);
    assert_eq!(end.outcome, Outcome::Stopped);
    assert_eq!(end.status(), ChatStatus::Cancelled);
    assert_eq!(end.error(), None);
    // A reply that arrives anyway does nothing.
    assert!(machine
        .step(Input::ModelReplied(generate_reply("Late.")))
        .is_empty());
}

#[test]
fn stop_while_making_keeps_finished_results_and_cancels_the_rest() {
    let mut machine = started(Rules::V1);
    let actions = machine.step(Input::ModelReplied(generate_reply("Making two.")));
    assert!(matches!(actions.as_slice(), [Action::RunTool { .. }]));
    let actions = machine.step(Input::ToolQueued(Ok(Queued::Jobs(vec![
        "a".into(),
        "b".into(),
    ]))));
    assert_eq!(
        actions,
        [Action::UpdateMessage(Progress {
            phase: Phase::Making,
            text: "Making two.".into()
        })]
    );
    assert!(machine.step(finished("a")).is_empty());
    let actions = machine.step(Input::Stop);
    assert_eq!(
        actions[0],
        Action::CancelJobs {
            job_ids: vec!["b".into()],
            model_call: false
        }
    );
    let end = ended(&actions);
    assert_eq!(end.outcome, Outcome::Stopped);
    assert_eq!(end.results, ["a"]);
    assert!(machine.step(finished("b")).is_empty());

    // Jobs queued after a stop are cancelled at once.
    let mut machine = started(Rules::V1);
    machine.step(Input::ModelReplied(generate_reply("Making.")));
    machine.step(Input::Stop);
    assert_eq!(
        machine.step(Input::ToolQueued(Ok(Queued::Jobs(vec!["late".into()])))),
        [Action::CancelJobs {
            job_ids: vec!["late".into()],
            model_call: false
        }]
    );
}

#[test]
fn a_cancel_from_the_queue_counts_as_stop_and_a_pause_as_pause() {
    let event = |kind, ending| ChatJobEnded {
        job_id: "j".into(),
        kind,
        chat: ChatJobRef {
            thread_id: "t".into(),
            message_id: "m".into(),
        },
        ending,
    };
    assert_eq!(
        Input::from(event(JobKind::Generate, ChatJobEnding::Cancelled)),
        Input::Stop
    );
    assert_eq!(
        Input::from(event(JobKind::Chat, ChatJobEnding::Paused)),
        Input::Pause
    );
    assert_eq!(
        Input::from(event(
            JobKind::Chat,
            ChatJobEnding::Failed("ComfyUI stopped".into())
        )),
        Input::ModelFailed("ComfyUI stopped".into())
    );
    assert_eq!(
        Input::from(event(
            JobKind::Upscale,
            ChatJobEnding::Failed("disk full".into())
        )),
        Input::JobEnded {
            job_id: "j".into(),
            end: JobEnd::Failed("disk full".into())
        }
    );
    assert_eq!(
        Input::from(event(
            JobKind::Chat,
            ChatJobEnding::BadReply(ReplyError::OutOfRoom)
        )),
        Input::ModelReplied(Err(ReplyError::OutOfRoom))
    );
    assert_eq!(
        Input::from(event(
            JobKind::SelectMask,
            ChatJobEnding::Completed {
                mask_path: Some(MASK.into()),
                message: "Found".into()
            }
        )),
        Input::JobEnded {
            job_id: "j".into(),
            end: JobEnd::Completed {
                mask_path: Some(MASK.into()),
                message: "Found".into()
            }
        }
    );

    // A model call that fails ends the turn with its error.
    let mut machine = started(Rules::V1);
    let actions = machine.step(Input::ModelFailed("ComfyUI stopped".into()));
    assert_eq!(actions.len(), 1, "nothing left running to cancel");
    assert_eq!(
        ended(&actions).outcome,
        Outcome::Failed("ComfyUI stopped".into())
    );
}

#[test]
fn pause_holds_the_next_step_and_resume_continues() {
    let rules = Rules {
        continue_after_success: true,
        ..Rules::V1
    };
    let mut machine = started(rules);
    machine.step(Input::ModelReplied(generate_reply("Making.")));
    machine.step(Input::ToolQueued(Ok(Queued::Jobs(vec!["a".into()]))));
    assert!(machine.step(Input::Pause).is_empty());
    assert!(machine.is_held());
    // The job ends while paused: the next model call waits.
    let actions = machine.step(finished("a"));
    assert!(!actions.iter().any(Action::starts_step), "{actions:?}");
    assert!(!machine.is_ended());
    let actions = machine.step(Input::Resume);
    assert!(
        matches!(
            actions.as_slice(),
            [Action::CallModel(ModelCall {
                reason: CallReason::ToolDone,
                ..
            })]
        ),
        "{actions:?}"
    );
    let actions = machine.step(Input::ModelReplied(Ok(AgentReply {
        text: "Here it is.".into(),
        reasoning: None,
        call: None,
        echo: "Here it is.".into(),
        dropped_tail: false,
    })));
    let end = ended(&actions);
    assert_eq!(end.text, "Making.\n\nHere it is.");
    assert_eq!(end.results, ["a"]);

    // A stop while the next call is held has no model call to cancel.
    let mut machine = started(rules);
    machine.step(Input::ModelReplied(generate_reply("Making.")));
    machine.step(Input::ToolQueued(Ok(Queued::Jobs(vec!["a".into()]))));
    machine.step(Input::Pause);
    machine.step(finished("a"));
    let actions = machine.step(Input::Stop);
    assert_eq!(actions.len(), 1);
    assert_eq!(ended(&actions).outcome, Outcome::Stopped);
    assert!(
        machine.step(Input::Resume).is_empty(),
        "nothing held is let go"
    );
}

#[test]
fn a_library_move_starts_no_new_step_then_carries_on_or_interrupts() {
    let mut machine = started(Rules::V1);
    machine.step(Input::RelocationStarted);
    // The reply arrives during the move: its tool call waits.
    let actions = machine.step(Input::ModelReplied(generate_reply("Making.")));
    assert!(actions.is_empty(), "{actions:?}");
    // A pause and its resume during the move let nothing go either.
    machine.step(Input::Pause);
    assert!(machine.step(Input::Resume).is_empty());
    let actions = machine.step(Input::RelocationEnded);
    assert!(matches!(actions.as_slice(), [Action::RunTool { .. }]));

    // Or the move interrupts it: open jobs are cancelled, finished ones kept.
    let mut machine = started(Rules::V1);
    machine.step(Input::ModelReplied(generate_reply("Making.")));
    machine.step(Input::ToolQueued(Ok(Queued::Jobs(vec![
        "a".into(),
        "b".into(),
    ]))));
    machine.step(Input::RelocationStarted);
    machine.step(finished("a"));
    let actions = machine.step(Input::Interrupt);
    assert_eq!(
        actions[0],
        Action::CancelJobs {
            job_ids: vec!["b".into()],
            model_call: false
        }
    );
    let end = ended(&actions);
    assert_eq!(end.outcome, Outcome::Interrupted);
    assert_eq!(end.status(), ChatStatus::Interrupted);
    assert_eq!(end.error().as_deref(), Some(INTERRUPTED_LINE));
    assert_eq!(end.results, ["a"]);
}

#[test]
fn a_tool_result_ends_or_retries_by_its_kind() {
    // A refusal at queue time that is no safety block is a plain failure the model hears.
    let mut machine = started(Rules::V1);
    machine.step(Input::ModelReplied(generate_reply("Making.")));
    let actions = machine.step(Input::ToolQueued(Ok(Queued::Result(ToolResult::Message(
        "The queue is full.".into(),
    )))));
    assert!(actions.contains(&Action::CallModel(ModelCall {
        thinking: true,
        reason: CallReason::ToolFailed("The queue is full.".into()),
    })));
    // A message that only talks about safety is not a block.
    let mut machine = started(Rules::V1);
    machine.step(Input::ModelReplied(generate_reply("Making.")));
    machine.step(Input::ToolQueued(Ok(Queued::Jobs(vec!["a".into()]))));
    let actions = machine.step(Input::JobEnded {
        job_id: "a".into(),
        end: JobEnd::Failed("blocked by a safety check".into()),
    });
    assert!(!machine.is_ended(), "{actions:?}");
    // A job of another step is ignored.
    let mut machine = started(Rules::V1);
    machine.step(Input::ModelReplied(generate_reply("Making.")));
    machine.step(Input::ToolQueued(Ok(Queued::Jobs(vec!["a".into()]))));
    assert!(machine.step(finished("other")).is_empty());
}
