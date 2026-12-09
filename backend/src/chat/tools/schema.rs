//! The five v1 tools as the model sees them: each tool's name, what it does, and its
//! arguments (spec #391, section 5). [`tool_schemas`] writes them as the JSON Schemas the
//! system prompt's tools block lists; [`super::args`] checks a call against the same table,
//! so the two can't drift apart.
//!
//! Arguments are kept minimal, as in the spec's table. `edit_image`'s text is called
//! `instruction`, as in the spec (the raw-mode gate's test schema called it `prompt`; the
//! parser never checks names, so the gate's answers still parse). `inpaint` takes an
//! optional `strength` (settled item 12): it repaints the area fully by default, and the
//! model passes about 0.6 when the user asks for a subtle change ("slightly", "a bit").
//! `generate_image` takes an optional `aspect` whose enum lists every ratio of
//! [`ASPECTS`] (#450), so the model never thinks it can't make 16:9; `edit_image` says it
//! keeps the picture's shape. It also takes an optional `size` (#463), so it can make the
//! resolution the user asks for ([`super::size`]); without one, the Blueprint's usual size.
//! Its optional `native` and `upscale` flags (#468) carry the user's choice for a very large
//! size: made at full size, or made smaller and then upscaled to exactly `size` (#472).

use super::aspect::ASPECTS;
use crate::chat::agent::conversation::ToolSchema;
use crate::recipe::IMG2IMG_DENOISE_MIN;
use serde_json::Value;

/// The most pictures one `generate_image` call makes. The queue takes up to
/// [`crate::generate::BATCH_MAX`]; Chat asks for fewer, since each one takes GPU time.
pub(crate) const COUNT_MAX: u32 = 4;

/// The inpaint strength when the call gives none: repaint the area fully.
pub(crate) const STRENGTH_DEFAULT: f64 = 1.0;

/// The lowest inpaint strength: the queue refuses less ([`IMG2IMG_DENOISE_MIN`]).
pub(crate) const STRENGTH_MIN: f64 = IMG2IMG_DENOISE_MIN;

/// The highest inpaint strength.
pub(crate) const STRENGTH_MAX: f64 = 1.0;

/// One of the five v1 tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    /// `generate_image`: makes new pictures from words.
    GenerateImage,
    /// `edit_image`: changes a picture as told.
    EditImage,
    /// `inpaint`: repaints one named area.
    Inpaint,
    /// `remove_background`: cuts out the main subject.
    RemoveBackground,
    /// `upscale`: makes a picture bigger.
    Upscale,
}

impl Tool {
    /// Every tool, in the order the tools block lists them.
    pub(crate) const ALL: [Self; 5] = [
        Self::GenerateImage,
        Self::EditImage,
        Self::Inpaint,
        Self::RemoveBackground,
        Self::Upscale,
    ];

    /// The tool's name, as the model writes it in `<function=NAME>`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::GenerateImage => "generate_image",
            Self::EditImage => "edit_image",
            Self::Inpaint => "inpaint",
            Self::RemoveBackground => "remove_background",
            Self::Upscale => "upscale",
        }
    }

    /// The tool called `name` (surrounding spaces ignored), if there is one.
    pub(crate) fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::ALL.into_iter().find(|tool| tool.name() == name)
    }

    /// What the tool does, in a sentence the model reads.
    fn description(self) -> &'static str {
        match self {
            Self::GenerateImage => {
                "Make new pictures from a description, in any of the listed aspect ratios, at \
                 the Blueprint's usual size or the size the user asks for."
            }
            Self::EditImage => {
                "Change a picture the way the user asks. The picture keeps its shape."
            }
            Self::Inpaint => "Repaint one named area of a picture, leaving the rest as it is.",
            Self::RemoveBackground => {
                "Cut out the main subject of a picture on a transparent background."
            }
            Self::Upscale => "Make a picture bigger, and optionally add fine detail.",
        }
    }

    /// The tool's arguments, in the order the schema lists them.
    pub(crate) fn params(self) -> &'static [Param] {
        match self {
            Self::GenerateImage => GENERATE_IMAGE_PARAMS,
            Self::EditImage => EDIT_IMAGE_PARAMS,
            Self::Inpaint => INPAINT_PARAMS,
            Self::RemoveBackground => REMOVE_BACKGROUND_PARAMS,
            Self::Upscale => UPSCALE_PARAMS,
        }
    }
}

