//! The model's answer as reply text plus at most one tool call.
//!
//! Qwen3.5 calls a tool in its own format:
//!
//! ```text
//! <tool_call>
//! <function=NAME>
//! <parameter=KEY>
//! VALUE
//! </parameter>
//! </function>
//! </tool_call>
//! ```
//!
//! ComfyUI strips the special tokens (`<|im_end|>`, …) from the answer, but `<tool_call>`,
//! `<tool_response>` and `<think>` are ordinary text, so they come back as written. Raw mode
//! has no stop strings, so the model may keep writing after its call; only the first call
//! counts, and anything after it is dropped.
//!
//! This is not Prompt Tools' `clean_model_text`: that cuts "Note:" paragraphs, which in a
//! chat are real replies, and its errors talk about prompts.

use super::conversation::ToolCall;
use crate::prompt_tools::strip_thinking;
use std::fmt;

/// Opens a tool call.
const CALL_OPEN: &str = "<tool_call>";
/// Closes a tool call.
const CALL_CLOSE: &str = "</tool_call>";
/// Opens the called function; its name and `>` follow.
const FUNCTION_OPEN: &str = "<function=";
/// Closes the called function.
const FUNCTION_CLOSE: &str = "</function>";
/// Opens a parameter; its name and `>` follow.
const PARAM_OPEN: &str = "<parameter=";
/// Closes a parameter.
const PARAM_CLOSE: &str = "</parameter>";

/// What the model answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentReply {
    /// Everything before the tool call, trimmed: the whole answer when there is no call. Asked
    /// to, the model writes a short line before its call.
    pub(crate) text: String,
    /// The reasoning (`TextGenerateV2` output 1), trimmed; `None` when there is none.
    pub(crate) reasoning: Option<String>,
    /// The first tool call, if the model made one.
    pub(crate) call: Option<ToolCall>,
    /// The answer up to and including its first `</tool_call>` (the whole answer when there
    /// is no call): what the renderer writes back as this turn.
    pub(crate) echo: String,
    /// True when the model wrote more after its first call and that was dropped. The model
    /// only reliably makes one call per reply.
    pub(crate) dropped_tail: bool,
}

/// Why an answer can't be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReplyError {
    /// Thinking was on and the answer is empty: the reasoning used up `max_length` before
    /// `</think>`, so everything landed in the reasoning output.
    OutOfRoom,
    /// The answer is empty, or its tool call is broken. The message is short and plain,
    /// because it goes back to the model for its one retry.
    Parse(String),
}

