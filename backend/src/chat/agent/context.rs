//! The context builder: one chat branch, and what the app knows about the thread, as a
//! [`Conversation`] that fits in the model's context (spec #391, 4.2 and 4.3).
//!
//! [`build_conversation`] is pure: the caller (the turn driver) reads the branch, the
//! Blueprints and the pictures, and passes them in with the tool schemas. Nothing here calls
//! ComfyUI.
//!
//! # System text
//!
//! [`Conversation::system`] is only our part. The renderer ([`super::render`]) puts the
//! `# Tools` block and the chat template's tool-call instructions in front of it, so the
//! model reads: tools, template text, then ours. Ours is, in order:
//! - the role ([`ROLE`]);
//! - context: the thread's Blueprint, the installed Blueprints (at most
//!   [`BLUEPRINT_LIST_MAX`], the thread's first, then the ones that can Edit), whether "keep
//!   untouched areas" is on, and the picture handles with the tools that accept each one;
//! - the rules, including the ones the raw-mode gate test showed were needed, the aspect
//!   ratios `generate_image` makes (#450), the sizes it takes and the way to a bigger
//!   picture (#463), and that the agent never installs anything itself: a missing model
//!   gets one short line pointing at the chat's Install card ([`MISSING_MODEL_RULE`], #476);
//! - prompt-writing guidance for the model families in use only: Prompt Enhance's
//!   per-family hints ([`crate::prompt_tools::family_guidance`]).
//!
//! Only tools in the input's schemas are named, in the rules and beside the handles.
//!
//! # Token budget (open question 13)
//!
//! Qwen3.5 reads [`CONTEXT_TOKENS`] tokens in all, and that includes the answer. Tokens are
//! estimated, not counted: text at [`CHARS_PER_TOKEN`] characters a token, and a picture at
//! one token per [`PIXELS_PER_TOKEN_SIDE`]² pixels (a 1920×1080 picture is about 2,000).
//! The prompt may take what is left after the answer ([`answer_tokens`]) and a margin for
//! the estimate's error ([`ESTIMATE_MARGIN`]).
//!
//! Nothing is cached between calls, so every call reads the whole prompt again. In the gate
//! test a ~9k-token system turn with one full-HD picture took about 5 s on a 16 GB card,
//! and a short chat 0.5–1 s. So pictures stay small even when there is room:
//! - the current picture (the handle table's latest) goes in with its longest side at most
//!   [`CURRENT_PICTURE_SIDE`] px (at most ~1,000 tokens), enough to see what to edit;
//! - at most [`OLDER_PICTURES_MAX`] older pictures go in, shrunk to
//!   [`OLDER_PICTURE_SIDE`] px (at most ~250 tokens each), enough to tell them apart;
//! - a picture shown again later, and the rest, go in as their text note.
//!
//! When the branch is still too big:
//! 1. older pictures drop to their text note, oldest first;
//! 2. then the oldest turns go, a user message with the replies to it at a time. The first
//!    user message and the newest exchange (the latest user message and everything after
//!    it) always stay. The system text then says turns are left out. Summarising them is
//!    a v2 idea.
//! 3. If that is still not enough, the current picture shrinks to the older size, then to
//!    its note.
//!
//! One user text longer than [`TEXT_PART_MAX_CHARS`] is cut first, so a huge paste can't
//! push out the rest of the thread.

use super::conversation::{Conversation, PicturePart, ToolSchema, Turn, UserPart};
use super::graph::ChatSampling;
use super::handles::{HandleTable, PictureHandle};
use super::render::{render, VISION_BLOCK};
use crate::blueprints::Blueprint;
use crate::chat::choice::edit::{edit_supported, is_installed};
use crate::chat::tools::aspect::ASPECTS;
use crate::media::MediaCategory;
use crate::prompt_tools::{family_guidance, prompt_checklist, PromptTarget};
use std::collections::{HashMap, HashSet};

/// The most tokens Qwen3.5 reads in one call, the answer included.
pub(crate) const CONTEXT_TOKENS: u32 = 32_768;

/// The answer's `max_length` with thinking off: Prompt Tools' length (spec 4.4). A reply is
/// a sentence or two plus one tool call, far below this.
pub(crate) const ANSWER_TOKENS: u32 = 1024;

/// The answer's `max_length` with thinking on: the reasoning shares it with the answer.
pub(crate) const ANSWER_TOKENS_THINKING: u32 = 4096;

/// Tokens kept free for the estimate's error: four characters a token undercounts text
/// that isn't English prose, and the chat template adds special tokens.
pub(crate) const ESTIMATE_MARGIN: u32 = 2048;

/// Characters per token in the estimate.
pub(crate) const CHARS_PER_TOKEN: u32 = 4;

/// The side of the square of pixels one picture token covers in the estimate.
pub(crate) const PIXELS_PER_TOKEN_SIDE: u32 = 32;

/// The longest side the current picture is sent at, in pixels.
pub(crate) const CURRENT_PICTURE_SIDE: u32 = 1024;

/// The longest side older pictures are sent at, in pixels.
pub(crate) const OLDER_PICTURE_SIDE: u32 = 512;

/// The most older pictures (besides the current one) the model sees.
pub(crate) const OLDER_PICTURES_MAX: usize = 4;

/// The most installed Blueprints the system text lists. People with many Mine Blueprints
/// get the first ones and a count of the rest.
pub(crate) const BLUEPRINT_LIST_MAX: usize = 12;

/// The most picture handles the system text lists, newest first; the latest picture is
/// always among them.
pub(crate) const HANDLE_LIST_MAX: usize = 16;

/// The most characters one user text keeps (about 2,000 tokens).
pub(crate) const TEXT_PART_MAX_CHARS: usize = 8_000;

/// The most Blueprint names one family's guidance line lists.
const FAMILY_NAMES_MAX: usize = 3;

/// Estimated tokens each turn adds around its content (`<|im_start|>role`, `<|im_end|>`, an
/// empty `<think>` block).
const TURN_OVERHEAD_TOKENS: u32 = 16;

/// The opening of our system text: who the model is.
pub(crate) const ROLE: &str = "You are the assistant inside Open Gen Studio, a local image \
studio. You make and change pictures with tools. Reply in one or two short, plain sentences.";

/// The line the system text gets when old turns were left out.
const LEFT_OUT_LINE: &str = "- Some earlier messages of this chat are left out to save room.";

/// What the builder knows about one picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PictureInfo {
    /// Its width in pixels; 0 when unknown.
    pub(crate) width: u32,
    /// Its height in pixels; 0 when unknown.
    pub(crate) height: u32,
    /// One line on what it is (`the cat picture the user sent`, `made by generate_image`).
    /// It stands in for the picture when the picture is left out.
    pub(crate) note: String,
}

