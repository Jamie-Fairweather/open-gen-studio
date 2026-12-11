//! A [`Conversation`] as the exact text Qwen3.5 reads in raw mode.
//!
//! Raw mode means `TextGenerateV2` gets a `prompt` that starts with `<|im_start|>`, so
//! ComfyUI's tokenizer (`comfy/text_encoders/qwen35.py`, v0.46.0 to v0.48.0) skips its own
//! template and reads our text as it is. So we write what Qwen3.5's chat template would: the
//! one in the bundled `qwen35_tokenizer/tokenizer_config.json` that the gate test used
//! (the same file in v0.46.0 and v0.48.0). Every
//! fixed piece of text below is copied from it word for word, and the tests compare our
//! output with conversations that template rendered (`fixtures/render/`).
//!
//! The text is, in order:
//! - the system turn: the tools block (one tool per line, in Python's `json.dumps` spacing),
//!   the template's tool-call instructions up to `</IMPORTANT>`, then our system text;
//! - each turn: user turns with `<|vision_start|><|image_pad|><|vision_end|>` where each
//!   picture sits; assistant turns, with a `<think>` block only after the latest user
//!   message; tool results as user turns holding `<tool_response>` blocks;
//! - the start of the answer: `<|im_start|>assistant\n<think>\n`, closed at once when
//!   thinking is off.
//!
//! Curly braces (`{a|b}`, JSON) pass through unchanged. ComfyUI's `prompt` input is marked
//! `dynamic_prompts`, but only its web page expands those (still so at v0.48.0); the server
//! takes the text as sent (confirmed by the gate test).

use super::conversation::{AssistantTurn, Conversation, ToolSchema, Turn, UserPart};
use serde_json::Value;

/// Opens a turn; the role and a newline follow.
const IM_START: &str = "<|im_start|>";

/// Closes a turn.
const IM_END: &str = "<|im_end|>\n";

/// One picture, where it sits in a user turn. ComfyUI fills each `<|image_pad|>` in order
/// from the node's images.
pub(crate) const VISION_BLOCK: &str = "<|vision_start|><|image_pad|><|vision_end|>";

/// The start of the tools block, from the chat template.
const TOOLS_START: &str = "# Tools\n\nYou have access to the following functions:\n\n<tools>";

/// The end of the tools block, from the chat template.
const TOOLS_END: &str = "\n</tools>";

/// The chat template's instructions after the tools block, word for word, up to and
/// including `</IMPORTANT>`.
const TOOL_CALL_INSTRUCTIONS: &str = "\n\nIf you choose to call a function ONLY reply in the \
following format with NO suffix:\n\n<tool_call>\n<function=example_function_name>\n\
<parameter=example_parameter_1>\nvalue_1\n</parameter>\n<parameter=example_parameter_2>\n\
This is the value for the second parameter\nthat can span\nmultiple lines\n</parameter>\n\
</function>\n</tool_call>\n\n<IMPORTANT>\nReminder:\n- Function calls MUST follow the \
specified format: an inner <function=...></function> block must be nested within \
<tool_call></tool_call> XML tags\n- Required parameters MUST be specified\n- You may provide \
optional reasoning for your function call in natural language BEFORE the function call, but \
NOT after\n- If there is no function call available, answer the question like normal with \
your current knowledge and do not tell the user about function calls\n</IMPORTANT>";

/// The end of the text with thinking off: the answer starts after an empty `<think>` block.
const ANSWER_NOW: &str = "<|im_start|>assistant\n<think>\n\n</think>\n\n";

/// The end of the text with thinking on: the model writes its reasoning first.
const THINK_FIRST: &str = "<|im_start|>assistant\n<think>\n";

