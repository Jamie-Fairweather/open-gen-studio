//! A tool call's arguments, checked and converted using the tool's schema
//! ([`super::schema`]).
//!
//! The model sends every value as text: a count arrives as `"2"`. [`check`] converts each
//! one by its kind ([`super::schema::ParamKind`]):
//! - `count`: a whole number from 1 to [`COUNT_MAX`];
//! - `refine`: `true` or `false`;
//! - `shape`: `square`, `portrait` or `landscape`;
//! - `strength`: a number from [`STRENGTH_MIN`] to [`STRENGTH_MAX`] (the queue refuses an
//!   inpaint below [`STRENGTH_MIN`], so the model hears it now and can fix it).
//!
//! Spaces around a value and upper case in a word value are forgiven. A value that doesn't
//! convert, a missing required argument or an unknown tool gives a short error string,
//! which the loop sends back to the model for its one retry. Text values keep their
//! characters as written, braces included: Chat queues with wildcards off.
//!
//! [`picture`] resolves a picture handle through the [`HandleTable`].

use super::schema::{Tool, COUNT_MAX, STRENGTH_DEFAULT, STRENGTH_MAX, STRENGTH_MIN};
use super::{Stop, ToolResult};
use crate::chat::agent::conversation::ToolCall;
use crate::chat::agent::handles::{HandleTable, PictureRef, PictureTool};

/// What `remove_background` and `upscale` say about a picture the user dropped or pasted
/// into the chat: their jobs load the source by its Gallery id.
pub(crate) const GALLERY_ONLY: &str =
    "This works on pictures in your Gallery. Edit or generate from it first.";

/// What a tool says about a picture that was deleted: it keeps its handle, but there is
/// nothing left to work on.
pub(crate) const PICTURE_DELETED: &str =
    "That picture was deleted, so it can't be used. Pick another picture or make a new one.";

/// The shape `generate_image` makes its pictures in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// 1:1.
    Square,
    /// 3:4, taller than wide.
    Portrait,
    /// 4:3, wider than tall.
    Landscape,
}

/// A call's arguments, converted.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToolArgs {
    /// `generate_image`.
    Generate {
        /// What to make.
        prompt: String,
        /// The shape; `None` keeps the Blueprint's own size.
        shape: Option<Shape>,
        /// How many pictures, 1 to [`COUNT_MAX`]; 1 when the call gave none.
        count: u32,
    },
    /// `edit_image`.
    Edit {
        /// The picture's handle.
        image: String,
        /// What to change.
        instruction: String,
    },
    /// `inpaint`.
    Inpaint {
        /// The picture's handle.
        image: String,
        /// The area to repaint, as Select by name reads it.
        area: String,
        /// What the area should show.
        prompt: String,
        /// How much to repaint (the job's denoise); [`STRENGTH_DEFAULT`] when the call gave
        /// none.
        strength: f64,
    },
    /// `remove_background`.
    RemoveBackground {
        /// The picture's handle.
        image: String,
    },
    /// `upscale`.
    Upscale {
        /// The picture's handle.
        image: String,
        /// Re-detail with Ultimate SD Upscale; false when the call gave none.
        refine: bool,
    },
}

/// `call`'s arguments, checked against its tool's schema and converted.
///
/// # Errors
/// A short message for the model's retry: the tool is unknown, a required argument is
/// missing or empty, or a value doesn't convert. Arguments the schema doesn't name are
/// ignored.
pub(crate) fn check(call: &ToolCall) -> Result<ToolArgs, String> {
    let tool = Tool::parse(&call.name).ok_or_else(|| unknown_tool(&call.name))?;
    let args = Reader { tool, call };
    Ok(match tool {
        Tool::GenerateImage => ToolArgs::Generate {
            prompt: args.text("prompt")?,
            shape: args.optional("shape", parse_shape)?,
            count: args.optional("count", parse_count)?.unwrap_or(1),
        },
        Tool::EditImage => ToolArgs::Edit {
            image: args.text("image")?,
            instruction: args.text("instruction")?,
        },
        Tool::Inpaint => ToolArgs::Inpaint {
            image: args.text("image")?,
            area: args.text("area")?,
            prompt: args.text("prompt")?,
            strength: args
                .optional("strength", parse_strength)?
                .unwrap_or(STRENGTH_DEFAULT),
        },
        Tool::RemoveBackground => ToolArgs::RemoveBackground {
            image: args.text("image")?,
        },
        Tool::Upscale => ToolArgs::Upscale {
            image: args.text("image")?,
            refine: args.optional("refine", parse_bool)?.unwrap_or(false),
        },
    })
}