/// Everything one conversation is built from.
#[derive(Debug, Clone)]
pub(crate) struct ContextInput<'a> {
    /// The active branch's turns, oldest first, with every picture as sent by the user
    /// (`max_side: None`).
    pub(crate) turns: Vec<Turn>,
    /// The Blueprints. Installed image ones are listed; the Edit-capable ones are found with
    /// [`edit_supported`].
    pub(crate) blueprints: &'a [Blueprint],
    /// The id of the thread's Blueprint, if it has one.
    pub(crate) thread_blueprint: Option<&'a str>,
    /// The thread's picture handles and which one is the latest.
    pub(crate) handles: &'a HandleTable,
    /// Size and note of each picture, by handle. A picture missing here counts as a
    /// square at the size it is sent at, with a plain note.
    pub(crate) pictures: &'a HashMap<String, PictureInfo>,
    /// "Keep untouched areas" is on for the thread.
    pub(crate) keep_untouched: bool,
    /// The model thinks before it answers.
    pub(crate) thinking: bool,
    /// The tools the model may call (#405's schemas), in the order to list them.
    pub(crate) tools: Vec<ToolSchema>,
}

/// The answer's `max_length`: [`ANSWER_TOKENS`], or [`ANSWER_TOKENS_THINKING`] when
/// `thinking`.
pub(crate) fn answer_tokens(thinking: bool) -> u32 {
    if thinking {
        ANSWER_TOKENS_THINKING
    } else {
        ANSWER_TOKENS
    }
}

/// How a call with `thinking` on or off samples, with its [`answer_tokens`].
pub(crate) fn sampling(thinking: bool) -> ChatSampling {
    ChatSampling {
        thinking,
        max_length: answer_tokens(thinking),
    }
}

/// The most estimated tokens the prompt may take with `thinking` on or off: the context,
/// less the answer and [`ESTIMATE_MARGIN`].
pub(crate) fn prompt_budget(thinking: bool) -> u32 {
    CONTEXT_TOKENS - answer_tokens(thinking) - ESTIMATE_MARGIN
}

/// The estimated tokens of `conversation` as sent with `thinking`: its rendered text at
/// [`CHARS_PER_TOKEN`], plus each picture at the size it is sent at, sized from `pictures`.
pub(crate) fn estimate_tokens(
    conversation: &Conversation,
    thinking: bool,
    pictures: &HashMap<String, PictureInfo>,
) -> u32 {
    let text = text_tokens(render(conversation, thinking).chars().count());
    let images: u32 = conversation
        .pictures()
        .iter()
        .map(|p| picture_tokens(pictures.get(&p.handle), p.max_side))
        .sum();
    text + images
}

/// The conversation for one agent call: our system text for `input`, its tools, and as
/// much of its branch as fits the token budget (see the module docs).
pub(crate) fn build_conversation(mut input: ContextInput<'_>) -> Conversation {
    let mut turns = std::mem::take(&mut input.turns);
    cut_long_texts(&mut turns);
    let tools = std::mem::take(&mut input.tools);
    let tool_names: HashSet<&str> = tools.iter().map(|t| t.name.as_str()).collect();

    // The system turn's cost, counted with the "left out" line so it holds either way.
    let fixed = {
        let probe = Conversation {
            system: system_text(&input, &tool_names, true),
            tools: tools.clone(),
            turns: Vec::new(),
        };
        text_tokens(render(&probe, input.thinking).chars().count())
    };
    let budget = prompt_budget(input.thinking).saturating_sub(fixed);

    let fit = fit_turns(&turns, input.handles.latest(), input.pictures, budget);
    let left_out = fit.keep.iter().any(|kept| !kept);
    let turns = turns
        .into_iter()
        .enumerate()
        .filter(|(i, _)| fit.keep[*i])
        .map(|(i, turn)| apply_plan(i, turn, &fit.plan, input.pictures))
        .collect();
    let system = system_text(&input, &tool_names, left_out);
    Conversation {
        system,
        tools,
        turns,
    }
}

// ---------------------------------------------------------------------------------------
// Budget
// ---------------------------------------------------------------------------------------

/// How one picture marker goes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// As a picture, its longest side at most this many pixels.
    Picture(u32),
    /// As its text note.
    Note,
}

/// One picture marker: turn `.0`, part `.1`.
type Marker = (usize, usize);

/// Which turns stay and how each kept picture goes in.
struct Fit {
    /// One flag per turn: true when it stays.
    keep: Vec<bool>,
    /// How each picture marker of the kept turns goes in.
    plan: HashMap<Marker, Shown>,
}

/// Choose the turns and picture sizes that fit `budget` estimated tokens (the module docs
/// give the order of the steps). `latest` is the current picture's handle.
fn fit_turns(
    turns: &[Turn],
    latest: Option<&str>,
    pictures: &HashMap<String, PictureInfo>,
    budget: u32,
) -> Fit {
    let mut keep = vec![true; turns.len()];
    let mut droppable = droppable_units(turns).into_iter();
    loop {
        let (mut plan, current) = plan_pictures(turns, &keep, latest);
        let mut cost = turns_cost(turns, &keep, &plan, pictures);
        if cost <= budget {
            return Fit { keep, plan };
        }
        // 1. Older pictures drop to their note, oldest first.
        let mut older: Vec<Marker> = plan
            .iter()
            .filter(|(marker, shown)| Some(**marker) != current && **shown != Shown::Note)
            .map(|(marker, _)| *marker)
            .collect();
        older.sort_unstable();
        for marker in older {
            plan.insert(marker, Shown::Note);
            cost = turns_cost(turns, &keep, &plan, pictures);
            if cost <= budget {
                return Fit { keep, plan };
            }
        }
        // 2. The oldest turns go.
        if let Some(unit) = droppable.next() {
            for i in unit {
                keep[i] = false;
            }
            continue;
        }
        // 3. The current picture shrinks, then drops to its note.
        if let Some(current) = current {
            for shown in [Shown::Picture(OLDER_PICTURE_SIDE), Shown::Note] {
                plan.insert(current, shown);
                if turns_cost(turns, &keep, &plan, pictures) <= budget {
                    break;
                }
            }
        }
        return Fit { keep, plan };
    }
}

/// The groups of turns that may be left out, in the order they go: turns before the first
/// user message, the replies to the first user message, then each later user message with
/// its replies. The first user message and the last exchange (the latest user message and
/// everything after it) are never in one.
fn droppable_units(turns: &[Turn]) -> Vec<Vec<usize>> {
    let starts: Vec<usize> = turns
        .iter()
        .enumerate()
        .filter(|(_, turn)| matches!(turn, Turn::User(_)))
        .map(|(i, _)| i)
        .collect();
    let Some(&first) = starts.first() else {
        return Vec::new();
    };
    let last = *starts.last().unwrap_or(&first);
    let mut units = Vec::new();
    if first > 0 {
        units.push((0..first).collect());
    }
    if first != last {
        let end = starts[1];
        if end > first + 1 {
            units.push((first + 1..end).collect());
        }
        for pair in starts[1..].windows(2) {
            units.push((pair[0]..pair[1]).collect());
        }
    }
    units
}