impl fmt::Display for ReplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRoom => f.write_str("The reasoning used up the answer length."),
            Self::Parse(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ReplyError {}

/// The reply in `answer` (`TextGenerateV2` output 0) with its `reasoning` (output 1), from a
/// run with thinking on or off.
///
/// ComfyUI already splits the reasoning off the answer; raw `<think>` tags are stripped
/// from `answer` too, in case they ever come through. Argument names are never checked
/// here: the tool's schema does that.
///
/// # Errors
/// [`ReplyError::OutOfRoom`] when thinking is on and the answer is empty.
/// [`ReplyError::Parse`] when the answer is empty with thinking off, or its tool call never
/// closes, has no `<function=…>`, or has a `<parameter=…>` that never closes.
pub(crate) fn parse_reply(
    answer: &str,
    reasoning: &str,
    thinking: bool,
) -> Result<AgentReply, ReplyError> {
    let stripped = strip_thinking(answer);
    let answer = stripped.trim();
    if answer.is_empty() {
        return Err(if thinking {
            ReplyError::OutOfRoom
        } else {
            ReplyError::Parse("The reply was empty.".into())
        });
    }
    let reasoning = Some(reasoning.trim())
        .filter(|text| !text.is_empty())
        .map(str::to_string);

    let Some(open) = answer.find(CALL_OPEN) else {
        return Ok(AgentReply {
            text: answer.to_string(),
            reasoning,
            call: None,
            echo: answer.to_string(),
            dropped_tail: false,
        });
    };
    let body_start = open + CALL_OPEN.len();
    let close = answer[body_start..]
        .find(CALL_CLOSE)
        .map(|at| body_start + at)
        .ok_or_else(|| parse_error("The <tool_call> was never closed with </tool_call>."))?;
    let end = close + CALL_CLOSE.len();
    Ok(AgentReply {
        text: answer[..open].trim().to_string(),
        reasoning,
        call: Some(parse_call(&answer[body_start..close])?),
        echo: answer[..end].to_string(),
        dropped_tail: !answer[end..].trim().is_empty(),
    })
}

/// A [`ReplyError::Parse`] saying `msg`.
fn parse_error(msg: &str) -> ReplyError {
    ReplyError::Parse(msg.into())
}

/// The call inside one `<tool_call>…</tool_call>` block (`body`, without the tags).
fn parse_call(body: &str) -> Result<ToolCall, ReplyError> {
    let open = body
        .find(FUNCTION_OPEN)
        .ok_or_else(|| parse_error("The <tool_call> has no <function=NAME> line."))?;
    let rest = &body[open + FUNCTION_OPEN.len()..];
    let name_end = rest
        .find('>')
        .ok_or_else(|| parse_error("The <function=NAME> line is not closed with >."))?;
    let name = rest[..name_end].trim();
    if name.is_empty() {
        return Err(parse_error("The <function=NAME> line has no name."));
    }
    let mut rest = &rest[name_end + 1..];
    // The parameters run to `</function>`; a missing one is forgiven, since the block itself
    // closed.
    if let Some(close) = rest.find(FUNCTION_CLOSE) {
        rest = &rest[..close];
    }

    let mut arguments: Vec<(String, String)> = Vec::new();
    while let Some(open) = rest.find(PARAM_OPEN) {
        let after = &rest[open + PARAM_OPEN.len()..];
        let key_end = after
            .find('>')
            .ok_or_else(|| parse_error("A <parameter=NAME> line is not closed with >."))?;
        let key = after[..key_end].trim();
        let value_and_rest = &after[key_end + 1..];
        let value_end = value_and_rest.find(PARAM_CLOSE).ok_or_else(|| {
            ReplyError::Parse(format!(
                "The <parameter={key}> was never closed with </parameter>."
            ))
        })?;
        if arguments.iter().any(|(name, _)| name == key) {
            return Err(ReplyError::Parse(format!(
                "The parameter {key} was given twice."
            )));
        }
        arguments.push((
            key.to_string(),
            trim_one_newline(&value_and_rest[..value_end]),
        ));
        rest = &value_and_rest[value_end + PARAM_CLOSE.len()..];
    }
    Ok(ToolCall {
        name: name.to_string(),
        arguments,
    })
}

/// `value` without one newline at its start and one at its end (the format puts the value
/// on its own lines); newlines inside it stay.
fn trim_one_newline(value: &str) -> String {
    let value = value.strip_prefix('\n').unwrap_or(value);
    let value = value.strip_suffix('\n').unwrap_or(value);
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// A recorded gate answer from `fixtures/recorded/`.
    fn recorded(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/chat/agent/fixtures/recorded")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn call(reply: &AgentReply) -> &ToolCall {
        reply.call.as_ref().expect("a tool call")
    }

    #[test]
    fn every_recorded_gate_answer_parses() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/chat/agent/fixtures/recorded");
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".txt"))
            .collect();
        names.sort();
        assert_eq!(names.len(), 12, "{names:?}");
        for name in names {
            let text = recorded(&name);
            assert!(!text.ends_with('\n'), "{name}: no trailing newline");
            let thinking = name.contains("_on");
            let reply = parse_reply(&text, "", thinking).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!reply.dropped_tail, "{name}");
            // Each one is either a call the renderer can echo back, or a plain reply.
            match &reply.call {
                Some(call) => {
                    assert!(reply.echo.ends_with(CALL_CLOSE), "{name}");
                    assert!(!call.arguments.is_empty(), "{name}");
                }
                None => assert_eq!(reply.echo, reply.text, "{name}"),
            }
            assert_eq!(reply.echo, text, "{name}: the whole answer is echoed back");
        }
    }

    #[test]
    fn the_recorded_calls_read_as_the_gate_saw_them() {
        let gate = parse_reply(&recorded("gate_3turn_2img.txt"), "", false).unwrap();
        assert_eq!(call(&gate).name, "edit_image");
        assert_eq!(call(&gate).arg("image"), Some("img_2"));
        assert_eq!(call(&gate).arg("prompt"), Some("make the triangle purple"));
        assert_eq!(gate.text, "");

        // A short line before the call becomes the text.
        let x2 = parse_reply(&recorded("x2_text_plus_call_off.txt"), "", false).unwrap();
        assert_eq!(
            x2.text,
            "I will change the raincoat to red leather and add a black umbrella."
        );
        assert_eq!(call(&x2).arg("image"), Some("img_1"));
        let x3 = parse_reply(&recorded("x3_text_plus_call_on.txt"), "", true).unwrap();
        assert_eq!(
            x3.text,
            "I'll update the raincoat color and material first, then add the umbrella in a \
             separate edit."
        );
        assert_eq!(
            call(&x3).arg("prompt"),
            Some("Change the yellow raincoat to red leather")
        );

        // Small talk: no call.
        let x4 = parse_reply(&recorded("x4_chitchat.txt"), "", false).unwrap();
        assert_eq!(x4.call, None);
        assert_eq!(
            x4.text,
            "I'm doing well, thanks! How can I help you create or edit images today?"
        );

        // Values stay text: the schema converts them (#405).
        let x5 = parse_reply(&recorded("x5_generate_count.txt"), "", false).unwrap();
        assert_eq!(call(&x5).name, "generate_image");
        assert_eq!(call(&x5).arg("count"), Some("2"));
        assert_eq!(call(&x5).arg("prompt"), Some("a fox in the snow"));
        assert_eq!(
            call(&x5).arguments,
            [
                ("prompt".to_string(), "a fox in the snow".to_string()),
                ("count".to_string(), "2".to_string()),
            ]
        );

        // The curly apostrophe survives.
        let t2 = parse_reply(&recorded("t2_multiturn_on.txt"), "", true).unwrap();
        assert!(t2.text.contains("you’re painting"));
    }

    #[test]
    fn text_after_the_first_call_is_dropped() {
        let answer = "On it.\n\n<tool_call>\n<function=upscale>\n<parameter=image>\nimg_1\n\
                      </parameter>\n</function>\n</tool_call>\nDone! It is bigger now.";
        let reply = parse_reply(answer, "", false).unwrap();
        assert_eq!(reply.text, "On it.");
        assert!(reply.dropped_tail);
        assert!(reply.echo.ends_with("</tool_call>"));
        assert!(!reply.echo.contains("Done!"));
        // Only whitespace after the call is nothing to drop.
        let tidy = parse_reply(&format!("{}\n\n", reply.echo), "", false).unwrap();
        assert!(!tidy.dropped_tail);
    }

    #[test]
    fn a_second_call_is_dropped() {
        let first = "<tool_call>\n<function=edit_image>\n<parameter=image>\nimg_1\n\
                     </parameter>\n<parameter=prompt>\nred coat\n</parameter>\n</function>\n\
                     </tool_call>";
        let second = "<tool_call>\n<function=upscale>\n<parameter=image>\nimg_2\n\
                      </parameter>\n</function>\n</tool_call>";
        let reply = parse_reply(&format!("{first}\n{second}"), "", false).unwrap();
        assert_eq!(call(&reply).name, "edit_image");
        assert_eq!(reply.echo, first);
        assert!(reply.dropped_tail);
    }

    #[test]
    fn a_call_that_never_closes_is_a_parse_error() {
        let err = parse_reply(
            "<tool_call>\n<function=edit_image>\n<parameter=image>\nimg_1\n</parameter>\n\
             </function>\n",
            "",
            false,
        )
        .unwrap_err();
        assert_eq!(
            err,
            ReplyError::Parse("The <tool_call> was never closed with </tool_call>.".into())
        );
    }

    #[test]
    fn a_reply_cut_off_mid_call_by_the_length_limit_is_a_parse_error() {
        let full = recorded("t3_call_off.txt");
        // Cut anywhere inside the block, the call is never closed.
        for cut in [
            "<tool_call>".len(),
            full.find("<parameter=prompt>").unwrap() + 4,
            full.len() - 3,
        ] {
            let err = parse_reply(&full[..cut], "", false).unwrap_err();
            assert!(matches!(err, ReplyError::Parse(_)), "cut at {cut}: {err:?}");
        }
    }

    #[test]
    fn broken_blocks_inside_a_closed_call_are_parse_errors() {
        let wrap = |body: &str| format!("<tool_call>\n{body}\n</tool_call>");
        let cases = [
            (
                "<parameter=image>\nimg_1\n</parameter>",
                "no <function=NAME>",
            ),
            ("<function=>\n</function>", "no name"),
            (
                "<function=edit_image>\n<parameter=image>\nimg_1\n</function>",
                "<parameter=image> was never closed",
            ),
            (
                "<function=edit_image>\n<parameter=image>\na\n</parameter>\n\
                 <parameter=image>\nb\n</parameter>\n</function>",
                "given twice",
            ),
        ];
        for (body, want) in cases {
            match parse_reply(&wrap(body), "", false) {
                Err(ReplyError::Parse(msg)) => assert!(msg.contains(want), "{msg}"),
                other => panic!("{body:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn an_empty_answer_is_out_of_room_with_thinking_and_a_parse_error_without() {
        assert_eq!(
            parse_reply("", "First the coat, then the", true),
            Err(ReplyError::OutOfRoom)
        );
        assert_eq!(parse_reply("  \n", "", true), Err(ReplyError::OutOfRoom));
        assert_eq!(
            parse_reply("", "", false),
            Err(ReplyError::Parse("The reply was empty.".into()))
        );
    }

    #[test]
    fn braces_inside_a_parameter_survive() {
        let reply = parse_reply(
            "<tool_call>\n<function=generate_image>\n<parameter=prompt>\na {red|blue} fox, \
             {\"k\": 1}\n</parameter>\n</function>\n</tool_call>",
            "",
            false,
        )
        .unwrap();
        assert_eq!(
            call(&reply).arg("prompt"),
            Some("a {red|blue} fox, {\"k\": 1}")
        );
    }

    #[test]
    fn exactly_one_newline_is_trimmed_at_each_end_of_a_value() {
        let reply = parse_reply(
            "<tool_call>\n<function=edit_image>\n<parameter=prompt>\n\nline one\nline two\n\n\
             </parameter>\n<parameter=image>img_1</parameter>\n</function>\n</tool_call>",
            "",
            false,
        )
        .unwrap();
        assert_eq!(call(&reply).arg("prompt"), Some("\nline one\nline two\n"));
        // A value on the tag's own line has no newline to trim.
        assert_eq!(call(&reply).arg("image"), Some("img_1"));
    }

    #[test]
    fn the_reasoning_is_kept_trimmed_and_raw_think_tags_are_a_backup() {
        let reply = parse_reply("Hello!", "\n  The user said hi.\n", true).unwrap();
        assert_eq!(reply.reasoning.as_deref(), Some("The user said hi."));
        assert_eq!(parse_reply("Hi", "  ", false).unwrap().reasoning, None);
        // Should raw tags ever reach the answer, the reasoning in them is not the reply.
        let raw = parse_reply("<think>\nhmm\n</think>\n\nHello!", "", true).unwrap();
        assert_eq!(raw.text, "Hello!");
        assert_eq!(raw.echo, "Hello!");
        // Only the tags: nothing left, as if the length ran out.
        assert_eq!(
            parse_reply("<think>\nstill going", "", true),
            Err(ReplyError::OutOfRoom)
        );
    }

    #[test]
    fn meta_paragraphs_are_kept_unlike_prompt_tools() {
        let answer = "Here is your fox.\n\nNote: I kept the snow.";
        assert_eq!(parse_reply(answer, "", false).unwrap().text, answer);
    }
}
