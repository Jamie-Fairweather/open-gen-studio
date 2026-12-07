//! One conversation with the agent: our system text, the tools it may call, and the turns
//! so far. [`super::render`] writes it as the text the model reads.
//!
//! A chat model job carries its conversation in `jobs.params_json`, so every type here is
//! JSON too (camelCase, as job params are). A tool's argument schema is stored as its JSON
//! text in a string, not as an object: the library rewrites job params through
//! `serde_json::Value` (to store their paths relative), which sorts an object's keys, and the
//! model must read the schema in the order it was written.

use super::parse::AgentReply;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::Value;

/// A conversation to send to the model.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Conversation {
    /// Our part of the system turn only: the role, the rules and the picture handles. The
    /// renderer puts the tools block and the chat template's tool instructions before it.
    #[serde(default)]
    pub(crate) system: String,
    /// The tools the model may call, in the order the tools block lists them.
    #[serde(default)]
    pub(crate) tools: Vec<ToolSchema>,
    /// The turns after the system turn, oldest first.
    #[serde(default)]
    pub(crate) turns: Vec<Turn>,
}

impl Conversation {
    /// The handles of the pictures in the user turns, in the order their markers appear in
    /// the rendered text. The images sent to the node must be in this order: ComfyUI fills
    /// the markers from `images.image1`, `images.image2`, … in turn.
    pub(crate) fn picture_handles(&self) -> Vec<&str> {
        self.pictures()
            .into_iter()
            .map(|picture| picture.handle.as_str())
            .collect()
    }

    /// The pictures in the user turns, in marker order like [`Self::picture_handles`], with
    /// the size each one should be sent at. Whoever stages the images scales each one down
    /// to its [`PicturePart::max_side`].
    pub(crate) fn pictures(&self) -> Vec<&PicturePart> {
        self.turns
            .iter()
            .filter_map(|turn| match turn {
                Turn::User(parts) => Some(parts),
                _ => None,
            })
            .flatten()
            .filter_map(|part| match part {
                UserPart::Picture(picture) => Some(picture),
                UserPart::Text(_) => None,
            })
            .collect()
    }
}

/// One turn after the system turn. As JSON: `{"role": "user", "content": [parts]}`,
/// `{"role": "assistant", "content": {answer}}` or `{"role": "toolResponse", "content": …}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "role", content = "content", rename_all = "camelCase")]
pub(crate) enum Turn {
    /// What the user wrote, with their pictures where they put them.
    User(Vec<UserPart>),
    /// What the model answered.
    Assistant(AssistantTurn),
    /// The result of the tool the model called in the turn before, sent back as JSON. The
    /// renderer writes it as a user turn holding a `<tool_response>` block, as the chat
    /// template does.
    ToolResponse(Value),
}

/// One part of a user turn, in order. As JSON: `{"text": "…"}` or
/// `{"picture": {"handle": "img_1", "maxSide": 512}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum UserPart {
    /// Text the user wrote.
    Text(String),
    /// A picture, by its handle (`img_1`, …; see [`super::handles`]). The model sees the
    /// picture itself, never a path; the handle only says which image goes here.
    Picture(PicturePart),
}

/// One picture in a user turn: which one, and how big to send it. As JSON, `maxSide` is
/// left out when the picture is sent as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PicturePart {
    /// The picture's handle (`img_1`, …).
    pub(crate) handle: String,
    /// The longest side, in pixels, to scale the picture down to before it is sent (never
    /// up). `None` sends it as it is, short of the edge the model can safely read. The chat
    /// job stages each picture at this size ([`crate::prompt_tools::stage_chat_images`]);
    /// [`super::context`] sets it to keep the conversation within the token budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) max_side: Option<u32>,
}

impl From<&str> for PicturePart {
    /// The picture `handle`, sent as it is.
    fn from(handle: &str) -> Self {
        Self {
            handle: handle.to_string(),
            max_side: None,
        }
    }
}

/// One answer from the model.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AssistantTurn {
    /// The reply text, without the tool call.
    #[serde(default)]
    pub(crate) text: String,
    /// The model's reasoning, when it thought first.
    #[serde(default)]
    pub(crate) reasoning: Option<String>,
    /// The tool the model called, if any.
    #[serde(default)]
    pub(crate) call: Option<ToolCall>,
    /// The answer exactly as the model wrote it, up to and including its first
    /// `</tool_call>` ([`AgentReply::echo`]). The renderer writes this back, so the model
    /// sees its own words. When it is empty, the renderer writes `text` and `call` in the
    /// chat template's format instead.
    #[serde(default)]
    pub(crate) echo: String,
}

impl From<AgentReply> for AssistantTurn {
    fn from(reply: AgentReply) -> Self {
        Self {
            text: reply.text,
            reasoning: reply.reasoning,
            call: reply.call,
            echo: reply.echo,
        }
    }
}

/// A tool call the model made: `<function=NAME>` with its `<parameter=KEY>` values. As
/// JSON its arguments are `[[key, value], …]`, so their order survives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub(crate) struct ToolCall {
    /// The tool's name.
    pub(crate) name: String,
    /// Each parameter and its value, in the order the model wrote them. Values stay text
    /// (a count arrives as `"2"`); the tool's schema decides their types.
    pub(crate) arguments: Vec<(String, String)>,
}