/// What the model hears for a tool `name` that isn't one of the five.
fn unknown_tool(name: &str) -> String {
    let names: Vec<&str> = Tool::ALL.iter().map(|tool| tool.name()).collect();
    format!(
        "There is no tool called \"{}\". The tools are {}.",
        name.trim(),
        names.join(", ")
    )
}

/// Reads one call's arguments by name, using its tool's schema.
struct Reader<'a> {
    /// The tool called.
    tool: Tool,
    /// The call.
    call: &'a ToolCall,
}

impl Reader<'_> {
    /// The value of `name`, trimmed; `None` when it is missing or blank.
    fn value(&self, name: &str) -> Option<&str> {
        debug_assert!(
            self.tool.params().iter().any(|p| p.name == name),
            "{} has no argument {name}",
            self.tool.name()
        );
        self.call
            .arg(name)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    /// The text of required argument `name`.
    fn text(&self, name: &str) -> Result<String, String> {
        self.value(name).map(str::to_string).ok_or_else(|| {
            format!(
                "{} needs {name}. Call it again with a <parameter={name}>.",
                self.tool.name()
            )
        })
    }

    /// Optional argument `name`, converted by `parse`; `None` when it is missing or blank.
    fn optional<T>(
        &self,
        name: &str,
        parse: fn(&str) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        self.value(name).map(parse).transpose()
    }
}

/// `value` as a picture count: a whole number from 1 to [`COUNT_MAX`].
///
/// # Errors
/// A message for the model when it isn't one.
pub(crate) fn parse_count(value: &str) -> Result<u32, String> {
    value
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|count| (1..=COUNT_MAX).contains(count))
        .ok_or_else(|| {
            bad_value(
                "count",
                value,
                &format!("a whole number from 1 to {COUNT_MAX}"),
            )
        })
}

/// `value` as `true` or `false`, in any case.
///
/// # Errors
/// A message for the model when it is neither.
pub(crate) fn parse_bool(value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(bad_value("refine", value, "true or false")),
    }
}

/// `value` as a [`Shape`]: `square`, `portrait` or `landscape`, in any case.
///
/// # Errors
/// A message for the model when it is none of them.
pub(crate) fn parse_shape(value: &str) -> Result<Shape, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "square" => Ok(Shape::Square),
        "portrait" => Ok(Shape::Portrait),
        "landscape" => Ok(Shape::Landscape),
        _ => Err(bad_value("shape", value, "square, portrait or landscape")),
    }
}

/// `value` as an inpaint strength: a number from [`STRENGTH_MIN`] to [`STRENGTH_MAX`].
///
/// # Errors
/// A message for the model when it isn't one.
pub(crate) fn parse_strength(value: &str) -> Result<f64, String> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|strength| (STRENGTH_MIN..=STRENGTH_MAX).contains(strength))
        .ok_or_else(|| {
            bad_value(
                "strength",
                value,
                &format!("a number from {STRENGTH_MIN} to {STRENGTH_MAX}"),
            )
        })
}

/// What the model hears when argument `name` got `value` and needs `want`.
fn bad_value(name: &str, value: &str, want: &str) -> String {
    format!("{name} must be {want}, not \"{}\".", value.trim())
}

