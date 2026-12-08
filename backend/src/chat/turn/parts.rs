//! A chat message's parts (`chat_messages.parts_json`): what its turn did, in order.
//!
//! The driver writes them as the turn goes: each model answer ([`ReplyPart`]), what came of
//! each tool call as it was sent back to the model ([`ToolResultPart`]), a licence
//! question ([`ConfirmPart`]) and an upscaler to install ([`InstallUpscalerPart`]). A user message keeps the Blueprint it approved
//! ([`ApprovalPart`]). The same parts rebuild the conversation for the next model call
//! ([`turns_from_parts`]) and fill the "What I did" fold.
//!
//! Parts hold picture handles (`img_3`), never file paths: `parts_json` isn't stored
//! relative to the library, so a path in it would break when the library moves. Files are
//! listed in `chat_message_assets`, whose paths go through `DataRoot`.

use crate::blueprints::CommercialUse;
use crate::chat::agent::conversation::{AssistantTurn, ToolCall, Turn};
use crate::chat::agent::parse::AgentReply;
use crate::chat::choice::blueprint::Terms;
use serde::{Deserialize, Serialize};
use specta::Type;

/// One part of a chat message. As JSON: `{"type": "reply", …}`, with the part's fields
/// beside the tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ChatPart {
    /// On a user message: it answers a licence question, so Edits may run on this Blueprint.
    Approval(ApprovalPart),
    /// One model answer.
    Reply(ReplyPart),
    /// What came of a tool call, or of an answer that couldn't be used, as sent back to the
    /// model.
    ToolResult(ToolResultPart),
    /// An Edit waits for the user's yes before it moves the picture onto stricter licence
    /// terms. The message that says yes carries `to` as its approved Blueprint.
    Confirm(ConfirmPart),
    /// An upscale needs an upscaler that isn't installed: the chat shows an Install button
    /// for it (#463). Once it is installed, the user asks again.
    InstallUpscaler(InstallUpscalerPart),
}

/// [`ChatPart::Approval`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalPart {
    /// The Blueprint the user said yes to.
    pub blueprint_id: String,
}

/// [`ChatPart::Reply`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReplyPart {
    /// The reply text, without the tool call.
    pub text: String,
    /// The model's reasoning, when it thought first.
    pub reasoning: Option<String>,
    /// The tool it called, if any.
    pub call: Option<ToolCall>,
    /// The answer exactly as the model wrote it, up to its first `</tool_call>`, so the
    /// model reads its own words back.
    pub echo: String,
}

/// [`ChatPart::ToolResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultPart {
    /// The tool, as the model called it; `None` for an answer that couldn't be read at all.
    pub tool: Option<String>,
    /// The Blueprint its job ran on, for a tool that makes pictures with one.
    pub blueprint_id: Option<String>,
    /// It worked.
    pub ok: bool,
    /// The handles of the pictures it made, in order.
    pub images: Vec<String>,
    /// The JSON text the model got in its `<tool_response>`, kept as written.
    pub response: String,
}

/// [`ChatPart::Confirm`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmPart {
    /// The thread's Blueprint.
    pub from: String,
    /// The Blueprint the Edit would run on.
    pub to: String,
    /// `from`'s commercial terms; `None` for the user's own model (a Mine Blueprint with no
    /// licence).
    pub from_terms: Option<CommercialUse>,
    /// `to`'s commercial terms, stricter than `from_terms`.
    pub to_terms: Option<CommercialUse>,
}

/// [`ChatPart::InstallUpscaler`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstallUpscalerPart {
    /// The upscale catalog id to install, as the Catalog's install takes it.
    pub model_id: String,
    /// Its name when the turn ran, for when the catalog no longer lists it.
    pub name: String,
}

impl ChatPart {
    /// The part for the model's `reply`.
    pub(crate) fn reply(reply: &AgentReply) -> Self {
        Self::Reply(ReplyPart {
            text: reply.text.clone(),
            reasoning: reply.reasoning.clone(),
            call: reply.call.clone(),
            echo: reply.echo.clone(),
        })
    }

    /// The part for a licence question about moving from `from` to `to`.
    pub(crate) fn confirm(from: &str, to: &str, from_terms: Terms, to_terms: Terms) -> Self {
        Self::Confirm(ConfirmPart {
            from: from.to_string(),
            to: to.to_string(),
            from_terms: commercial_use(from_terms),
            to_terms: commercial_use(to_terms),
        })
    }
}

/// `terms` as the screens show them: `None` for the user's own model.
fn commercial_use(terms: Terms) -> Option<CommercialUse> {
    match terms {
        Terms::UsersOwn => None,
        Terms::Licensed(terms) => Some(terms),
    }
}