impl ToolCall {
    /// The value of parameter `key`, if the model gave one.
    pub(crate) fn arg(&self, key: &str) -> Option<&str> {
        self.arguments
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    /// The call in the chat template's own format, for an answer with no echo text.
    pub(crate) fn to_template_text(&self) -> String {
        let mut out = format!("<tool_call>\n<function={}>\n", self.name);
        for (key, value) in &self.arguments {
            out.push_str(&format!("<parameter={key}>\n{value}\n</parameter>\n"));
        }
        out.push_str("</function>\n</tool_call>");
        out
    }
}

/// A tool the model may call, as the tools block lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ToolSchema {
    /// The tool's name, as the model writes it in `<function=NAME>`.
    pub(crate) name: String,
    /// What the tool does, in a sentence the model reads.
    pub(crate) description: String,
    /// The JSON Schema of its arguments, kept as written, so its keys keep their order. As
    /// JSON it is that text in a string (see the module docs).
    #[serde(with = "schema_text")]
    parameters: Box<RawValue>,
}

/// A [`ToolSchema`]'s argument schema as a JSON string holding the schema's text. Reading it
/// back refuses text that is not JSON, as [`ToolSchema::new`] does.
mod schema_text {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};
    use serde_json::value::RawValue;

    /// Write the schema's text as a string.
    pub(super) fn serialize<S: Serializer>(
        schema: &RawValue,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(schema.get())
    }

    /// Read the schema's text back from a string.
    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Box<RawValue>, D::Error> {
        RawValue::from_string(String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

impl ToolSchema {
    /// A tool called `name` that does `description`, taking the arguments the JSON Schema
    /// text `parameters` describes (`{"type": "object", "properties": {…}, "required": […]}`).
    /// The schema is listed with its keys in the order written here.
    ///
    /// # Errors
    /// When `parameters` is not valid JSON.
    pub(crate) fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        parameters: &str,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            name: name.into(),
            description: description.into(),
            parameters: RawValue::from_string(parameters.to_string())?,
        })
    }

    /// The argument schema's JSON text, as given to [`ToolSchema::new`].
    pub(crate) fn parameters(&self) -> &str {
        self.parameters.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_handles_follow_marker_order_across_turns() {
        let conversation = Conversation {
            turns: vec![
                Turn::User(vec![
                    UserPart::Picture("img_1".into()),
                    UserPart::Text("and".into()),
                    UserPart::Picture("img_2".into()),
                ]),
                Turn::Assistant(AssistantTurn::default()),
                Turn::ToolResponse(serde_json::json!({ "ok": true })),
                Turn::User(vec![
                    UserPart::Text("now".into()),
                    UserPart::Picture("img_1".into()),
                ]),
            ],
            ..Conversation::default()
        };
        // A picture shown twice is sent twice: each marker needs its own image.
        assert_eq!(conversation.picture_handles(), ["img_1", "img_2", "img_1"]);
        assert!(conversation.pictures().iter().all(|p| p.max_side.is_none()));
    }

    #[test]
    fn a_tool_schema_needs_valid_json() {
        assert!(ToolSchema::new("t", "d", "{\"type\": ").is_err());
        let tool = ToolSchema::new("t", "d", r#"{"type":"object"}"#).unwrap();
        assert_eq!(tool.parameters(), r#"{"type":"object"}"#);
    }

    #[test]
    fn a_conversation_survives_job_params_with_its_schema_order() {
        let conversation = Conversation {
            system: "You make pictures.".into(),
            tools: vec![ToolSchema::new(
                "edit_image",
                "Change a picture.",
                r#"{"type":"object","properties":{"prompt":{},"image":{}},"required":["image"]}"#,
            )
            .unwrap()],
            turns: vec![
                Turn::User(vec![
                    UserPart::Picture(PicturePart {
                        handle: "img_1".into(),
                        max_side: Some(512),
                    }),
                    UserPart::Text("Make it {red}".into()),
                ]),
                Turn::Assistant(AssistantTurn {
                    text: "Making it red.".into(),
                    reasoning: Some("One edit.".into()),
                    call: Some(ToolCall {
                        name: "edit_image".into(),
                        arguments: vec![
                            ("prompt".into(), "red".into()),
                            ("image".into(), "img_1".into()),
                        ],
                    }),
                    echo: String::new(),
                }),
                Turn::ToolResponse(serde_json::json!({ "ok": true, "image": "img_2" })),
            ],
        };
        // The library reads and writes job params through `Value`, which sorts object keys.
        let stored = serde_json::to_value(&conversation).unwrap().to_string();
        assert!(stored.contains(r#""role":"user""#), "{stored}");
        let back: Conversation = serde_json::from_str(&stored).unwrap();

        assert_eq!(back.system, conversation.system);
        assert_eq!(back.tools[0].name, "edit_image");
        assert_eq!(
            back.tools[0].parameters(),
            conversation.tools[0].parameters(),
            "the schema keeps the order it was written in"
        );
        assert_eq!(
            super::super::render::render(&back, true),
            super::super::render::render(&conversation, true),
            "the model reads exactly the same text"
        );
        assert_eq!(
            back.pictures(),
            conversation.pictures(),
            "with the size to send it at"
        );
    }

    #[test]
    fn a_stored_schema_that_is_not_json_is_refused() {
        let bad = r#"{"name":"t","description":"d","parameters":"{\"type\": "}"#;
        assert!(serde_json::from_str::<ToolSchema>(bad).is_err());
    }

    #[test]
    fn a_call_reads_its_arguments_by_name_and_writes_the_template_format() {
        let call = ToolCall {
            name: "edit_image".into(),
            arguments: vec![
                ("image".into(), "img_1".into()),
                ("prompt".into(), "make it red".into()),
            ],
        };
        assert_eq!(call.arg("image"), Some("img_1"));
        assert_eq!(call.arg("count"), None);
        assert_eq!(
            call.to_template_text(),
            "<tool_call>\n<function=edit_image>\n<parameter=image>\nimg_1\n</parameter>\n\
             <parameter=prompt>\nmake it red\n</parameter>\n</function>\n</tool_call>"
        );
    }
}