/// The picture behind `handle` for `tool`.
///
/// # Errors
/// [`Stop::Retry`] when there is no such handle, so the model can pick one it has.
/// [`Stop::Result`] with [`PICTURE_DELETED`] when the picture was deleted, or with
/// [`GALLERY_ONLY`] when `tool` doesn't take that picture: one the user dropped in, for
/// `remove_background` or `upscale`.
pub(crate) fn picture<'a>(
    handles: &'a HandleTable,
    handle: &str,
    tool: PictureTool,
) -> Result<&'a PictureRef, Stop> {
    let Some(entry) = handles.get(handle) else {
        let known: Vec<&str> = handles.iter().map(|e| e.handle.as_str()).collect();
        return Err(Stop::Retry(if known.is_empty() {
            format!(
                "There is no picture {}: this chat has no pictures yet.",
                handle.trim()
            )
        } else {
            format!(
                "There is no picture {}. The pictures are {}.",
                handle.trim(),
                known.join(", ")
            )
        }));
    };
    if entry.picture.is_deleted() {
        return Err(Stop::message(PICTURE_DELETED));
    }
    if !handles.accepts(&entry.handle, tool) {
        return Err(Stop::Result(ToolResult::Message(GALLERY_ONLY.into())));
    }
    Ok(&entry.picture)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn call(name: &str, args: &[(&str, &str)]) -> ToolCall {
        ToolCall {
            name: name.into(),
            arguments: args
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    #[test]
    fn the_gate_count_of_text_two_becomes_two() {
        // X5: the model sent `count` as "2".
        let args = check(&call(
            "generate_image",
            &[("prompt", "a fox in the snow"), ("count", "2")],
        ))
        .unwrap();
        assert_eq!(
            args,
            ToolArgs::Generate {
                prompt: "a fox in the snow".into(),
                shape: None,
                count: 2,
            }
        );
    }

    #[test]
    fn a_count_that_is_not_one_to_four_is_a_retry_error() {
        for bad in ["two", "9", "0", "-1", "2.5", "1e1"] {
            let err = check(&call(
                "generate_image",
                &[("prompt", "a fox"), ("count", bad)],
            ))
            .unwrap_err();
            assert_eq!(
                err,
                format!("count must be a whole number from 1 to 4, not \"{bad}\".")
            );
        }
        assert_eq!(parse_count(" 4 "), Ok(4));
        assert_eq!(parse_count("1"), Ok(1));
        // No count makes one picture.
        match check(&call("generate_image", &[("prompt", "a fox")])).unwrap() {
            ToolArgs::Generate { count, .. } => assert_eq!(count, 1),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn refine_converts_true_and_false_only() {
        assert_eq!(parse_bool("true"), Ok(true));
        assert_eq!(parse_bool(" False\n"), Ok(false));
        for bad in ["yes", "1", "on", "maybe"] {
            assert_eq!(
                parse_bool(bad),
                Err(format!("refine must be true or false, not \"{bad}\"."))
            );
        }
        let args = check(&call("upscale", &[("image", "img_1"), ("refine", "true")])).unwrap();
        assert_eq!(
            args,
            ToolArgs::Upscale {
                image: "img_1".into(),
                refine: true
            }
        );
        let args = check(&call("upscale", &[("image", "img_1")])).unwrap();
        assert_eq!(
            args,
            ToolArgs::Upscale {
                image: "img_1".into(),
                refine: false
            }
        );
    }

    #[test]
    fn shape_converts_the_three_shapes_only() {
        assert_eq!(parse_shape("square"), Ok(Shape::Square));
        assert_eq!(parse_shape("Portrait"), Ok(Shape::Portrait));
        assert_eq!(parse_shape(" LANDSCAPE "), Ok(Shape::Landscape));
        for bad in ["wide", "16:9", "tall"] {
            assert_eq!(
                parse_shape(bad),
                Err(format!(
                    "shape must be square, portrait or landscape, not \"{bad}\"."
                ))
            );
        }
        // A blank shape is no shape.
        match check(&call(
            "generate_image",
            &[("prompt", "a fox"), ("shape", " ")],
        ))
        .unwrap()
        {
            ToolArgs::Generate { shape, .. } => assert_eq!(shape, None),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn strength_converts_a_number_in_range_and_defaults_to_one() {
        assert_eq!(parse_strength("0.6"), Ok(0.6));
        assert_eq!(parse_strength("1"), Ok(1.0));
        assert_eq!(parse_strength("0.05"), Ok(0.05));
        for bad in ["0", "1.5", "-0.2", "slightly", "NaN", "inf"] {
            assert_eq!(
                parse_strength(bad),
                Err(format!(
                    "strength must be a number from 0.05 to 1, not \"{bad}\"."
                ))
            );
        }
        let args = check(&call(
            "inpaint",
            &[("image", "img_1"), ("area", "the sky"), ("prompt", "storm")],
        ))
        .unwrap();
        assert_eq!(
            args,
            ToolArgs::Inpaint {
                image: "img_1".into(),
                area: "the sky".into(),
                prompt: "storm".into(),
                strength: 1.0,
            }
        );
    }

    #[test]
    fn a_missing_or_blank_required_argument_is_a_retry_error() {
        assert_eq!(
            check(&call("edit_image", &[("image", "img_1")])).unwrap_err(),
            "edit_image needs instruction. Call it again with a <parameter=instruction>."
        );
        // The gate's schema called it `prompt`: that name isn't edit_image's.
        assert!(check(&call(
            "edit_image",
            &[("image", "img_1"), ("prompt", "make it red")]
        ))
        .unwrap_err()
        .contains("needs instruction"));
        assert!(check(&call("generate_image", &[("prompt", "  \n")]))
            .unwrap_err()
            .contains("generate_image needs prompt"));
        assert!(check(&call("upscale", &[]))
            .unwrap_err()
            .contains("upscale needs image"));
    }

    #[test]
    fn an_unknown_tool_is_a_retry_error_naming_the_real_ones() {
        assert_eq!(
            check(&call("vary_image", &[("image", "img_1")])).unwrap_err(),
            "There is no tool called \"vary_image\". The tools are generate_image, edit_image, \
             inpaint, remove_background, upscale."
        );
    }

    #[test]
    fn text_keeps_its_braces_and_extra_arguments_are_ignored() {
        let args = check(&call(
            "generate_image",
            &[("prompt", " a {red|blue} fox, {\"k\": 1} "), ("style", "x")],
        ))
        .unwrap();
        match args {
            ToolArgs::Generate { prompt, .. } => assert_eq!(prompt, "a {red|blue} fox, {\"k\": 1}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn handles_resolve_through_the_table_and_uploads_are_gallery_only_refusals() {
        let mut handles = HandleTable::new();
        handles.add(PictureRef::ChatAsset(PathBuf::from("C:/chat/in.png")));
        handles.add(PictureRef::Gallery("g-2".into()));

        assert_eq!(
            picture(&handles, "img_2", PictureTool::Upscale).unwrap(),
            &PictureRef::Gallery("g-2".into())
        );
        assert_eq!(
            picture(&handles, " img_1 ", PictureTool::EditImage).unwrap(),
            &PictureRef::ChatAsset(PathBuf::from("C:/chat/in.png"))
        );
        for tool in [PictureTool::RemoveBackground, PictureTool::Upscale] {
            match picture(&handles, "img_1", tool) {
                Err(Stop::Result(ToolResult::Message(msg))) => assert_eq!(
                    msg,
                    "This works on pictures in your Gallery. Edit or generate from it first."
                ),
                other => panic!("{other:?}"),
            }
        }
        match picture(&handles, "img_9", PictureTool::EditImage) {
            Err(Stop::Retry(msg)) => {
                assert_eq!(
                    msg,
                    "There is no picture img_9. The pictures are img_1, img_2."
                )
            }
            other => panic!("{other:?}"),
        }
        match picture(&HandleTable::new(), "img_1", PictureTool::EditImage) {
            Err(Stop::Retry(msg)) => assert!(msg.contains("no pictures yet"), "{msg}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_deleted_picture_says_so_for_every_tool() {
        let mut handles = HandleTable::new();
        handles.add(PictureRef::Deleted("gallery:g-1".into()));
        for tool in PictureTool::ALL {
            assert_eq!(
                picture(&handles, "img_1", tool),
                Err(Stop::message(PICTURE_DELETED)),
                "{}",
                tool.name()
            );
        }
    }
}
