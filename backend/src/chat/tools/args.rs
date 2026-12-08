//! A tool call's arguments, checked and converted using the tool's schema
//! ([`super::schema`]).
//!
//! The model sends every value as text: a count arrives as `"2"`. [`check`] converts each
//! one by its kind ([`super::schema::ParamKind`]):
//! - `count`: a whole number from 1 to [`COUNT_MAX`];
//! - `refine`, `native` and `upscale`: `true` or `false` (false when left out);
//! - `aspect`: a ratio of [`ASPECTS`] (`16:9`, …) in any usual spelling, or a word for one
//!   (`landscape`, `widescreen`, `phone wallpaper`; see [`Aspect::from_text`]);
//! - `size`: pixels (`1920x1080`), a named size (`1080p`, `4K`), a long side (`2048`) or a
//!   word for the largest size (`higher resolution`; see [`SizeRequest::from_text`]);
//! - `strength`: a number from [`STRENGTH_MIN`] to [`STRENGTH_MAX`] (the queue refuses an
//!   inpaint below [`STRENGTH_MIN`], so the model hears it now and can fix it).
//!
//! Spaces around a value and upper case in a word value are forgiven. A value that doesn't
//! convert, a missing required argument or an unknown tool gives a short error string,
//! which the loop sends back to the model for its one retry. Text values keep their
//! characters as written, braces included: Chat queues with wildcards off.
//!
//! `generate_image` also reads an `aspect` sent as `shape`, the name the tool used before
//! #450, and an `aspect` that is a pixel size (`1920x1080`) as the `size`, so the pixels
//! aren't lost to their ratio. `edit_image` refuses an `aspect` (or `shape`): an Edit keeps the picture's shape,
//! so the model hears to make a new picture at the new shape instead
//! ([`edit_keeps_its_shape`]).
//!
//! [`picture`] resolves a picture handle through the [`HandleTable`].

use super::aspect::{Aspect, ASPECTS};
use super::schema::{Tool, COUNT_MAX, STRENGTH_DEFAULT, STRENGTH_MAX, STRENGTH_MIN};
use super::size::SizeRequest;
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

/// A call's arguments, converted.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToolArgs {
    /// `generate_image`.
    Generate {
        /// What to make.
        prompt: String,
        /// The aspect ratio; `None` keeps the Blueprint's own shape.
        aspect: Option<Aspect>,
        /// The size; `None` keeps the Blueprint's own size (at `aspect`, when given).
        size: Option<SizeRequest>,
        /// How many pictures, 1 to [`COUNT_MAX`]; 1 when the call gave none.
        count: u32,
        /// The user chose to make a very large size at full size; false when the call gave
        /// none.
        native: bool,
        /// Upscale the picture once it is made; false when the call gave none.
        upscale: bool,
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
        Tool::GenerateImage => {
            let mut size = args.optional("size", parse_size)?;
            let aspect = match args.value("aspect").or_else(|| args.unlisted("shape")) {
                Some(text) if size.is_none() && is_pixel_size(text) => {
                    size = Some(parse_size(text)?);
                    None
                }
                Some(text) => Some(parse_aspect(text)?),
                None => None,
            };
            ToolArgs::Generate {
                prompt: args.text("prompt")?,
                aspect,
                size,
                count: args.optional("count", parse_count)?.unwrap_or(1),
                native: args.flag("native")?,
                upscale: args.flag("upscale")?,
            }
        }
        Tool::EditImage => {
            if let Some(aspect) = args.unlisted("aspect").or_else(|| args.unlisted("shape")) {
                return Err(edit_keeps_its_shape(aspect));
            }
            ToolArgs::Edit {
                image: args.text("image")?,
                instruction: args.text("instruction")?,
            }
        }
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
            refine: args.flag("refine")?,
        },
    })
}

impl ToolArgs {
    /// The aspect ratio the call asked for: a `generate_image` call's `aspect`, if any.
    pub(crate) fn aspect(&self) -> Option<Aspect> {
        match self {
            Self::Generate { aspect, .. } => *aspect,
            _ => None,
        }
    }
}