/// How each picture of the kept turns goes in before any budget step, and which marker is
/// the current picture: the newest marker of `latest`, else the newest marker. The current
/// picture is shown at [`CURRENT_PICTURE_SIDE`], up to [`OLDER_PICTURES_MAX`] other
/// pictures (newest first) at [`OLDER_PICTURE_SIDE`], and a picture shown again later, or
/// past that count, as its note.
fn plan_pictures(
    turns: &[Turn],
    keep: &[bool],
    latest: Option<&str>,
) -> (HashMap<Marker, Shown>, Option<Marker>) {
    let markers: Vec<(Marker, &str)> = turns
        .iter()
        .enumerate()
        .filter(|(i, _)| keep[*i])
        .filter_map(|(i, turn)| match turn {
            Turn::User(parts) => Some((i, parts)),
            _ => None,
        })
        .flat_map(|(i, parts)| {
            parts
                .iter()
                .enumerate()
                .filter_map(move |(j, part)| match part {
                    UserPart::Picture(picture) => Some(((i, j), picture.handle.trim())),
                    UserPart::Text(_) => None,
                })
        })
        .collect();
    let current = markers
        .iter()
        .rposition(|(_, handle)| Some(*handle) == latest.map(str::trim))
        .or(markers.len().checked_sub(1));

    let mut plan = HashMap::new();
    let mut seen = HashSet::new();
    let mut older = 0;
    for (index, (marker, handle)) in markers.iter().enumerate().rev() {
        let shown = if Some(index) == current {
            Shown::Picture(CURRENT_PICTURE_SIDE)
        } else if seen.contains(handle) || current.is_some_and(|c| markers[c].1 == *handle) {
            Shown::Note
        } else if older < OLDER_PICTURES_MAX {
            older += 1;
            Shown::Picture(OLDER_PICTURE_SIDE)
        } else {
            Shown::Note
        };
        seen.insert(*handle);
        plan.insert(*marker, shown);
    }
    (plan, current.map(|c| markers[c].0))
}

/// The estimated tokens of the kept `turns`, with pictures as `plan` says.
fn turns_cost(
    turns: &[Turn],
    keep: &[bool],
    plan: &HashMap<Marker, Shown>,
    pictures: &HashMap<String, PictureInfo>,
) -> u32 {
    // As in the renderer, only answers after the latest user message keep their reasoning.
    // That message is never left out, so its index holds for the kept turns too.
    let last_query = turns.iter().rposition(|turn| matches!(turn, Turn::User(_)));
    turns
        .iter()
        .enumerate()
        .filter(|(i, _)| keep[*i])
        .map(|(i, turn)| {
            let reasoning_shown = last_query.is_none_or(|query| i > query);
            turn_cost(i, turn, plan, pictures, reasoning_shown)
        })
        .sum()
}

/// The estimated tokens of turn `index`, with its pictures as `plan` says. An answer's
/// reasoning counts only when `reasoning_shown`: the renderer leaves it out of answers
/// before the latest user message.
fn turn_cost(
    index: usize,
    turn: &Turn,
    plan: &HashMap<Marker, Shown>,
    pictures: &HashMap<String, PictureInfo>,
    reasoning_shown: bool,
) -> u32 {
    let (chars, images) = match turn {
        Turn::User(parts) => {
            let mut chars = 0;
            let mut images = 0;
            for (j, part) in parts.iter().enumerate() {
                match part {
                    UserPart::Text(text) => chars += text.chars().count(),
                    UserPart::Picture(picture) => match plan.get(&(index, j)) {
                        Some(Shown::Note) => {
                            chars += note_text(&picture.handle, pictures).chars().count();
                        }
                        Some(Shown::Picture(side)) => {
                            chars += VISION_BLOCK.len();
                            images += picture_tokens(pictures.get(&picture.handle), Some(*side));
                        }
                        None => {
                            chars += VISION_BLOCK.len();
                            images +=
                                picture_tokens(pictures.get(&picture.handle), picture.max_side);
                        }
                    },
                }
            }
            (chars, images)
        }
        Turn::Assistant(answer) => {
            let content = if answer.echo.trim().is_empty() {
                answer.text.chars().count()
                    + answer
                        .call
                        .as_ref()
                        .map_or(0, |call| call.to_template_text().chars().count())
            } else {
                answer.echo.chars().count()
            };
            let reasoning = answer
                .reasoning
                .as_deref()
                .filter(|_| reasoning_shown)
                .map_or(0, |r| r.chars().count());
            (content + reasoning, 0)
        }
        Turn::ToolResponse(result) => (result.to_string().chars().count(), 0),
    };
    TURN_OVERHEAD_TOKENS + text_tokens(chars) + images
}

/// Estimated tokens of `chars` characters of text.
fn text_tokens(chars: usize) -> u32 {
    u32::try_from(chars)
        .unwrap_or(u32::MAX)
        .div_ceil(CHARS_PER_TOKEN)
}

/// Estimated tokens of a picture of `info`'s size, scaled down (never up) so its longest
/// side is at most `max_side`. An unknown size counts as a square of `max_side` (or of
/// [`CURRENT_PICTURE_SIDE`] when that is `None` too).
fn picture_tokens(info: Option<&PictureInfo>, max_side: Option<u32>) -> u32 {
    let (width, height) = match info {
        Some(info) if info.width > 0 && info.height > 0 => (info.width, info.height),
        _ => {
            let side = max_side.unwrap_or(CURRENT_PICTURE_SIDE);
            (side, side)
        }
    };
    let (width, height) = match max_side {
        Some(side) if width.max(height) > side => {
            let long = u64::from(width.max(height));
            let scale = |n: u32| u32::try_from(u64::from(n) * u64::from(side) / long).unwrap_or(1);
            (scale(width).max(1), scale(height).max(1))
        }
        _ => (width, height),
    };
    width.div_ceil(PIXELS_PER_TOKEN_SIDE) * height.div_ceil(PIXELS_PER_TOKEN_SIDE)
}

/// What stands in for picture `handle` when it is left out: its note in brackets, on its
/// own line.
fn note_text(handle: &str, pictures: &HashMap<String, PictureInfo>) -> String {
    let note = pictures
        .get(handle)
        .map(|info| info.note.trim())
        .filter(|note| !note.is_empty())
        .unwrap_or("an earlier picture");
    format!("\n[Picture {handle}, not shown to save room: {note}]\n")
}

/// Cut every user text longer than [`TEXT_PART_MAX_CHARS`].
fn cut_long_texts(turns: &mut [Turn]) {
    for turn in turns {
        if let Turn::User(parts) = turn {
            for part in parts {
                if let UserPart::Text(text) = part {
                    if text.chars().count() > TEXT_PART_MAX_CHARS {
                        let kept: String = text.chars().take(TEXT_PART_MAX_CHARS).collect();
                        *text = format!("{kept}… [the rest is cut to save room]");
                    }
                }
            }
        }
    }
}

/// Turn `index` with its pictures as `plan` says: each shown picture gets its size, each
/// left-out one becomes its note.
fn apply_plan(
    index: usize,
    turn: Turn,
    plan: &HashMap<Marker, Shown>,
    pictures: &HashMap<String, PictureInfo>,
) -> Turn {
    let Turn::User(parts) = turn else {
        return turn;
    };
    let parts = parts
        .into_iter()
        .enumerate()
        .map(|(j, part)| match (part, plan.get(&(index, j))) {
            (UserPart::Picture(picture), Some(Shown::Note)) => {
                UserPart::Text(note_text(&picture.handle, pictures))
            }
            (UserPart::Picture(picture), Some(Shown::Picture(side))) => {
                UserPart::Picture(PicturePart {
                    max_side: Some(*side),
                    ..picture
                })
            }
            (part, _) => part,
        })
        .collect();
    Turn::User(parts)
}