/// `generate_image`'s arguments.
const GENERATE_IMAGE_PARAMS: &[Param] = &[
    Param::required(
        "prompt",
        ParamKind::Text,
        "What to make: a prompt written for the chat's Blueprint.",
    ),
    Param::optional(
        "aspect",
        ParamKind::Aspect,
        "The picture's aspect ratio, width:height, such as 16:9 for widescreen, 9:16 for a \
         phone wallpaper, 21:9 for cinematic, 4:3 or 3:2 for landscape, 3:4 or 2:3 for \
         portrait, 1:1 for square. Leave it out when the user asks for no shape: the picture \
         then has the Blueprint's usual size.",
    ),
    Param::optional(
        "size",
        ParamKind::Size,
        "The picture's size, only when the user asks for one: pixels such as 1920x1080, a \
         named size such as 720p, 1080p, 1440p or 4K, a long side such as 2048, or largest \
         for the biggest the Blueprint makes (higher resolution, larger, max). Leave it out \
         otherwise: the picture then has the Blueprint's usual size.",
    ),
    Param::optional(
        "count",
        ParamKind::Count,
        "How many pictures to make: 1 unless the user asks for more.",
    ),
    Param::optional(
        "native",
        ParamKind::Bool,
        "true only when the user chose to make a very large size, such as 4K, at full size \
         without upscaling. False by default.",
    ),
    Param::optional(
        "upscale",
        ParamKind::Bool,
        "true to make the picture smaller, then upscale it to exactly size, when the user \
         chose that, such as 2K then upscaled to 4K (size 4K). False by default.",
    ),
];

/// `edit_image`'s arguments.
const EDIT_IMAGE_PARAMS: &[Param] = &[
    Param::required("image", ParamKind::Image, IMAGE_TO_CHANGE),
    Param::required(
        "instruction",
        ParamKind::Text,
        "Every change to make, in one plain instruction.",
    ),
];

/// `inpaint`'s arguments.
const INPAINT_PARAMS: &[Param] = &[
    Param::required("image", ParamKind::Image, IMAGE_TO_CHANGE),
    Param::required(
        "area",
        ParamKind::Text,
        "The area to repaint, named in a few words, such as the sky.",
    ),
    Param::required(
        "prompt",
        ParamKind::Text,
        "What the area should show instead.",
    ),
    Param::optional(
        "strength",
        ParamKind::Strength,
        "How much to repaint: 1 replaces the area fully (the default); about 0.6 for a \
         subtle change, such as slightly or a bit.",
    ),
];

/// `remove_background`'s arguments.
const REMOVE_BACKGROUND_PARAMS: &[Param] = &[Param::required(
    "image",
    ParamKind::Image,
    "Handle of the picture to cut out, such as img_1.",
)];

/// `upscale`'s arguments.
const UPSCALE_PARAMS: &[Param] = &[
    Param::required(
        "image",
        ParamKind::Image,
        "Handle of the picture to make bigger, such as img_1.",
    ),
    Param::optional(
        "refine",
        ParamKind::Bool,
        "true to also add fine detail as it grows. False by default.",
    ),
];

/// The description of an `image` argument for a tool that changes the picture.
const IMAGE_TO_CHANGE: &str = "Handle of the picture to change, such as img_1.";

/// One argument of a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Param {
    /// The name the model writes in `<parameter=NAME>`.
    pub(crate) name: &'static str,
    /// What kind of value it takes.
    pub(crate) kind: ParamKind,
    /// True when a call without it is refused.
    pub(crate) required: bool,
    /// What it is, in a sentence the model reads.
    description: &'static str,
}

impl Param {
    /// An argument every call must give.
    const fn required(name: &'static str, kind: ParamKind, description: &'static str) -> Self {
        Self {
            name,
            kind,
            required: true,
            description,
        }
    }

    /// An argument a call may leave out.
    const fn optional(name: &'static str, kind: ParamKind, description: &'static str) -> Self {
        Self {
            name,
            kind,
            required: false,
            description,
        }
    }
}