/// What the model hears when it gives `edit_image` an aspect ratio `aspect`. The Edit
/// recipes make the new picture at the source's own shape (each samples at the reference
/// picture's scaled size, `recipe::edit`), so a new picture is the way to a new shape.
pub(crate) fn edit_keeps_its_shape(aspect: &str) -> String {
    format!(
        "edit_image keeps the picture's shape, so it can't make it {aspect}. To change the \
         shape, call generate_image with a prompt that describes the picture and \
         aspect {aspect}, and tell the user in one plain sentence that it is a new picture \
         in that shape."
    )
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

    /// The value of `name`, trimmed, for an argument the schema doesn't list (an old name,
    /// or one the tool refuses); `None` when it is missing or blank.
    fn unlisted(&self, name: &str) -> Option<&str> {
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

    /// Optional `true` / `false` argument `name`; false when it is missing or blank.
    fn flag(&self, name: &str) -> Result<bool, String> {
        self.value(name)
            .map(|value| parse_flag(name, value))
            .transpose()
            .map(|flag| flag.unwrap_or(false))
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

/// `value` of argument `name` as `true` or `false`, in any case.
///
/// # Errors
/// A message for the model, naming `name`, when it is neither.
fn parse_flag(name: &str, value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(bad_value(name, value, "true or false")),
    }
}

/// `value` as an [`Aspect`]: one of [`ASPECTS`] in any usual spelling, or a word for one
/// ([`Aspect::from_text`]).
///
/// # Errors
/// A message for the model, listing the ratios, when it is none of them.
pub(crate) fn parse_aspect(value: &str) -> Result<Aspect, String> {
    Aspect::from_text(value).ok_or_else(|| {
        let ratios: Vec<String> = ASPECTS.iter().map(ToString::to_string).collect();
        bad_value("aspect", value, &format!("one of {}", ratios.join(", ")))
    })
}

/// `value` as a picture size ([`SizeRequest::from_text`]).
///
/// # Errors
/// A message for the model, with examples, when it is none of them.
pub(crate) fn parse_size(value: &str) -> Result<SizeRequest, String> {
    SizeRequest::from_text(value)
}

/// True when `value` is an exact pixel size such as 1920x1080, not a ratio such as 16x9.
fn is_pixel_size(value: &str) -> bool {
    matches!(SizeRequest::from_text(value), Ok(SizeRequest::Exact { .. }))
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
                aspect: None,
                size: None,
                count: 2,
                native: false,
                upscale: false,
            }
        );
    }

    #[test]
    fn native_and_upscale_are_true_or_false() {
        let read = |args: &[(&str, &str)]| match check(&call("generate_image", args)) {
            Ok(ToolArgs::Generate {
                native, upscale, ..
            }) => Ok((native, upscale)),
            Ok(other) => panic!("{other:?}"),
            Err(e) => Err(e),
        };
        assert_eq!(read(&[("prompt", "a fox")]), Ok((false, false)));
        assert_eq!(
            read(&[("prompt", "a fox"), ("size", "4K"), ("native", "true")]),
            Ok((true, false))
        );
        assert_eq!(
            read(&[("prompt", "a fox"), ("size", "2K"), ("upscale", " TRUE ")]),
            Ok((false, true))
        );
        assert_eq!(
            read(&[("prompt", "a fox"), ("native", "yes")]),
            Err("native must be true or false, not \"yes\".".to_string())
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
        assert_eq!(parse_flag("refine", "true"), Ok(true));
        assert_eq!(parse_flag("refine", " False\n"), Ok(false));
        for bad in ["yes", "1", "on", "maybe"] {
            assert_eq!(
                parse_flag("refine", bad),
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
    fn aspect_takes_every_ratio_and_word_and_lists_the_ratios_when_wrong() {
        use crate::chat::tools::aspect::{LANDSCAPE, PORTRAIT, SQUARE, TALL, ULTRA_WIDE, WIDE};
        for aspect in ASPECTS {
            assert_eq!(parse_aspect(&aspect.to_string()), Ok(aspect));
        }
        for (text, aspect) in [
            (" 16:9 ", WIDE),
            ("16x9", WIDE),
            ("Widescreen", WIDE),
            ("phone wallpaper", TALL),
            ("cinematic", ULTRA_WIDE),
            ("square", SQUARE),
            ("Portrait", PORTRAIT),
            (" LANDSCAPE ", LANDSCAPE),
        ] {
            assert_eq!(parse_aspect(text), Ok(aspect), "{text}");
        }
        for bad in ["5:4", "huge", "1.85:1"] {
            assert_eq!(
                parse_aspect(bad),
                Err(format!(
                    "aspect must be one of 1:1, 16:9, 9:16, 4:3, 3:4, 3:2, 2:3, 21:9, 9:21, \
                     not \"{bad}\"."
                ))
            );
        }
        let aspect = |args: &[(&str, &str)]| match check(&call("generate_image", args)).unwrap() {
            ToolArgs::Generate { aspect, .. } => aspect,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            aspect(&[("prompt", "a fox"), ("aspect", "16:9")]),
            Some(WIDE)
        );
        // A blank aspect is no aspect.
        assert_eq!(aspect(&[("prompt", "a fox"), ("aspect", " ")]), None);
        assert_eq!(aspect(&[("prompt", "a fox")]), None);
        // The old name still reads, and `aspect` wins over it.
        assert_eq!(
            aspect(&[("prompt", "a fox"), ("shape", "landscape")]),
            Some(LANDSCAPE)
        );
        assert_eq!(
            aspect(&[("prompt", "a fox"), ("shape", "square"), ("aspect", "9:16")]),
            Some(TALL)
        );
        assert!(check(&call(
            "generate_image",
            &[("prompt", "a fox"), ("shape", "5:4")]
        ))
        .unwrap_err()
        .starts_with("aspect must be one of"));
        assert_eq!(
            check(&call(
                "generate_image",
                &[("prompt", "a fox"), ("aspect", "21:9")]
            ))
            .unwrap()
            .aspect(),
            Some(ULTRA_WIDE)
        );
    }

    #[test]
    fn size_takes_every_form_and_a_pixel_aspect_becomes_the_size() {
        use crate::chat::tools::aspect::{SQUARE, WIDE};
        let read = |args: &[(&str, &str)]| match check(&call("generate_image", args)).unwrap() {
            ToolArgs::Generate { aspect, size, .. } => (aspect, size),
            other => panic!("{other:?}"),
        };
        let exact = |width, height| Some(SizeRequest::Exact { width, height });
        assert_eq!(
            read(&[("prompt", "a man on a balcony"), ("size", "1920x1080")]),
            (None, exact(1920, 1080))
        );
        assert_eq!(
            read(&[("prompt", "a fox"), ("size", "4K"), ("aspect", "9:16")]),
            (
                Some(crate::chat::tools::aspect::TALL),
                Some(SizeRequest::Named {
                    short_side: 2160,
                    name: "4K"
                })
            )
        );
        assert_eq!(
            read(&[("prompt", "a fox"), ("size", "2048 px wide")]),
            (None, Some(SizeRequest::LongSide(2048)))
        );
        assert_eq!(
            read(&[("prompt", "a fox"), ("size", "higher resolution")]),
            (None, Some(SizeRequest::Largest))
        );
        // Both, as the model sent them: the size wins later, when the shapes disagree.
        assert_eq!(
            read(&[
                ("prompt", "a fox"),
                ("size", "1920x1080"),
                ("aspect", "1:1")
            ]),
            (Some(SQUARE), exact(1920, 1080))
        );
        // Pixels sent as the aspect are the size, not just 16:9.
        assert_eq!(
            read(&[("prompt", "a fox"), ("aspect", "1920x1080")]),
            (None, exact(1920, 1080))
        );
        // A ratio stays a ratio.
        assert_eq!(
            read(&[("prompt", "a fox"), ("aspect", "16x9")]),
            (Some(WIDE), None)
        );
        // A blank size is no size; a bad one is the model's to fix.
        assert_eq!(read(&[("prompt", "a fox"), ("size", " ")]), (None, None));
        let err = check(&call(
            "generate_image",
            &[("prompt", "a fox"), ("size", "enormous")],
        ))
        .unwrap_err();
        assert!(
            err.starts_with("size must be pixels such as 1920x1080"),
            "{err}"
        );
    }

    #[test]
    fn edit_image_refuses_an_aspect_and_says_to_make_a_new_picture() {
        for name in ["aspect", "shape"] {
            let err = check(&call(
                "edit_image",
                &[
                    ("image", "img_1"),
                    ("instruction", "make it wider"),
                    (name, " 16:9 "),
                ],
            ))
            .unwrap_err();
            assert_eq!(
                err,
                "edit_image keeps the picture's shape, so it can't make it 16:9. To change the \
                 shape, call generate_image with a prompt that describes the picture and \
                 aspect 16:9, and tell the user in one plain sentence that it is a new picture \
                 in that shape."
            );
        }
        // Without one, an Edit is as before, and asks for no aspect.
        let args = check(&call(
            "edit_image",
            &[
                ("image", "img_1"),
                ("instruction", "make it red"),
                ("aspect", ""),
            ],
        ))
        .unwrap();
        assert_eq!(args.aspect(), None);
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