// ---------------------------------------------------------------------------------------
// System text
// ---------------------------------------------------------------------------------------

/// Where the user changes the chat's Blueprint (#494), for the system text: the model can't
/// change it itself.
const PICKER_LINE: &str = "The user picks this chat's Blueprint with the Blueprint button next \
to Thinking, under the message box; you can't change it.";

/// Our part of the system turn for `input`: role, context, rules and prompt guidance.
/// `tools` are the names of the tools the model may call; `left_out` says old turns were
/// left out.
fn system_text(input: &ContextInput<'_>, tools: &HashSet<&str>, left_out: bool) -> String {
    let installed: Vec<&Blueprint> = input
        .blueprints
        .iter()
        .filter(|bp| bp.category == MediaCategory::Image && is_installed(bp))
        .collect();
    let thread = input
        .thread_blueprint
        .and_then(|id| installed.iter().copied().find(|bp| bp.id == id));

    let mut out = format!("{ROLE}\n\nContext:\n");
    match (input.thread_blueprint, thread) {
        (_, Some(bp)) => out.push_str(&format!("- This chat makes pictures with {}.\n", bp.name)),
        (Some(_), None) => out.push_str(&format!(
            "- This chat's Blueprint is not installed any more. {PICKER_LINE}\n"
        )),
        (None, None) => out.push_str(&format!(
            "- This chat has no Blueprint chosen yet. {PICKER_LINE}\n"
        )),
    }
    out.push_str(&blueprint_lines(&installed, thread));
    out.push_str(if input.keep_untouched {
        "- Keep untouched areas is on: after each edit, the app puts back the parts of the \
picture the edit should not have changed.\n"
    } else {
        "- Keep untouched areas is off: an edit may change any part of the picture.\n"
    });
    out.push_str(&handle_lines(input.handles, input.pictures, tools));
    if left_out {
        out.push_str(LEFT_OUT_LINE);
        out.push('\n');
    }

    out.push_str("\nRules:\n");
    for rule in rules(tools) {
        out.push_str("- ");
        out.push_str(&rule);
        out.push('\n');
    }

    out.push_str("\nWriting prompts:\n");
    out.push_str(&format!(
        "- A picture prompt can cover: {}.\n",
        prompt_checklist()
    ));
    out.push_str(&family_lines(&blueprints_in_use(&installed, thread, tools)));
    out.trim_end().to_string()
}

/// The installed Blueprints, at most [`BLUEPRINT_LIST_MAX`]: the thread's first, then the
/// ones that can Edit, then the rest, each in the order given.
fn listed_blueprints<'a>(
    installed: &[&'a Blueprint],
    thread: Option<&'a Blueprint>,
) -> (Vec<&'a Blueprint>, usize) {
    let is_thread = |bp: &Blueprint| thread.is_some_and(|t| t.id == bp.id);
    let can_edit = |bp: &Blueprint| edit_supported(&bp.arch, &bp.flow_type);
    let mut ordered: Vec<&Blueprint> = thread.into_iter().collect();
    ordered.extend(
        installed
            .iter()
            .copied()
            .filter(|bp| !is_thread(bp) && can_edit(bp)),
    );
    ordered.extend(
        installed
            .iter()
            .copied()
            .filter(|bp| !is_thread(bp) && !can_edit(bp)),
    );
    let more = ordered.len().saturating_sub(BLUEPRINT_LIST_MAX);
    ordered.truncate(BLUEPRINT_LIST_MAX);
    (ordered, more)
}

/// The "Installed Blueprints" lines of the context.
fn blueprint_lines(installed: &[&Blueprint], thread: Option<&Blueprint>) -> String {
    if installed.is_empty() {
        return "- No image Blueprints are installed.\n".into();
    }
    let (listed, more) = listed_blueprints(installed, thread);
    let mut out = String::from("- Installed Blueprints:\n");
    for bp in listed {
        let mut tags = Vec::new();
        if thread.is_some_and(|t| t.id == bp.id) {
            tags.push("this chat's Blueprint");
        }
        if edit_supported(&bp.arch, &bp.flow_type) {
            tags.push("can edit");
        }
        if tags.is_empty() {
            out.push_str(&format!("  - {}\n", bp.name));
        } else {
            out.push_str(&format!("  - {} ({})\n", bp.name, tags.join(", ")));
        }
    }
    if more > 0 {
        out.push_str(&format!("  - and {more} more\n"));
    }
    out
}

/// The "Pictures" lines of the context: each handle (at most [`HANDLE_LIST_MAX`], newest,
/// with the latest always in), its note, and the tools of `tools` that accept it.
fn handle_lines(
    handles: &HandleTable,
    pictures: &HashMap<String, PictureInfo>,
    tools: &HashSet<&str>,
) -> String {
    let all: Vec<&PictureHandle> = handles.iter().collect();
    if all.is_empty() {
        return "- There are no pictures yet.\n".into();
    }
    let latest = handles.latest();
    let start = all.len().saturating_sub(HANDLE_LIST_MAX);
    let mut listed: Vec<&PictureHandle> = all[start..].to_vec();
    if let Some(entry) = all[..start]
        .iter()
        .find(|entry| Some(entry.handle.as_str()) == latest)
    {
        listed.remove(0);
        listed.insert(0, entry);
    }
    let mut out = String::from("- Pictures:\n");
    for entry in &listed {
        let note = pictures
            .get(&entry.handle)
            .map(|info| info.note.trim())
            .filter(|note| !note.is_empty())
            .unwrap_or("a picture in this chat");
        let accepted: Vec<&str> = entry
            .tools
            .iter()
            .map(|tool| tool.name())
            .filter(|name| tools.contains(name))
            .collect();
        let accepted = if accepted.is_empty() {
            "none".to_string()
        } else {
            accepted.join(", ")
        };
        let latest_note = if Some(entry.handle.as_str()) == latest {
            " This is the latest picture."
        } else {
            ""
        };
        out.push_str(&format!(
            "  - {}: {note}.{latest_note} Tools: {accepted}.\n",
            entry.handle
        ));
    }
    let unlisted = all.len() - listed.len();
    if unlisted > 0 {
        out.push_str(&format!("  - {unlisted} older pictures are not listed.\n"));
    }
    out
}

/// The rule for a model a tool needs that isn't installed (#476): the chat shows an Install
/// card for it, so the reply is one short, plain line that points there, never at the
/// Models library, and never offers to install anything.
const MISSING_MODEL_RULE: &str = "You can't install, download or remove anything, or change \
settings. When a tool says a model isn't installed, the chat shows the user an Install card for \
it: say in one short sentence that it needs a model first and they can install it below, then \
ask again. Never send them anywhere else for it, and never offer to install it yourself.";