/// The kind of value an argument takes. The model sends every value as text;
/// [`super::args`] converts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParamKind {
    /// Free text: a prompt, an instruction or an area's name.
    Text,
    /// A picture handle (`img_1`, …).
    Image,
    /// A whole number of pictures, 1 to [`COUNT_MAX`].
    Count,
    /// `true` or `false`.
    Bool,
    /// An aspect ratio of [`ASPECTS`], such as `16:9`.
    Aspect,
    /// A picture size, such as `1920x1080`, `1080p` or `largest`
    /// ([`super::size::SizeRequest`]).
    Size,
    /// A number from [`STRENGTH_MIN`] to [`STRENGTH_MAX`].
    Strength,
}

impl ParamKind {
    /// The JSON Schema keys after `description`, as JSON text (each with a leading comma),
    /// in the order they are listed.
    fn schema_keys(self) -> String {
        match self {
            Self::Text | Self::Image | Self::Size => String::new(),
            Self::Count => format!(r#","minimum":1,"maximum":{COUNT_MAX}"#),
            Self::Bool => String::new(),
            Self::Aspect => {
                let ratios: Vec<String> = ASPECTS
                    .iter()
                    .map(|aspect| Value::from(aspect.to_string()).to_string())
                    .collect();
                format!(r#","enum":[{}]"#, ratios.join(","))
            }
            Self::Strength => format!(r#","minimum":{STRENGTH_MIN},"maximum":{STRENGTH_MAX}"#),
        }
    }

    /// The JSON Schema `type`.
    fn json_type(self) -> &'static str {
        match self {
            Self::Text | Self::Image | Self::Aspect | Self::Size => "string",
            Self::Count => "integer",
            Self::Bool => "boolean",
            Self::Strength => "number",
        }
    }
}

/// `tool`'s argument schema as compact JSON text, with its keys in a fixed order:
/// `{"type":"object","properties":{…},"required":[…]}`.
fn parameters_json(tool: Tool) -> String {
    let params = tool.params();
    let properties = params
        .iter()
        .map(|param| {
            format!(
                r#"{}:{{"type":"{}","description":{}{}}}"#,
                Value::from(param.name),
                param.kind.json_type(),
                Value::from(param.description),
                param.kind.schema_keys(),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let required = params
        .iter()
        .filter(|param| param.required)
        .map(|param| Value::from(param.name).to_string())
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"type":"object","properties":{{{properties}}},"required":[{required}]}}"#)
}

/// The five v1 tools' schemas, in [`Tool::ALL`] order, for the system prompt's tools block.
pub(crate) fn tool_schemas() -> Vec<ToolSchema> {
    Tool::ALL
        .into_iter()
        .map(|tool| {
            ToolSchema::new(tool.name(), tool.description(), &parameters_json(tool))
                .expect("the tool schemas are built as valid JSON")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::agent::conversation::Conversation;
    use crate::chat::agent::render::render;

    fn schema(tool: Tool) -> Value {
        serde_json::from_str(&parameters_json(tool)).unwrap()
    }

    #[test]
    fn the_five_tools_are_listed_in_order_with_valid_schemas() {
        let schemas = tool_schemas();
        let names: Vec<&str> = schemas.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "generate_image",
                "edit_image",
                "inpaint",
                "remove_background",
                "upscale"
            ]
        );
        for tool in Tool::ALL {
            let schema = schema(tool);
            assert_eq!(schema["type"], "object");
            assert_eq!(Tool::parse(tool.name()), Some(tool));
        }
        assert_eq!(Tool::parse(" upscale "), Some(Tool::Upscale));
        assert_eq!(Tool::parse("vary_image"), None);
    }

    #[test]
    fn each_tool_takes_the_minimal_arguments_of_the_spec() {
        let keys = |tool: Tool| -> (Vec<String>, Vec<String>) {
            let schema = schema(tool);
            let properties = schema["properties"].as_object().unwrap();
            let required = schema["required"].as_array().unwrap();
            (
                properties.keys().cloned().collect(),
                required
                    .iter()
                    .map(|v| v.as_str().unwrap().to_string())
                    .collect(),
            )
        };
        let (all, required) = keys(Tool::GenerateImage);
        assert_eq!(all.len(), 6);
        assert!(["prompt", "aspect", "size", "count", "native", "upscale"]
            .iter()
            .all(|k| all.contains(&k.to_string())));
        assert_eq!(required, ["prompt"]);
        // edit_image's text is the spec's `instruction`, not the gate's `prompt`.
        assert_eq!(keys(Tool::EditImage).1, ["image", "instruction"]);
        assert_eq!(keys(Tool::Inpaint).1, ["image", "area", "prompt"]);
        assert_eq!(keys(Tool::RemoveBackground).1, ["image"]);
        assert_eq!(keys(Tool::Upscale).1, ["image"]);
    }

    #[test]
    fn value_kinds_carry_their_limits() {
        let generate = schema(Tool::GenerateImage);
        assert_eq!(generate["properties"]["count"]["type"], "integer");
        assert_eq!(generate["properties"]["count"]["maximum"], 4);
        // Every ratio is listed, so the model knows it can make 16:9.
        let aspect = &generate["properties"]["aspect"];
        assert_eq!(aspect["type"], "string");
        assert_eq!(
            aspect["enum"],
            serde_json::json!(["1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3", "21:9", "9:21"])
        );
        let description = aspect["description"].as_str().unwrap();
        for word in ["16:9", "widescreen", "portrait", "Leave it out"] {
            assert!(description.contains(word), "{word}: {description}");
        }
        // The size takes what people say, and is left out by default.
        let size = &generate["properties"]["size"];
        assert_eq!(size["type"], "string");
        assert!(size.get("enum").is_none());
        let description = size["description"].as_str().unwrap();
        for word in [
            "1920x1080",
            "1080p",
            "4K",
            "2048",
            "largest",
            "higher resolution",
            "Leave it out",
        ] {
            assert!(description.contains(word), "{word}: {description}");
        }
        assert!(Tool::GenerateImage
            .description()
            .contains("the Blueprint's usual size or the size the user asks for"));
        // An Edit says it keeps the shape.
        assert!(Tool::EditImage.description().contains("keeps its shape"));
        assert!(schema(Tool::EditImage)["properties"]
            .get("aspect")
            .is_none());
        let inpaint = schema(Tool::Inpaint);
        assert_eq!(inpaint["properties"]["strength"]["type"], "number");
        assert_eq!(inpaint["properties"]["strength"]["maximum"], 1.0);
        assert_eq!(
            schema(Tool::Upscale)["properties"]["refine"]["type"],
            "boolean"
        );
        // How to make a very large size is the user's choice, passed as a flag.
        for flag in ["native", "upscale"] {
            assert_eq!(generate["properties"][flag]["type"], "boolean", "{flag}");
        }
    }

    #[test]
    fn descriptions_have_no_stray_spaces() {
        for tool in Tool::ALL {
            let texts = std::iter::once(tool.description())
                .chain(tool.params().iter().map(|param| param.description));
            for text in texts {
                assert!(
                    !text.contains("  ") && text.trim() == text,
                    "{}: {text:?}",
                    tool.name()
                );
            }
        }
    }

    #[test]
    fn no_description_sends_the_user_off_to_install_something() {
        // A missing model is the Install card's job (#476): the result says so, never the
        // tool's own words.
        for tool in Tool::ALL {
            let texts = std::iter::once(tool.description())
                .chain(tool.params().iter().map(|param| param.description));
            for text in texts {
                let lower = text.to_lowercase();
                for never in ["install", "models library", "catalog", "download"] {
                    assert!(!lower.contains(never), "{}: {text:?}", tool.name());
                }
            }
        }
    }

    #[test]
    fn the_tools_block_lists_them_as_the_chat_template_does() {
        let conversation = Conversation {
            tools: tool_schemas(),
            ..Conversation::default()
        };
        let text = render(&conversation, false);
        assert!(text.contains(
            r#"{"type": "function", "function": {"name": "edit_image", "description": "Change a picture the way the user asks. The picture keeps its shape.", "parameters": {"type": "object", "properties": {"image": {"type": "string""#
        ));
        assert!(text.contains(r#""required": ["image", "instruction"]"#));
    }
}