/// `conversation` as the text to send as `TextGenerateV2`'s `prompt` in raw mode, ending
/// where the model's answer starts: with an open `<think>` when `thinking`, else with an
/// empty `<think>` block.
pub(crate) fn render(conversation: &Conversation, thinking: bool) -> String {
    let mut out = String::new();
    render_system(conversation, &mut out);

    // As in the template, assistant turns after the latest user message (the current
    // step's tool calls) keep their `<think>` block; older ones are written without it.
    let turns = &conversation.turns;
    let last_query = turns.iter().rposition(|turn| matches!(turn, Turn::User(_)));
    for (i, turn) in turns.iter().enumerate() {
        match turn {
            Turn::User(parts) => {
                out.push_str(IM_START);
                out.push_str("user\n");
                out.push_str(user_content(parts).trim());
                out.push_str(IM_END);
            }
            Turn::Assistant(answer) => {
                let current = match last_query {
                    Some(query) => i > query,
                    None => true,
                };
                out.push_str(IM_START);
                out.push_str("assistant\n");
                if current {
                    out.push_str("<think>\n");
                    out.push_str(answer.reasoning.as_deref().unwrap_or("").trim());
                    out.push_str("\n</think>\n\n");
                }
                out.push_str(&assistant_content(answer));
                out.push_str(IM_END);
            }
            Turn::ToolResponse(result) => {
                // Results in a row share one user turn, as in the template.
                let first = i == 0 || !matches!(turns[i - 1], Turn::ToolResponse(_));
                if first {
                    out.push_str(IM_START);
                    out.push_str("user");
                }
                out.push_str("\n<tool_response>\n");
                out.push_str(&python_json(&result.to_string()));
                out.push_str("\n</tool_response>");
                if !matches!(turns.get(i + 1), Some(Turn::ToolResponse(_))) {
                    out.push_str(IM_END);
                }
            }
        }
    }

    out.push_str(if thinking { THINK_FIRST } else { ANSWER_NOW });
    out
}

/// The system turn: the tools block and the template's instructions, then our system text.
/// Without tools it is our text alone, and nothing when that is empty too.
fn render_system(conversation: &Conversation, out: &mut String) {
    let system = conversation.system.trim();
    if conversation.tools.is_empty() {
        if !system.is_empty() {
            out.push_str(IM_START);
            out.push_str("system\n");
            out.push_str(system);
            out.push_str(IM_END);
        }
        return;
    }
    out.push_str(IM_START);
    out.push_str("system\n");
    out.push_str(TOOLS_START);
    for tool in &conversation.tools {
        out.push('\n');
        out.push_str(&tool_line(tool));
    }
    out.push_str(TOOLS_END);
    out.push_str(TOOL_CALL_INSTRUCTIONS);
    if !system.is_empty() {
        out.push_str("\n\n");
        out.push_str(system);
    }
    out.push_str(IM_END);
}

/// A user turn's text, each picture as a [`VISION_BLOCK`] where it sits.
fn user_content(parts: &[UserPart]) -> String {
    parts
        .iter()
        .map(|part| match part {
            UserPart::Text(text) => text.as_str(),
            UserPart::Picture(_) => VISION_BLOCK,
        })
        .collect()
}

/// What an assistant turn says: the model's own words up to its first `</tool_call>` when
/// we have them, else its text and call in the template's format.
fn assistant_content(answer: &AssistantTurn) -> String {
    let echo = answer.echo.trim();
    if !echo.is_empty() {
        return echo.to_string();
    }
    let text = answer.text.trim();
    match &answer.call {
        Some(call) if text.is_empty() => call.to_template_text(),
        Some(call) => format!("{text}\n\n{}", call.to_template_text()),
        None => text.to_string(),
    }
}

/// One tool's line in the tools block, as the template's `tool | tojson` writes it:
/// `{"type": "function", "function": {"name": …, "description": …, "parameters": …}}`.
fn tool_line(tool: &ToolSchema) -> String {
    let compact = format!(
        r#"{{"type":"function","function":{{"name":{},"description":{},"parameters":{}}}}}"#,
        Value::from(tool.name.as_str()),
        Value::from(tool.description.as_str()),
        tool.parameters(),
    );
    python_json(&compact)
}