/// The rules, naming only tools the model has (`tools`). The raw-mode gate test added the
/// single-instruction, line-before-a-call, img_N, safety and brace rules.
fn rules(tools: &HashSet<&str>) -> Vec<String> {
    let has = |name: &str| tools.contains(name);
    let mut rules = Vec::new();
    let mut which = Vec::new();
    if has("edit_image") {
        which.push("Use edit_image to change an existing picture.");
    }
    if has("inpaint") {
        which.push("Use inpaint when the user names an area to change.");
    }
    if has("generate_image") {
        which.push(
            "Use generate_image only when there is no picture yet, or the user asks for a new one.",
        );
    }
    if !which.is_empty() {
        rules.push(which.join(" "));
    }
    if has("edit_image") {
        rules.push(
            "Put every change for one picture into a single edit_image instruction. You make \
one call per reply, and a second edit could not see the first one's result."
                .into(),
        );
    }
    rules.extend(shape_rules(tools));
    rules.extend(size_rules(tools));
    rules.extend(
        [
            "If you write a line before a tool call, describe only what this call does. Don't \
promise later steps.",
            "Never claim a result you didn't get.",
            "A tool result gives the size of the pictures it made. Describe a picture's size and \
shape only from that size, never from what you asked for.",
            MISSING_MODEL_RULE,
            "Never mention img_N names to the user. Say what the picture shows instead.",
            "If a tool says a picture was blocked by a safety check, tell the user plainly and \
stop. Never reword a prompt after a safety block.",
            "Don't use { or } in prompts.",
            "Ask a short question only when the request is truly unclear.",
        ]
        .map(String::from),
    );
    rules
}

/// The rules about picture shapes (#450), naming only tools the model has (`tools`):
/// `generate_image`'s aspect ratios, with a default when none is asked for, and that the
/// tools that change a picture keep its shape, so a new shape is a new picture.
fn shape_rules(tools: &HashSet<&str>) -> Vec<String> {
    let has = |name: &str| tools.contains(name);
    let mut rules = Vec::new();
    if has("generate_image") {
        let ratios: Vec<String> = ASPECTS.iter().map(ToString::to_string).collect();
        rules.push(format!(
            "generate_image makes any of these aspect ratios: {}. When the user asks for a \
shape, such as 16:9, widescreen, portrait or a phone wallpaper, pass the nearest one as aspect. \
When they ask for none, leave aspect out.",
            ratios.join(", ")
        ));
    }
    let keep_shape: Vec<&str> = ["edit_image", "inpaint", "upscale"]
        .into_iter()
        .filter(|name| has(name))
        .collect();
    if let Some((last, rest)) = keep_shape.split_last() {
        let named = if rest.is_empty() {
            (*last).to_string()
        } else {
            format!("{} and {last}", rest.join(", "))
        };
        let verb = if rest.is_empty() { "keeps" } else { "keep" };
        let mut rule = format!("{named} {verb} a picture's shape.");
        if has("generate_image") {
            rule.push_str(
                " To give an existing picture a new shape, call generate_image with a prompt \
that describes the picture and the new aspect, and tell the user in one plain sentence that it is \
a new picture in that shape.",
            );
        }
        rules.push(rule);
    }
    rules
}

/// The rules about picture sizes (#463), naming only tools the model has (`tools`):
/// `generate_image` makes the Blueprint's usual size unless it is given a `size`, a very
/// large one is the user's choice of native or upscaled (#468), and a bigger existing
/// picture comes from `upscale`, or a larger new one when no upscaler is installed.
fn size_rules(tools: &HashSet<&str>) -> Vec<String> {
    let has = |name: &str| tools.contains(name);
    let mut rules = Vec::new();
    if has("generate_image") {
        rules.push(
            "generate_image makes the Blueprint's usual size unless you pass size. When the user \
asks for a resolution, pass it as size: pixels such as 1920x1080, a named size such as 1080p or \
4K, a long side such as 2048, or largest for higher resolution, larger or max. When they ask for \
none, leave size out. A size bigger than the Blueprint makes is made at its largest."
                .to_string(),
        );
        rules.push(
            "A very large size, such as 4K, is the user's choice: made natively it is slow. When \
generate_image says so, ask the user its one short question and make nothing yet. When the user \
already said how, skip the question: for native 4K or 4K without upscaling, pass native true; for \
2K then upscaled to 4K, pass size 4K and upscale true: size is always the finished size."
                .to_string(),
        );
    }
    if has("upscale") {
        let mut rule = "To make an existing picture bigger or higher resolution, use upscale. If \
no upscaler is installed, the chat shows the user an Install card for one."
            .to_string();
        if has("generate_image") {
            rule.push_str(
                " Offer too to make the picture again at a larger size with generate_image and \
size, and say that makes a new picture.",
            );
        }
        rules.push(rule);
    }
    rules
}

/// The Blueprints whose prompt families the guidance covers: the thread's, and the ones
/// that can Edit when the model has `edit_image`. With no thread Blueprint, every
/// installed one, since any of them may make the next picture.
fn blueprints_in_use<'a>(
    installed: &[&'a Blueprint],
    thread: Option<&'a Blueprint>,
    tools: &HashSet<&str>,
) -> Vec<&'a Blueprint> {
    let Some(thread) = thread else {
        return installed.to_vec();
    };
    let mut in_use = vec![thread];
    if tools.contains("edit_image") {
        in_use.extend(
            installed
                .iter()
                .copied()
                .filter(|bp| bp.id != thread.id && edit_supported(&bp.arch, &bp.flow_type)),
        );
    }
    in_use
}