/// Read `parts_json`. Text that can't be read gives no parts, so an old or broken row never
/// stops a thread from loading.
pub(crate) fn parse_parts(json: &str) -> Vec<ChatPart> {
    serde_json::from_str(json).unwrap_or_else(|e| {
        log::warn!("chat message parts unreadable, ignoring them: {e}");
        Vec::new()
    })
}

/// `parts` as stored in `parts_json`.
pub(crate) fn parts_json(parts: &[ChatPart]) -> String {
    serde_json::to_string(parts).unwrap_or_else(|_| "[]".into())
}

/// The Blueprint a user message's parts approved, if any.
pub(crate) fn approved_blueprint(parts: &[ChatPart]) -> Option<String> {
    parts.iter().find_map(|part| match part {
        ChatPart::Approval(approval) => Some(approval.blueprint_id.clone()),
        _ => None,
    })
}

/// The conversation turns an assistant message's `parts` stand for: each answer, and each
/// tool result as a `<tool_response>`. A result whose JSON can't be read goes back as its
/// text.
pub(crate) fn turns_from_parts(parts: &[ChatPart]) -> Vec<Turn> {
    parts
        .iter()
        .filter_map(|part| match part {
            ChatPart::Reply(reply) => Some(Turn::Assistant(AssistantTurn {
                text: reply.text.clone(),
                reasoning: reply.reasoning.clone(),
                call: reply.call.clone(),
                echo: reply.echo.clone(),
            })),
            ChatPart::ToolResult(result) => Some(Turn::ToolResponse(
                serde_json::from_str(&result.response)
                    .unwrap_or_else(|_| serde_json::Value::String(result.response.clone())),
            )),
            ChatPart::Approval(_) | ChatPart::Confirm(_) | ChatPart::InstallUpscaler(_) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parts_round_trip_with_their_tag_and_camel_case_fields() {
        let parts = vec![
            ChatPart::Approval(ApprovalPart {
                blueprint_id: "flux2-klein-9b".into(),
            }),
            ChatPart::Reply(ReplyPart {
                text: "Making a fox.".into(),
                reasoning: None,
                call: Some(ToolCall {
                    name: "generate_image".into(),
                    arguments: vec![("prompt".into(), "a fox".into())],
                }),
                echo: String::new(),
            }),
            ChatPart::ToolResult(ToolResultPart {
                tool: Some("generate_image".into()),
                blueprint_id: Some("z-image-turbo".into()),
                ok: true,
                images: vec!["img_1".into()],
                response: r#"{"ok":true,"new_images":["img_1"]}"#.into(),
            }),
            ChatPart::confirm(
                "z-image-turbo",
                "flux2-klein-9b",
                Terms::UsersOwn,
                Terms::Licensed(CommercialUse::No),
            ),
            ChatPart::InstallUpscaler(InstallUpscalerPart {
                model_id: "4x-nomos2-hq-dat2".into(),
                name: "4x Nomos2 HQ DAT2".into(),
            }),
        ];
        let json = parts_json(&parts);
        assert!(json.contains(r#""type":"toolResult""#), "{json}");
        assert!(
            json.contains(r#"{"type":"installUpscaler","modelId":"4x-nomos2-hq-dat2","#),
            "{json}"
        );
        assert!(json.contains(r#""blueprintId":"z-image-turbo""#), "{json}");
        assert!(json.contains(r#""fromTerms":null"#), "{json}");
        assert_eq!(parse_parts(&json), parts);
        assert_eq!(
            approved_blueprint(&parts).as_deref(),
            Some("flux2-klein-9b")
        );
        assert_eq!(parse_parts("not json"), []);
        assert_eq!(parse_parts("[]"), []);
    }

    #[test]
    fn replies_and_results_become_turns_and_the_rest_do_not() {
        let parts = vec![
            ChatPart::Reply(ReplyPart {
                text: "Making it red.".into(),
                reasoning: Some("One edit.".into()),
                call: None,
                echo: "Making it red.".into(),
            }),
            ChatPart::ToolResult(ToolResultPart {
                tool: None,
                blueprint_id: None,
                ok: false,
                images: Vec::new(),
                response: r#"{"error":"bad","ok":false}"#.into(),
            }),
            ChatPart::confirm("a", "b", Terms::UsersOwn, Terms::UsersOwn),
            ChatPart::InstallUpscaler(InstallUpscalerPart {
                model_id: "u".into(),
                name: "U".into(),
            }),
        ];
        let turns = turns_from_parts(&parts);
        assert_eq!(turns.len(), 2);
        match &turns[0] {
            Turn::Assistant(answer) => {
                assert_eq!(answer.text, "Making it red.");
                assert_eq!(answer.reasoning.as_deref(), Some("One edit."));
            }
            other => panic!("{other:?}"),
        }
        match &turns[1] {
            Turn::ToolResponse(value) => assert_eq!(*value, json!({"error": "bad", "ok": false})),
            other => panic!("{other:?}"),
        }
    }
}