/// The JSON text `json` as Python's `json.dumps(…, ensure_ascii=False)` writes it, which is
/// what the chat template's `tojson` gives: `", "` between items and `": "` after keys, no
/// other spaces, and strings escaped only where JSON needs it (non-ASCII text stays as it
/// is). Keys keep the order they have in `json`; numbers are copied as written.
///
/// `json` must be valid JSON; serde_json's compact form (`","`, `":"`) is one.
pub(crate) fn python_json(json: &str) -> String {
    let mut out = String::with_capacity(json.len() + json.len() / 8);
    let mut chars = json.char_indices();
    while let Some((start, c)) = chars.next() {
        match c {
            '"' => {
                // Find the closing quote, skipping escaped characters.
                let mut end = json.len();
                let mut escaped = false;
                for (i, c) in chars.by_ref() {
                    if escaped {
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        end = i + 1;
                        break;
                    }
                }
                let token = &json[start..end];
                // Re-escape it the way Python does (`é` becomes `é`).
                match serde_json::from_str::<String>(token) {
                    Ok(text) => out.push_str(&Value::String(text).to_string()),
                    Err(_) => out.push_str(token),
                }
            }
            ',' => out.push_str(", "),
            ':' => out.push_str(": "),
            ' ' | '\t' | '\n' | '\r' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::agent::conversation::ToolCall;
    use serde_json::json;

    /// The gate's `edit_image` tool, which named its text `prompt` (the final schema says
    /// `instruction`; #405 owns it).
    fn edit_image() -> ToolSchema {
        ToolSchema::new(
            "edit_image",
            "Change a picture the way the user asks.",
            r#"{"type": "object", "properties": {
                "image": {"type": "string", "description": "Handle of the picture to change, such as img_1."},
                "prompt": {"type": "string", "description": "What to change, in plain words."}
            }, "required": ["image", "prompt"]}"#,
        )
        .unwrap()
    }

    /// A second tool, with braces in its description and numbers in its schema.
    fn generate_image() -> ToolSchema {
        ToolSchema::new(
            "generate_image",
            "Make new pictures. Write {a|b} as plain text.",
            r#"{"type":"object","properties":{"prompt":{"type":"string","description":"What to draw."},"count":{"type":"integer","description":"How many, 1 to 4.","minimum":1,"maximum":4}},"required":["prompt"]}"#,
        )
        .unwrap()
    }

    /// Our system text in the gate conversation: role, rules and picture handles.
    const GATE_SYSTEM: &str = "You are the assistant inside Open Gen Studio, a local image \
studio. You make and change pictures with tools. Reply in one or two short, plain sentences.\n\n\
Pictures:\n- img_1: the first picture the user sent. Tools: edit_image, inpaint.\n- img_2: the \
second picture the user sent, and the latest picture. Tools: edit_image, inpaint.";

    fn user(parts: &[UserPart]) -> Turn {
        Turn::User(parts.to_vec())
    }

    fn text(text: &str) -> UserPart {
        UserPart::Text(text.into())
    }

    fn picture(handle: &str) -> UserPart {
        UserPart::Picture(handle.into())
    }

    fn assistant(text: &str) -> Turn {
        Turn::Assistant(AssistantTurn {
            text: text.into(),
            echo: text.into(),
            ..AssistantTurn::default()
        })
    }

    /// The gate's conversation: the edit_image tool, a first picture and what's in it, the
    /// answer, then a second picture to change.
    fn gate() -> Conversation {
        Conversation {
            system: GATE_SYSTEM.into(),
            tools: vec![edit_image()],
            turns: vec![
                user(&[
                    picture("img_1"),
                    text("Here's my first picture (img_1). What's in it?"),
                ]),
                assistant("It's a red circle on a white background."),
                user(&[picture("img_2"), text("Make the triangle in img_2 purple.")]),
            ],
        }
    }

    /// The gate's reply calling edit_image on img_2.
    const GATE_CALL: &str = "<tool_call>\n<function=edit_image>\n<parameter=image>\nimg_2\n\
</parameter>\n<parameter=prompt>\nmake the triangle purple\n</parameter>\n</function>\n\
</tool_call>";

    /// The gate's conversation after the model called edit_image and the tool answered.
    fn tool_round(text: &str, reasoning: Option<&str>) -> Conversation {
        let mut conversation = gate();
        let echo = if text.is_empty() {
            GATE_CALL.to_string()
        } else {
            format!("{text}\n\n{GATE_CALL}")
        };
        conversation.turns.push(Turn::Assistant(AssistantTurn {
            text: text.into(),
            reasoning: reasoning.map(str::to_string),
            call: None,
            echo,
        }));
        conversation.turns.push(Turn::ToolResponse(
            json!({ "new_image": "img_3", "ok": true }),
        ));
        conversation
    }

    #[test]
    fn the_gate_conversation_renders_exactly() {
        assert_eq!(
            render(&gate(), false),
            include_str!("fixtures/render/gate_3turn_2img.txt")
        );
    }

    #[test]
    fn the_text_starts_raw_and_ends_where_the_answer_starts() {
        let off = render(&gate(), false);
        let on = render(&gate(), true);
        // Raw mode only when the text opens a turn itself.
        assert!(off.starts_with("<|im_start|>system\n# Tools\n"));
        assert!(off.ends_with("<|im_start|>assistant\n<think>\n\n</think>\n\n"));
        assert!(on.ends_with("<|im_start|>assistant\n<think>\n"));
        // Only the ending differs.
        assert_eq!(
            off.strip_suffix("<think>\n\n</think>\n\n"),
            on.strip_suffix("<think>\n")
        );
    }

    #[test]
    fn the_tools_block_then_the_instructions_then_our_system_text() {
        let text = render(&gate(), false);
        let tools = text.find("<tools>").unwrap();
        let important = text.find("</IMPORTANT>").unwrap();
        let ours = text.find("You are the assistant").unwrap();
        assert!(tools < important && important < ours);
        assert!(text.contains("</IMPORTANT>\n\nYou are the assistant"));
    }

    #[test]
    fn each_tool_is_one_line_in_python_json_spacing() {
        let conversation = Conversation {
            system: "Be brief.".into(),
            tools: vec![edit_image(), generate_image()],
            turns: vec![user(&[text("Hi")])],
        };
        let text = render(&conversation, false);
        assert_eq!(text, include_str!("fixtures/render/two_tools.txt"));
        let block = text
            .split("<tools>\n")
            .nth(1)
            .and_then(|rest| rest.split("\n</tools>").next())
            .unwrap();
        let lines: Vec<&str> = block.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with(
            r#"{"type": "function", "function": {"name": "edit_image", "description": "#
        ));
        assert!(lines[1].contains(r#""minimum": 1, "maximum": 4}}, "required": ["prompt"]}}}"#));
        // Braces in a description pass through unescaped.
        assert!(lines[1].contains("Write {a|b} as plain text."));
        // Never serde_json's compact spacing.
        assert_eq!(block.matches("\":").count(), block.matches("\": ").count());
        assert_eq!(block.matches(',').count(), block.matches(", ").count());
    }

    #[test]
    fn python_json_spaces_like_json_dumps_and_keeps_text_as_is() {
        // Expected strings from Python 3: json.dumps(value, ensure_ascii=False).
        assert_eq!(
            python_json(r#"{"a":[1,2.5,{"b":null}],"c":{},"d":[],"e":true}"#),
            r#"{"a": [1, 2.5, {"b": null}], "c": {}, "d": [], "e": true}"#
        );
        // Spaces and newlines between tokens go; inside strings they stay.
        assert_eq!(
            python_json("{\n  \"k\" : \"a, b: c\" ,\n  \"z\":[ ]\n}"),
            r#"{"k": "a, b: c", "z": []}"#
        );
        // Non-ASCII stays as text; only quotes, backslashes and control characters are
        // escaped, as Python does.
        assert_eq!(
            python_json(r#"{"t":"you’re é \"q\" \\ \n \u001f / {a|b}"}"#),
            r#"{"t": "you’re é \"q\" \\ \n \u001f / {a|b}"}"#
        );
    }

    #[test]
    fn pictures_go_where_they_sit_across_turns() {
        let conversation = Conversation {
            system: String::new(),
            tools: vec![],
            turns: vec![
                user(&[picture("img_1"), text("first")]),
                assistant("ok"),
                user(&[
                    text("Compare "),
                    picture("img_2"),
                    text(" with "),
                    picture("img_1"),
                ]),
            ],
        };
        let text = render(&conversation, false);
        assert_eq!(
            text,
            "<|im_start|>user\n<|vision_start|><|image_pad|><|vision_end|>first<|im_end|>\n\
             <|im_start|>assistant\nok<|im_end|>\n\
             <|im_start|>user\nCompare <|vision_start|><|image_pad|><|vision_end|> with \
             <|vision_start|><|image_pad|><|vision_end|><|im_end|>\n\
             <|im_start|>assistant\n<think>\n\n</think>\n\n"
        );
        assert_eq!(
            text.matches("<|image_pad|>").count(),
            conversation.picture_handles().len()
        );
    }

    #[test]
    fn a_tool_round_echoes_the_call_then_sends_the_result_as_a_user_turn() {
        // Thinking on: the call turn keeps its reasoning; then the result; then the ending.
        let on = render(
            &tool_round("Making it purple.", Some("The user wants img_2 changed.")),
            true,
        );
        assert_eq!(on, include_str!("fixtures/render/tool_round_on.txt"));
        assert!(on.ends_with(
            "<|im_start|>assistant\n<think>\nThe user wants img_2 changed.\n</think>\n\n\
             Making it purple.\n\n<tool_call>\n<function=edit_image>\n<parameter=image>\nimg_2\n\
             </parameter>\n<parameter=prompt>\nmake the triangle purple\n</parameter>\n\
             </function>\n</tool_call><|im_end|>\n\
             <|im_start|>user\n<tool_response>\n{\"new_image\": \"img_3\", \"ok\": true}\n\
             </tool_response><|im_end|>\n<|im_start|>assistant\n<think>\n"
        ));
        // Thinking off: an empty block on the call turn, and the closed ending.
        assert_eq!(
            render(&tool_round("", None), false),
            include_str!("fixtures/render/tool_round_off.txt")
        );
    }

    #[test]
    fn results_in_a_row_share_one_user_turn() {
        let mut conversation = tool_round("", None);
        conversation
            .turns
            .push(Turn::ToolResponse(json!({ "second": 2 })));
        let text = render(&conversation, false);
        assert!(text.contains(
            "<|im_start|>user\n<tool_response>\n{\"new_image\": \"img_3\", \"ok\": true}\n\
             </tool_response>\n<tool_response>\n{\"second\": 2}\n</tool_response><|im_end|>\n"
        ));
    }

    #[test]
    fn older_assistant_turns_have_no_think_block() {
        // After the round, the user writes again: the call turn and the reply are older now.
        let mut conversation =
            tool_round("Making it purple.", Some("The user wants img_2 changed."));
        conversation
            .turns
            .push(assistant("Done, the triangle is purple now (img_3)."));
        conversation.turns.push(user(&[
            text("Compare it with "),
            picture("img_1"),
            text(" and "),
            picture("img_3"),
        ]));
        let text = render(&conversation, true);
        assert_eq!(text, include_str!("fixtures/render/after_round_on.txt"));
        // The only `<think>` is the open one at the end.
        assert_eq!(text.matches("<think>").count(), 1);
        assert!(!text.contains("The user wants img_2 changed."));
    }

    #[test]
    fn a_turn_without_its_echo_writes_the_call_in_the_template_format() {
        let mut conversation = gate();
        conversation.turns.push(Turn::Assistant(AssistantTurn {
            text: "Making it purple.".into(),
            reasoning: None,
            call: Some(ToolCall {
                name: "edit_image".into(),
                arguments: vec![
                    ("image".into(), "img_2".into()),
                    ("prompt".into(), "make the triangle purple".into()),
                ],
            }),
            echo: String::new(),
        }));
        conversation.turns.push(Turn::ToolResponse(
            json!({ "new_image": "img_3", "ok": true }),
        ));
        conversation.turns.push(user(&[text("Thanks!")]));
        assert_eq!(
            render(&conversation, false),
            include_str!("fixtures/render/older_call.txt")
        );
    }

    #[test]
    fn braces_pass_through_unchanged() {
        let conversation = Conversation {
            system: "Never write { or } in prompts.".into(),
            tools: vec![generate_image()],
            turns: vec![user(&[text("a {red|blue} fox, {\"k\": 1}")])],
        };
        let text = render(&conversation, false);
        assert!(text.contains("Never write { or } in prompts."));
        assert!(text.contains("a {red|blue} fox, {\"k\": 1}"));
        assert!(text.contains("Write {a|b} as plain text."));
    }

    #[test]
    fn without_tools_the_system_turn_is_our_text_alone() {
        let conversation = Conversation {
            system: "Be brief.".into(),
            tools: vec![],
            turns: vec![user(&[text("Hi")])],
        };
        assert_eq!(
            render(&conversation, false),
            "<|im_start|>system\nBe brief.<|im_end|>\n<|im_start|>user\nHi<|im_end|>\n\
             <|im_start|>assistant\n<think>\n\n</think>\n\n"
        );
    }
}