/// One guidance line per prompt family of `in_use`, in first-seen order, naming the
/// Blueprints it is for (at most [`FAMILY_NAMES_MAX`]).
fn family_lines(in_use: &[&Blueprint]) -> String {
    let mut families: Vec<(PromptTarget, Vec<&str>)> = Vec::new();
    for bp in in_use {
        let target = PromptTarget::Auto.resolve(Some(&bp.arch));
        match families.iter_mut().find(|(t, _)| *t == target) {
            Some((_, names)) => names.push(&bp.name),
            None => families.push((target, vec![&bp.name])),
        }
    }
    let mut out = String::new();
    for (target, names) in families {
        let Some(guidance) = family_guidance(target) else {
            continue;
        };
        let mut who = names
            .iter()
            .take(FAMILY_NAMES_MAX)
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        if names.len() > FAMILY_NAMES_MAX {
            who.push_str(&format!(" and {} more", names.len() - FAMILY_NAMES_MAX));
        }
        out.push_str(&format!("- For {who}: {guidance}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::conversation::{AssistantTurn, ToolCall};
    use super::super::handles::PictureRef;
    use super::*;
    use crate::chat::choice::test_blueprint;
    use std::path::PathBuf;

    /// A fake schema: the builder must pass on whatever it is given.
    fn tool(name: &str) -> ToolSchema {
        ToolSchema::new(
            name,
            "A tool for the tests.",
            r#"{"type":"object","properties":{"image":{"type":"string"}},"required":["image"]}"#,
        )
        .unwrap()
    }

    /// The five v1 tools, as fakes.
    fn v1_tools() -> Vec<ToolSchema> {
        [
            "generate_image",
            "edit_image",
            "inpaint",
            "remove_background",
            "upscale",
        ]
        .map(tool)
        .to_vec()
    }

    fn user_text(text: &str) -> Turn {
        Turn::User(vec![UserPart::Text(text.into())])
    }

    fn user_picture(handle: &str, text: &str) -> Turn {
        Turn::User(vec![
            UserPart::Picture(handle.into()),
            UserPart::Text(text.into()),
        ])
    }

    fn assistant(text: &str) -> Turn {
        Turn::Assistant(AssistantTurn {
            text: text.into(),
            ..AssistantTurn::default()
        })
    }

    /// A ContextInput over `turns` with no Blueprints, pictures or handles.
    fn input<'a>(
        turns: Vec<Turn>,
        blueprints: &'a [Blueprint],
        handles: &'a HandleTable,
        pictures: &'a HashMap<String, PictureInfo>,
    ) -> ContextInput<'a> {
        ContextInput {
            turns,
            blueprints,
            thread_blueprint: None,
            handles,
            pictures,
            keep_untouched: true,
            thinking: false,
            tools: v1_tools(),
        }
    }

    fn full_hd(note: &str) -> PictureInfo {
        PictureInfo {
            width: 1920,
            height: 1080,
            note: note.into(),
        }
    }

    /// The sizes the conversation sends its pictures at, in marker order.
    fn sizes(conversation: &Conversation) -> Vec<(String, Option<u32>)> {
        conversation
            .pictures()
            .iter()
            .map(|p| (p.handle.clone(), p.max_side))
            .collect()
    }

    fn text_of(turn: &Turn) -> String {
        match turn {
            Turn::User(parts) => parts
                .iter()
                .map(|part| match part {
                    UserPart::Text(text) => text.clone(),
                    UserPart::Picture(p) => format!("<{}>", p.handle),
                })
                .collect(),
            Turn::Assistant(answer) => answer.text.clone(),
            Turn::ToolResponse(value) => value.to_string(),
        }
    }

    #[test]
    fn the_answer_length_follows_thinking() {
        assert_eq!(answer_tokens(false), 1024);
        assert_eq!(answer_tokens(true), 4096);
        assert_eq!(sampling(true).max_length, 4096);
        assert!(sampling(true).thinking);
        assert_eq!(sampling(false).max_length, 1024);
        assert_eq!(prompt_budget(false), 32_768 - 1024 - ESTIMATE_MARGIN);
    }

    #[test]
    fn a_picture_costs_one_token_per_32_pixel_square() {
        let hd = full_hd("");
        // About 2,000 tokens at full size, as the spec estimates.
        assert_eq!(picture_tokens(Some(&hd), None), 60 * 34);
        // 1024×576 at the current size, 512×288 when older.
        assert_eq!(picture_tokens(Some(&hd), Some(1024)), 32 * 18);
        assert_eq!(picture_tokens(Some(&hd), Some(512)), 16 * 9);
        // Never scaled up; an unknown size counts as a square of the side.
        let small = PictureInfo {
            width: 300,
            height: 200,
            note: String::new(),
        };
        assert_eq!(picture_tokens(Some(&small), Some(1024)), 10 * 7);
        assert_eq!(picture_tokens(None, Some(512)), 16 * 16);
    }

    /// A 50-turn thread: a user message and a reply each step, with a picture every few
    /// steps and a long message, far more than the context holds.
    fn fifty_turns() -> (Vec<Turn>, HandleTable, HashMap<String, PictureInfo>) {
        let mut handles = HandleTable::new();
        let mut pictures = HashMap::new();
        let mut turns = Vec::new();
        let filler = "a long paragraph about the picture ".repeat(100);
        for step in 0..25 {
            let text = format!("message {step}: {filler}");
            if step % 3 == 0 {
                let handle = handles
                    .add(PictureRef::Gallery(format!("g-{step}")))
                    .to_string();
                pictures.insert(handle.clone(), full_hd(&format!("picture {step}")));
                turns.push(user_picture(&handle, &text));
            } else {
                turns.push(user_text(&text));
            }
            turns.push(Turn::Assistant(AssistantTurn {
                text: format!("reply {step}: {filler}"),
                call: Some(ToolCall {
                    name: "edit_image".into(),
                    arguments: vec![("image".into(), "img_1".into())],
                }),
                ..AssistantTurn::default()
            }));
        }
        assert_eq!(turns.len(), 50);
        (turns, handles, pictures)
    }

    #[test]
    fn a_fifty_turn_thread_with_pictures_fits_and_keeps_the_first_and_newest_messages() {
        let (turns, handles, pictures) = fifty_turns();
        let blueprints = [test_blueprint("flux2-klein-4b", "flux2", "txt2img")];
        for thinking in [false, true] {
            let mut context = input(turns.clone(), &blueprints, &handles, &pictures);
            context.thread_blueprint = Some("flux2-klein-4b");
            context.thinking = thinking;
            let conversation = build_conversation(context);

            let estimate = estimate_tokens(&conversation, thinking, &pictures);
            assert!(
                estimate + answer_tokens(thinking) <= CONTEXT_TOKENS,
                "{estimate} tokens with thinking {thinking}"
            );
            assert!(estimate <= prompt_budget(thinking), "{estimate}");

            // Old turns went, and the system text says so.
            assert!(conversation.turns.len() < 50);
            assert!(conversation.system.contains(LEFT_OUT_LINE));
            // The first user message and the newest exchange stay, in order.
            let first = text_of(&conversation.turns[0]);
            assert!(first.contains("message 0:"), "{first}");
            let n = conversation.turns.len();
            assert!(text_of(&conversation.turns[n - 2]).contains("message 24:"));
            assert!(text_of(&conversation.turns[n - 1]).contains("reply 24:"));
            // The current picture is the latest one, at the reduced size.
            let sent = sizes(&conversation);
            assert!(sent.len() <= 1 + OLDER_PICTURES_MAX, "{sent:?}");
            assert!(sent.contains(&("img_9".into(), Some(CURRENT_PICTURE_SIDE))));
        }
    }

    #[test]
    fn a_short_thread_is_kept_whole() {
        let (turns, handles, pictures) = fifty_turns();
        let short = turns[..6].to_vec();
        let conversation = build_conversation(input(short, &[], &handles, &pictures));
        assert_eq!(conversation.turns.len(), 6);
        assert!(!conversation.system.contains(LEFT_OUT_LINE));
    }

    #[test]
    fn the_current_picture_is_reduced_and_older_ones_shrink_then_drop_to_their_note() {
        let mut handles = HandleTable::new();
        let mut pictures = HashMap::new();
        let mut turns = Vec::new();
        for n in 1..=7 {
            let handle = handles
                .add(PictureRef::Gallery(format!("g-{n}")))
                .to_string();
            pictures.insert(handle.clone(), full_hd(&format!("picture number {n}")));
            turns.push(user_picture(&handle, "look"));
            turns.push(assistant("ok"));
        }
        // img_3 is shown again at the end, and is the latest.
        handles.set_latest("img_3");
        turns.push(user_picture("img_3", "back to this one"));

        let conversation = build_conversation(input(turns, &[], &handles, &pictures));
        let small = Some(OLDER_PICTURE_SIDE);
        assert_eq!(
            sizes(&conversation),
            [
                ("img_4".to_string(), small),
                ("img_5".into(), small),
                ("img_6".into(), small),
                ("img_7".into(), small),
                ("img_3".into(), Some(CURRENT_PICTURE_SIDE)),
            ]
        );
        // The rest went in as their notes: the oldest, and img_3's first showing.
        let first = text_of(&conversation.turns[0]);
        assert!(
            first.contains("[Picture img_1, not shown to save room: picture number 1]"),
            "{first}"
        );
        assert!(text_of(&conversation.turns[4]).contains("[Picture img_3,"));
    }

    #[test]
    fn old_reasoning_is_not_counted_since_the_renderer_leaves_it_out() {
        let handles = HandleTable::new();
        let pictures = HashMap::new();
        // Ten old answers with ~3,500 tokens of reasoning each: ~35k tokens if counted,
        // though the renderer writes none of it.
        let mut turns = Vec::new();
        for step in 0..10 {
            turns.push(user_text(&format!("message {step}")));
            turns.push(Turn::Assistant(AssistantTurn {
                text: format!("reply {step}"),
                reasoning: Some("thinking hard ".repeat(1000)),
                ..AssistantTurn::default()
            }));
        }
        turns.push(user_text("latest"));
        let mut context = input(turns, &[], &handles, &pictures);
        context.thinking = true;
        let conversation = build_conversation(context);
        assert_eq!(conversation.turns.len(), 21);
        assert!(!conversation.system.contains(LEFT_OUT_LINE));
        assert!(estimate_tokens(&conversation, true, &pictures) <= prompt_budget(true));
    }

    #[test]
    fn a_huge_message_is_cut() {
        let handles = HandleTable::new();
        let pictures = HashMap::new();
        let huge = "word ".repeat(10_000);
        let conversation =
            build_conversation(input(vec![user_text(&huge)], &[], &handles, &pictures));
        let text = text_of(&conversation.turns[0]);
        assert!(text.chars().count() < TEXT_PART_MAX_CHARS + 100);
        assert!(text.ends_with("[the rest is cut to save room]"));
    }

    #[test]
    fn only_the_families_in_use_get_guidance() {
        let blueprints = [
            test_blueprint("z-image-turbo", "z-image", "txt2img"),
            test_blueprint("sdxl-base", "sdxl", "txt2img"),
            test_blueprint("flux2-klein-4b", "flux2", "txt2img"),
            test_blueprint("ideogram-4", "ideogram4", "txt2img"),
        ];
        let handles = HandleTable::new();
        let pictures = HashMap::new();
        let mut context = input(Vec::new(), &blueprints, &handles, &pictures);
        context.thread_blueprint = Some("z-image-turbo");

        // The thread's family, and the Edit-capable one edit_image may switch to.
        let system = build_conversation(context.clone()).system;
        let guidance = system.split("Writing prompts:").nth(1).unwrap();
        assert!(guidance.contains("- For z-image-turbo: Optimize for Z-Image"));
        assert!(guidance.contains("- For flux2-klein-4b: Optimize for Flux"));
        assert!(!guidance.contains("Stable Diffusion"), "{guidance}");
        assert!(!guidance.contains("Ideogram"), "{guidance}");
        assert!(guidance.contains("A picture prompt can cover: medium, subject"));

        // Without edit_image, only the thread's family.
        context.tools = vec![tool("generate_image")];
        let system = build_conversation(context).system;
        assert!(system.contains("Optimize for Z-Image"));
        assert!(!system.contains("Optimize for Flux"), "{system}");
    }

    #[test]
    fn the_blueprint_list_is_capped_with_the_threads_and_edit_capable_ones_first() {
        let mut blueprints: Vec<Blueprint> = (0..20)
            .map(|i| test_blueprint(&format!("sdxl-{i:02}"), "sdxl", "txt2img"))
            .collect();
        blueprints[10] = test_blueprint("flux2-a", "flux2", "txt2img");
        blueprints[18] = test_blueprint("qwen-edit", "qwen-image", "edit");
        // Not installed: never listed.
        blueprints[3].model_count = 2;
        blueprints[3].models_ready = 1;
        let handles = HandleTable::new();
        let pictures = HashMap::new();
        let mut context = input(Vec::new(), &blueprints, &handles, &pictures);
        context.thread_blueprint = Some("sdxl-15");

        let system = build_conversation(context).system;
        let lines: Vec<&str> = system
            .lines()
            .skip_while(|line| *line != "- Installed Blueprints:")
            .skip(1)
            .take_while(|line| line.starts_with("  - "))
            .collect();
        assert_eq!(lines.len(), BLUEPRINT_LIST_MAX + 1, "{lines:#?}");
        assert_eq!(lines[0], "  - sdxl-15 (this chat's Blueprint)");
        assert_eq!(lines[1], "  - flux2-a (can edit)");
        assert_eq!(lines[2], "  - qwen-edit (can edit)");
        assert_eq!(lines[3], "  - sdxl-00");
        assert_eq!(lines[5], "  - sdxl-02");
        assert_eq!(lines[6], "  - sdxl-04");
        // 19 installed, 12 listed.
        assert_eq!(lines[BLUEPRINT_LIST_MAX], "  - and 7 more");
        assert!(system.contains("- This chat makes pictures with sdxl-15."));
    }

    #[test]
    fn a_chat_without_its_blueprint_points_the_user_at_the_model_picker() {
        let blueprints = [test_blueprint("flux2-klein-4b", "flux2", "txt2img")];
        let handles = HandleTable::new();
        let pictures = HashMap::new();
        let picker = "The user picks this chat's Blueprint with the Blueprint button next to \
                      Thinking, under the message box; you can't change it.";
        let mut context = input(Vec::new(), &blueprints, &handles, &pictures);
        let system = build_conversation(context.clone()).system;
        assert!(
            system.contains(&format!(
                "- This chat has no Blueprint chosen yet. {picker}\n"
            )),
            "{system}"
        );
        context.thread_blueprint = Some("gone");
        let system = build_conversation(context.clone()).system;
        assert!(
            system.contains(&format!(
                "- This chat's Blueprint is not installed any more. {picker}\n"
            )),
            "{system}"
        );
        context.thread_blueprint = Some("flux2-klein-4b");
        let system = build_conversation(context).system;
        assert!(!system.contains(picker), "{system}");
    }

    #[test]
    fn handles_appear_with_the_tools_that_accept_them() {
        let mut handles = HandleTable::new();
        handles.add(PictureRef::Gallery("g-1".into()));
        handles.add(PictureRef::ChatAsset(PathBuf::from("C:/chat/in.png")));
        let pictures = HashMap::from([
            ("img_1".to_string(), full_hd("a red fox in snow")),
            ("img_2".to_string(), full_hd("the photo the user sent")),
        ]);
        let system = build_conversation(input(Vec::new(), &[], &handles, &pictures)).system;
        assert!(system.contains(
            "  - img_1: a red fox in snow. Tools: edit_image, inpaint, remove_background, \
upscale.\n"
        ));
        assert!(system.contains(
            "  - img_2: the photo the user sent. This is the latest picture. Tools: \
edit_image, inpaint.\n"
        ));
    }

    #[test]
    fn an_uploaded_picture_is_not_offered_to_remove_background_or_upscale() {
        let mut handles = HandleTable::new();
        handles.add(PictureRef::ChatAsset(PathBuf::from("C:/chat/in.png")));
        let pictures = HashMap::new();
        let system = build_conversation(input(Vec::new(), &[], &handles, &pictures)).system;
        let line = system
            .lines()
            .find(|line| line.starts_with("  - img_1:"))
            .unwrap();
        assert!(line.contains("edit_image, inpaint"), "{line}");
        assert!(!line.contains("remove_background"), "{line}");
        assert!(!line.contains("upscale"), "{line}");
    }

    #[test]
    fn the_handle_list_is_capped_and_keeps_the_latest() {
        let mut handles = HandleTable::new();
        for n in 0..20 {
            handles.add(PictureRef::Gallery(format!("g-{n}")));
        }
        handles.set_latest("img_1");
        let pictures = HashMap::new();
        let system = build_conversation(input(Vec::new(), &[], &handles, &pictures)).system;
        let listed = system.lines().filter(|l| l.contains(": a picture")).count();
        assert_eq!(listed, HANDLE_LIST_MAX);
        assert!(system.contains("  - img_1: a picture in this chat. This is the latest"));
        assert!(system.contains("  - img_20:"));
        assert!(!system.contains("  - img_5:"));
        assert!(system.contains("  - 4 older pictures are not listed."));
    }

    #[test]
    fn the_system_text_has_the_role_and_the_gate_driven_rules() {
        let handles = HandleTable::new();
        let pictures = HashMap::new();
        let system = build_conversation(input(Vec::new(), &[], &handles, &pictures)).system;
        assert!(system.starts_with(ROLE));
        for rule in [
            "Put every change for one picture into a single edit_image instruction.",
            "If you write a line before a tool call, describe only what this call does. \
Don't promise later steps.",
            "Never mention img_N names to the user.",
            "Never reword a prompt after a safety block.",
            "Don't use { or } in prompts.",
        ] {
            assert!(system.contains(rule), "missing rule: {rule}\n{system}");
        }
        assert!(!system.contains("Make one change per Edit"));
        assert!(system.contains("Keep untouched areas is on"));
        assert!(system.contains("- There are no pictures yet."));
    }

    #[test]
    fn the_system_text_lists_the_aspect_ratios_and_how_to_change_a_shape() {
        let handles = HandleTable::new();
        let pictures = HashMap::new();
        let system = build_conversation(input(Vec::new(), &[], &handles, &pictures)).system;
        for rule in [
            "generate_image makes any of these aspect ratios: 1:1, 16:9, 9:16, 4:3, 3:4, 3:2, \
2:3, 21:9, 9:21.",
            "When they ask for none, leave aspect out.",
            "- edit_image, inpaint and upscale keep a picture's shape. To give an existing \
picture a new shape, call generate_image with a prompt that describes the picture and the new \
aspect, and tell the user in one plain sentence that it is a new picture in that shape.",
            "Describe a picture's size and shape only from that size, never from what you asked \
for.",
        ] {
            assert!(system.contains(rule), "missing rule: {rule}\n{system}");
        }
        assert!(!system.contains("only square, portrait or landscape"));

        // Only the tools the model has are named.
        let tools: HashSet<&str> = HashSet::from(["upscale"]);
        assert_eq!(shape_rules(&tools), ["upscale keeps a picture's shape."]);
        let tools: HashSet<&str> = HashSet::from(["edit_image", "upscale"]);
        assert_eq!(
            shape_rules(&tools),
            ["edit_image and upscale keep a picture's shape."]
        );
        assert!(shape_rules(&HashSet::new()).is_empty());
    }

    #[test]
    fn the_system_text_says_the_agent_can_set_the_size_and_never_installs_anything() {
        let handles = HandleTable::new();
        let pictures = HashMap::new();
        let system = build_conversation(input(Vec::new(), &[], &handles, &pictures)).system;
        for rule in [
            "- generate_image makes the Blueprint's usual size unless you pass size. When the \
user asks for a resolution, pass it as size: pixels such as 1920x1080, a named size such as 1080p \
or 4K, a long side such as 2048, or largest for higher resolution, larger or max. When they ask \
for none, leave size out.",
            "- To make an existing picture bigger or higher resolution, use upscale. If no \
upscaler is installed, the chat shows the user an Install card for one. Offer too to make the \
picture again at a larger size with generate_image and size, and say that makes a new picture.",
            "- You can't install, download or remove anything, or change settings. When a tool \
says a model isn't installed, the chat shows the user an Install card for it: say in one short \
sentence that it needs a model first and they can install it below, then ask again. Never send \
them anywhere else for it, and never offer to install it yourself.",
            "- A very large size, such as 4K, is the user's choice: made natively it is slow. \
When generate_image says so, ask the user its one short question and make nothing yet. When the \
user already said how, skip the question: for native 4K or 4K without upscaling, pass native \
true; for 2K then upscaled to 4K, pass size 4K and upscale true: size is always the finished \
size.",
        ] {
            assert!(system.contains(rule), "missing rule: {rule}\n{system}");
        }
        assert!(!system.contains("cannot specify the exact output resolution"));
        // The wording rule (#476): the agent points at the Install card, never at another
        // screen to install from.
        for never in ["Models library", "Catalog", "Install button"] {
            assert!(!system.contains(never), "{never}\n{system}");
        }

        // Only the tools the model has are named.
        assert_eq!(
            size_rules(&HashSet::from(["upscale"])),
            [
                "To make an existing picture bigger or higher resolution, use upscale. If no \
upscaler is installed, the chat shows the user an Install card for one."
            ]
        );
        assert_eq!(size_rules(&HashSet::from(["generate_image"])).len(), 2);
        assert!(size_rules(&HashSet::new()).is_empty());
    }

    #[test]
    fn the_tool_schemas_come_from_the_input() {
        let mut handles = HandleTable::new();
        handles.add(PictureRef::Gallery("g-1".into()));
        let pictures = HashMap::new();
        let mut context = input(vec![user_text("hi")], &[], &handles, &pictures);
        context.tools = vec![tool("fake_tool"), tool("upscale")];
        context.keep_untouched = false;
        let conversation = build_conversation(context);

        let names: Vec<&str> = conversation.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["fake_tool", "upscale"]);
        assert_eq!(
            conversation.tools[0].parameters(),
            tool("fake_tool").parameters()
        );
        // Only the tools given are named, beside the handles and in the rules.
        assert!(conversation.system.contains("Tools: upscale."));
        assert!(!conversation.system.contains("edit_image"));
        assert!(!conversation.system.contains("generate_image"));
        assert!(conversation.system.contains("Keep untouched areas is off"));
        // The renderer lists exactly these in the tools block.
        let text = render(&conversation, false);
        assert!(text.contains(r#""name": "fake_tool""#));
        assert!(!text.contains(r#""name": "edit_image""#));
    }

    #[test]
    fn only_the_first_user_message_and_the_latest_exchange_are_never_dropped() {
        let turns = vec![
            assistant("hello"),
            user_text("first"),
            assistant("a"),
            Turn::ToolResponse(serde_json::json!({ "ok": true })),
            user_text("second"),
            assistant("b"),
            user_text("third"),
            assistant("c"),
        ];
        assert_eq!(droppable_units(&turns), [vec![0], vec![2, 3], vec![4, 5]]);
        // One user message: its replies are the current step and stay.
        assert!(droppable_units(&turns[1..4]).is_empty());
        assert!(droppable_units(&[]).is_empty());
    }
}
