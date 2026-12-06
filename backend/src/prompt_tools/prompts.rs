//! Target dialect hints and custom/enhance prompt strings.

use super::sections::{json_key_list, structured_section_lines};
use super::types::{ImageInput, ImageSetMode, PromptFormat, PromptTarget};

pub(crate) fn target_dialect_hint(target: PromptTarget) -> &'static str {
    match target {
        PromptTarget::Auto => "",
        PromptTarget::Flux => {
            " Optimize for Flux: natural prose, cinematography, lighting, and materials. Avoid quality-tag spam (masterpiece, 8k)."
        }
        PromptTarget::StableDiffusion => {
            " Optimize for Stable Diffusion / SDXL: comma-separated tags and quality boosters are welcome."
        }
        PromptTarget::Ideogram => {
            " Optimize for Ideogram: clear subject and style; note any text that should appear in the image."
        }
        PromptTarget::QwenImage => {
            " Optimize for Qwen-Image: natural-language description with clear subject, style, \
composition, and lighting; avoid SD quality-tag spam (masterpiece, 8k, best quality)."
        }
        PromptTarget::ZImageKrea => {
            " Optimize for Z-Image / Krea turbo models: concise medium-length prose with strong \
subject focus; keep depth order (foreground vs behind) and distinctive lighting/capture feel \
(flash, grain, hard shadows) - layout and feel matter as much as the subject."
        }
    }
}

/// Chat's prompt-writing guidance for Blueprints whose prompts suit `target`: the same
/// per-family hint Prompt Enhance and Image to Prompt add ([`target_dialect_hint`]), without
/// its leading space. `None` for [`PromptTarget::Auto`], which has no family.
pub(crate) fn family_guidance(target: PromptTarget) -> Option<&'static str> {
    Some(target_dialect_hint(target).trim()).filter(|hint| !hint.is_empty())
}

/// Checklist so captions are dense enough to recreate the image as closely as text allows.
fn recreation_detail_instruction() -> &'static str {
    "Goal: a prompt that could recreate this image as closely as possible - same subject, same \
spatial layout (what is in front of what), same camera perspective, and same photographic feel. \
Stick to visible details; never invent unread names, brands, or props.\n\
Cover all of the following when present:\n\
1) Medium & capture character - photo / illustration / anime / 3D / painting; and for photos, \
name the capture look when it is distinctive: on-camera flash snapshot, film grain, phone camera, \
studio strobe, candid point-and-shoot, polished DSLR, CGI-clean, etc. When the look evokes a \
specific era or format, say so (e.g. Polaroid / Instax, disposable camera, early-2000s digicam flash, \
1990s point-and-shoot film, vintage slide film, modern mirrorless). Mention visible grain, noise, \
color cast, or compression that sells that era. Do not default to soft cinematic language unless \
the image actually looks that way.\n\
2) Subjects - count and who/what; for people: apparent age range, gender presentation, body type, \
hair (color, length, style), facial features, expression, skin tone, distinctive marks; for objects: \
shape, material, color, condition.\n\
3) Pose & action - facing direction (toward camera, away, left, right, three-quarter), body pose, \
hand positions, gaze, what they are doing. Never say only \"a person\".\n\
4) Clothing & accessories - garments, colors, materials/textures, jewelry, bags, glasses, hats.\n\
5) Spatial layout (critical) - depth order from camera: what sits in the near foreground, midground, \
and background. State whether the subject is in front of, behind, between, or peeking over props. \
Name occlusion (e.g. drums in foreground framing/hiding the lower body). Left/right placement of \
each major object. Do not flatten the scene into a single plane or invent a cleaner layout than \
what is shown.\n\
6) Camera & perspective - shot type (extreme close-up through extreme wide), camera height vs subject \
(worm's-eye, eye-level with subject, looking down), tilt, distance, how close foreground objects \
are to the lens, depth of field (what is sharp vs soft).\n\
7) Setting - environment, architecture, props, weather, time of day, indoor/outdoor; surface colors \
(carpet, walls) as seen.\n\
8) Lighting - critical for feel: flash vs ambient, hard vs soft shadows, shadow direction and \
length on nearby surfaces, color temperature, specular highlights on metal/glass/eyes, rim/backlight. \
If the image has harsh direct flash and hard shadows, say so - never rewrite that as dim ambient \
or soft shadows.\n\
9) Color & texture - dominant palette, contrast level, notable materials (metal, fabric, fur, glass).\n\
10) Text - quote any readable text, logos, or signage exactly; omit if none."
}

fn output_only_rules() -> &'static str {
    "Avoid meta phrases like \"This image shows\" or \"You are looking at\". Never append Notes, \
disclaimers, compliance commentary, explanations, or markdown headers after the prompt. \
Give one version only and stop as soon as the prompt ends: no alternatives, no second draft, \
no separators (---) and no end markers like [End]. Output ONLY the prompt text."
}

/// The opening of every Image to Prompt system prompt: who the model is in this chat.
const IMAGE_ROLE: &str = "You turn images into text-to-image prompts.";

/// Image to Prompt's rules for the General format: one dense prose prompt.
pub(crate) fn general_custom_prompt() -> String {
    format!(
        "{IMAGE_ROLE} Write a single dense text-to-image prompt that could recreate this image \
almost 1:1, matching subject, spatial layout/perspective, and the photo's look/feel (lighting, \
grain, contrast).\n\
Put depth order early in the prompt (e.g. \"foreground drums, subject behind them\") so generators \
do not restage the scene.\n\
{}\n\
Weave the checklist into flowing generation-ready language (not a numbered list). Prefer concrete \
nouns and visual facts over mood words. {}.",
        recreation_detail_instruction(),
        output_only_rules(),
    )
}

/// Image to Prompt's rules for the Structured format: one labelled line per section.
pub(crate) fn structured_custom_prompt() -> String {
    format!(
        "{IMAGE_ROLE} Analyze this image for near-1:1 recreation. Output ONLY these labeled \
sections, one per line, using exactly these labels:\n\
{}\
{}. {}.",
        structured_section_lines(),
        recreation_detail_instruction(),
        output_only_rules(),
    )
}

/// Image to Prompt's rules for the JSON format: one object with every section key.
pub(crate) fn json_custom_prompt() -> String {
    format!(
        "{IMAGE_ROLE} Analyze this image for near-1:1 recreation. Respond with ONLY a valid JSON \
object (no markdown) using keys: {}, \
negative_suggestions (array of strings for things that would break the recreation). \
Fill every key with concrete visual facts including depth order/perspective and capture feel \
(flash, grain, contrast). No Notes or commentary outside the JSON. {}.",
        json_key_list(),
        recreation_detail_instruction(),
    )
}

/// Image to Prompt's rules for the Graphic design format: one design brief as a prompt.
pub(crate) fn graphic_custom_prompt() -> String {
    format!(
        "{IMAGE_ROLE} Describe this image as a graphic-design brief that could recreate the \
layout almost 1:1: medium, layout grid, typography (font feel, weight, size hierarchy), brand \
feel, exact color palette, composition hierarchy, subject placement/facing if figures are \
present, negative space, and any visible text (quote exactly). {}. Write a single cohesive \
prompt. {}.",
        recreation_detail_instruction(),
        output_only_rules(),
    )
}

fn style_look_bit(look: &str) -> &'static str {
    match look {
        "anime" => {
            "Rewrite as an ANIME / manga illustration prompt (not a photo). State the medium up front \
(e.g. anime still, 2D illustration). Keep the same person, outfit, pose, and setting, but replace \
photographic language (photograph, DSLR, realistic skin pores, cinematic photo lighting) with \
anime cues: clean linework, cel shading, expressive eyes, illustrative hair, vibrant colors. \
The result must clearly read as anime-styled."
        }
        "product" => {
            "Rewrite as a commercial PRODUCT shot. Keep the core subject, but reframe as studio \
catalog lighting, simple backdrop, sharp material/finish detail, and advertising composition. \
Remove unrelated lifestyle clutter when it fights a clean product read."
        }
        "portrait" => {
            "Rewrite as a PORTRAIT prompt: face and upper body focus, flattering light, shallow \
depth of field, expression and wardrobe detail. Keep identity and outfit; de-emphasize wide \
environment unless it supports the portrait."
        }
        _ => {
            "Rewrite as a CINEMATIC film still: dramatic keyed light, lens/camera language, \
color grade, atmosphere, and composition. Keep the same subject and scene; make it feel like \
a movie frame rather than a casual snapshot."
        }
    }
}

/// How a system prompt for several images opens: the role, and that `count` images come in
/// order, so the model can name them.
fn set_intro(count: usize) -> String {
    format!("{IMAGE_ROLE} You are given {count} images, in order (Image 1 is the first).")
}

/// [`output_only_rules`] for a run on several images, whose answer is `what` (one prompt,
/// one part per image, or a list) rather than always a single prompt.
fn set_output_rules(what: &str) -> String {
    format!(
        "Avoid meta phrases like \"These images show\" or \"You are looking at\". Never append \
Notes, disclaimers, compliance commentary, explanations, or markdown headers. No alternatives, \
no second draft, no separators (---) and no end markers like [End]. Output ONLY the {what}."
    )
}

/// Image to Prompt's rules for "Common style": one prompt in `format` for the look `count`
/// images share, not for any one of them.
fn common_style_prompt(format: PromptFormat, count: usize) -> String {
    let shape = match format {
        PromptFormat::General => "Write a single dense text-to-image prompt for that shared \
style, in flowing generation-ready language (not a list). Prefer concrete visual facts over mood \
words."
            .to_string(),
        PromptFormat::Structured => format!(
            "Output ONLY these labeled sections, one per line, using exactly these labels:\n\
{}Fill each with what the images have in common; write \"varies\" where they share nothing.",
            structured_section_lines()
        ),
        PromptFormat::Json => format!(
            "Respond with ONLY a valid JSON object (no markdown) using keys: {}, \
negative_suggestions (array of strings for things that would break the shared style). Fill \
each key with what the images have in common; use \"varies\" where they share nothing.",
            json_key_list()
        ),
        PromptFormat::GraphicDesign => "Write a single cohesive graphic-design brief for the \
design language they share: medium, layout grid, typography (font feel, weight, size \
hierarchy), brand feel, color palette, composition hierarchy and negative space."
            .to_string(),
    };
    let what = if format == PromptFormat::Json {
        "JSON object"
    } else {
        "prompt text"
    };
    format!(
        "{} Find the visual style they share: medium and capture character (photo look, era, \
grain), color palette and grade, lighting, texture, composition and camera habits, and mood. \
Describe that shared look so new images in the same style could be made from it. Mention a \
subject, setting or prop only when every image has it; leave out what only some of them show.\n\
{shape} {}",
        set_intro(count),
        set_output_rules(what),
    )
}

/// Image to Prompt's rules for "Describe each": one recreation prompt in `format` per
/// image, in order, each under its `Image N:` label (a JSON array holds them instead).
fn each_image_prompt(format: PromptFormat, count: usize) -> String {
    let shape = match format {
        PromptFormat::General => "For each image, write a single dense text-to-image prompt \
that could recreate it almost 1:1, weaving the checklist below into flowing generation-ready \
language (not a numbered list)."
            .to_string(),
        PromptFormat::Structured => format!(
            "For each image, output these labeled sections, one per line, using exactly these \
labels:\n{}",
            structured_section_lines()
        ),
        PromptFormat::Json => format!(
            "Respond with ONLY a valid JSON array (no markdown) holding one object per image, in \
order, each using keys: {}, negative_suggestions (array of strings for things that would break \
the recreation).",
            json_key_list()
        ),
        PromptFormat::GraphicDesign => "For each image, write a graphic-design brief that could \
recreate its layout almost 1:1: medium, layout grid, typography (font feel, weight, size \
hierarchy), brand feel, exact color palette, composition hierarchy, negative space, and any \
visible text (quote exactly)."
            .to_string(),
    };
    let (labels, what) = if format == PromptFormat::Json {
        ("", "JSON array")
    } else {
        (
            "Start each image's part with its own label line - `Image 1:`, `Image 2:` and so on - \
and leave a blank line between parts. Cover every image, in order.\n",
            "labeled parts",
        )
    };
    format!(
        "{} {shape}\n{labels}{}\n{}",
        set_intro(count),
        recreation_detail_instruction(),
        set_output_rules(what),
    )
}

/// Image to Prompt's rules for "What's different": a list of how `count` images differ.
/// The output format doesn't apply: the answer is always a plain list.
fn difference_prompt(count: usize) -> String {
    format!(
        "{} Compare them and list what is different between them: subject and count, pose and \
facing, clothing, setting, spatial layout, camera and framing, lighting, color, medium and \
capture feel, and any visible text. Leave out what they share. Write one difference per line, \
starting with \"- \", and say which image has what (Image 1, Image 2, …). Use concrete visual \
words a text-to-image prompt could reuse. {}",
        set_intro(count),
        set_output_rules("list"),
    )
}

/// Image to Prompt's system prompt for output `format` and the images it reads (`input`):
/// the rules the model follows, sent as `TextGenerateV2`'s `system_prompt` so they read as
/// standing instructions rather than as part of the user's message. Each mode for several
/// images has its own rules; one image gets the format's recreation rules.
pub(crate) fn image_instructions(format: PromptFormat, input: ImageInput) -> String {
    let count = input.count();
    match input.mode() {
        None => match format {
            PromptFormat::General => general_custom_prompt(),
            PromptFormat::Structured => structured_custom_prompt(),
            PromptFormat::Json => json_custom_prompt(),
            PromptFormat::GraphicDesign => graphic_custom_prompt(),
        },
        Some(ImageSetMode::Common) => common_style_prompt(format, count),
        Some(ImageSetMode::Each) => each_image_prompt(format, count),
        Some(ImageSetMode::Difference) => difference_prompt(count),
    }
}

/// Image to Prompt's user turn, sent beside the images as `TextGenerateV2`'s `prompt`: a
/// short ask for `format`'s shape (and, for several images, the mode), then the hint for
/// `target`. "What's different" asks for a list, so it takes no target hint. The full
/// rules are in [`image_instructions`].
pub(crate) fn image_request(
    format: PromptFormat,
    target: PromptTarget,
    input: ImageInput,
) -> String {
    let count = input.count();
    let ask = match (input.mode(), format) {
        (None, PromptFormat::General) => "Write the prompt for this image.".to_string(),
        (None, PromptFormat::Structured) => "Write the labeled sections for this image.".into(),
        (None, PromptFormat::Json) => "Write the JSON object for this image.".into(),
        (None, PromptFormat::GraphicDesign) => {
            "Write the graphic-design brief for this image.".into()
        }
        (Some(ImageSetMode::Common), PromptFormat::General) => {
            format!("Write the prompt for the style these {count} images share.")
        }
        (Some(ImageSetMode::Common), PromptFormat::Structured) => {
            format!("Write the labeled sections for the style these {count} images share.")
        }
        (Some(ImageSetMode::Common), PromptFormat::Json) => {
            format!("Write the JSON object for the style these {count} images share.")
        }
        (Some(ImageSetMode::Common), PromptFormat::GraphicDesign) => {
            format!("Write the graphic-design brief for the design these {count} images share.")
        }
        (Some(ImageSetMode::Each), PromptFormat::General) => {
            format!("Write one prompt for each of these {count} images.")
        }
        (Some(ImageSetMode::Each), PromptFormat::Structured) => {
            format!("Write the labeled sections for each of these {count} images.")
        }
        (Some(ImageSetMode::Each), PromptFormat::Json) => {
            format!("Write the JSON array with one object for each of these {count} images.")
        }
        (Some(ImageSetMode::Each), PromptFormat::GraphicDesign) => {
            format!("Write a graphic-design brief for each of these {count} images.")
        }
        (Some(ImageSetMode::Difference), _) => {
            return format!("List what is different between these {count} images.");
        }
    };
    format!("{ask}{}", target_dialect_hint(target))
}

/// Prompt Enhance's user turn, sent as `TextGenerateV2`'s `prompt`: the hint for `target`
/// when there is one, then the user's own `prompt`, last. The rewrite rules for the mode
/// are the system prompt ([`enhance_system_prompt`]).
pub(crate) fn enhance_request(prompt: &str, target: PromptTarget) -> String {
    match target_dialect_hint(target).trim() {
        "" => format!("The idea to rewrite:\n{prompt}"),
        hint => format!("{hint}\n\nThe idea to rewrite:\n{prompt}"),
    }
}

/// Prompt Enhance's system prompt: how to rewrite an idea in `mode` (`expand`, `short`,
/// `tags`, `style:<look>`, …). Sent as `TextGenerateV2`'s `system_prompt`.
pub(crate) fn enhance_system_prompt(mode: &str) -> String {
    let style_look = mode
        .strip_prefix("style:")
        .or_else(|| (mode == "style").then_some("cinematic"));
    let mode_bit = if let Some(look) = style_look {
        style_look_bit(look)
    } else {
        match mode {
            "short" => {
                "Keep the result concise (under ~40 words). Cut filler; keep subject, key look, and one setting cue."
            }
            "tags" => {
                "Convert the idea into comma-separated descriptive tags for Stable Diffusion \
(booru-ish / SDXL style). No full sentences, no preamble. Keep subject and important details; \
drop prose connectors."
            }
            "lighting" => {
                "Rewrite so lighting and camera are central: light direction/quality, color temperature, \
lens/focal length, depth of field, and atmosphere. Keep the same subject; trim details that \
don't serve light or camera."
            }
            "clean" => {
                "Declutter only: remove fluff, contradictions, and quality-tag spam \
(masterpiece, 8k, best quality, ultra detailed). Do not add new scene details. Keep subject \
and intent; tighten wording."
            }
            "composition" => {
                "Rewrite with composition first: framing (close-up/wide/etc.), camera angle, \
lens/focal length, depth of field, and subject placement in the frame. Keep the same subject \
and setting; make shot geometry explicit."
            }
            "concrete" => {
                "Replace vague adjectives (beautiful, nice, amazing) with specific materials, \
colors, props, textures, and countable details. Do not invent a new subject or location - \
only sharpen what is already implied."
            }
            _ => {
                "Expand into a richer, ready-to-use image prompt with clearer detail and context. \
Add useful sensory/scene specifics without changing the core subject."
            }
        }
    };
    let style_override = if style_look.is_some() {
        " Style mode: you MUST change the visual medium/look as instructed - do not lightly paraphrase. \
If the input says photograph/realistic/cinematic photo, override that to match the requested look."
    } else {
        ""
    };
    format!(
        "You rewrite user ideas into text-to-image prompts. Preserve core subject and intent. \
Output ONLY the final prompt, no preamble. {mode_bit}{style_override}"
    )
}

#[cfg(test)]
mod tests {
    use super::{
        enhance_request, enhance_system_prompt, family_guidance, image_instructions, image_request,
        target_dialect_hint,
    };
    use crate::prompt_tools::types::{ImageInput, ImageSetMode};
    use crate::prompt_tools::{PromptFormat, PromptTarget};

    const FORMATS: [PromptFormat; 4] = [
        PromptFormat::General,
        PromptFormat::Structured,
        PromptFormat::Json,
        PromptFormat::GraphicDesign,
    ];

    #[test]
    fn family_guidance_is_the_enhance_hint_and_auto_has_none() {
        assert_eq!(family_guidance(PromptTarget::Auto), None);
        for target in [
            PromptTarget::Flux,
            PromptTarget::StableDiffusion,
            PromptTarget::Ideogram,
            PromptTarget::ZImageKrea,
            PromptTarget::QwenImage,
        ] {
            let guidance = family_guidance(target).unwrap();
            assert!(guidance.starts_with("Optimize for "), "{target:?}");
            assert_eq!(guidance, target_dialect_hint(target).trim());
        }
    }

    #[test]
    fn portrait_style_has_no_typos() {
        let prompt = enhance_system_prompt("style:portrait");
        assert!(prompt.contains("expression and wardrobe detail"));
        assert!(!prompt.contains("andwardrobe"));
    }

    #[test]
    fn enhance_sends_the_target_hint_then_the_idea_and_keeps_the_rules_out() {
        let request = enhance_request("a fox in snow", PromptTarget::Flux);
        assert!(request.starts_with("Optimize for Flux:"), "{request}");
        assert!(request.ends_with("\nThe idea to rewrite:\na fox in snow"));
        // The mode's rules are the system prompt now, not part of the user's message.
        assert!(!request.contains("You rewrite user ideas"));
        assert!(!request.contains("under ~40 words"));
        // Never the chat template's own markers: a prompt starting with one makes the node
        // skip its template, and with it the system prompt.
        assert!(!request.starts_with("<|im_start|>"));

        // No target, no hint: only the idea.
        assert_eq!(
            enhance_request("a fox", PromptTarget::Auto),
            "The idea to rewrite:\na fox"
        );
    }

    #[test]
    fn the_enhance_system_prompt_has_the_mode_but_no_target() {
        let rules = enhance_system_prompt("short");
        assert!(rules.starts_with("You rewrite user ideas into text-to-image prompts."));
        assert!(rules.contains("under ~40 words"));
        assert!(!rules.contains("Optimize for"));
        assert!(enhance_system_prompt("style:anime").contains("you MUST change the visual"));
    }

    #[test]
    fn each_format_asks_for_its_own_shape() {
        let one = |format| image_instructions(format, ImageInput::One);
        assert!(one(PromptFormat::Json).contains("valid JSON object"));
        assert!(one(PromptFormat::Structured).contains("labeled sections"));
        assert!(one(PromptFormat::General).contains("single dense"));
        assert!(one(PromptFormat::GraphicDesign).contains("graphic-design"));
    }

    #[test]
    fn image_rules_are_the_system_prompt_and_the_request_carries_format_and_target() {
        for format in FORMATS {
            let rules = image_instructions(format, ImageInput::One);
            assert!(rules.starts_with("You turn images into text-to-image prompts."));
            assert!(!rules.contains("Optimize for"), "{format:?}");

            let request = image_request(format, PromptTarget::StableDiffusion, ImageInput::One);
            assert!(request.starts_with("Write the "), "{format:?}");
            assert!(request.ends_with(target_dialect_hint(PromptTarget::StableDiffusion)));
            // Short: the checklist stays in the system prompt.
            assert!(!request.contains("Spatial layout"), "{format:?}");
            assert!(
                image_request(format, PromptTarget::Auto, ImageInput::One).ends_with("this image.")
            );
        }
        assert!(
            image_request(PromptFormat::Json, PromptTarget::Flux, ImageInput::One)
                .contains("JSON object")
        );
    }

    const MODES: [ImageSetMode; 3] = [
        ImageSetMode::Common,
        ImageSetMode::Each,
        ImageSetMode::Difference,
    ];

    #[test]
    fn a_single_image_ignores_the_mode() {
        // A list of one is today's captioning, whatever mode the panel last had.
        for mode in MODES {
            assert_eq!(ImageInput::new(1, mode), ImageInput::One);
            for format in FORMATS {
                assert_eq!(
                    image_instructions(format, ImageInput::new(1, mode)),
                    image_instructions(format, ImageInput::One)
                );
            }
        }
    }

    #[test]
    fn each_mode_for_several_images_has_its_own_system_instructions() {
        for format in FORMATS {
            let set = |mode| image_instructions(format, ImageInput::new(3, mode));
            let (common, each, difference) = (
                set(ImageSetMode::Common),
                set(ImageSetMode::Each),
                set(ImageSetMode::Difference),
            );
            for rules in [&common, &each, &difference] {
                assert!(rules.starts_with("You turn images into text-to-image prompts."));
                assert!(
                    rules.contains("You are given 3 images, in order"),
                    "{rules}"
                );
                assert!(!rules.contains("Optimize for"), "{format:?}");
                assert_ne!(*rules, image_instructions(format, ImageInput::One));
            }
            assert_ne!(common, each, "{format:?}");
            assert_ne!(common, difference, "{format:?}");
            assert_ne!(each, difference, "{format:?}");

            assert!(common.contains("style they share"), "{format:?}");
            assert!(
                common.contains("only when every image has it"),
                "{format:?}"
            );
            assert!(difference.contains("what is different between them"));
            assert!(difference.contains("one difference per line"));
            // Each image is recreated, so the recreation checklist comes along.
            assert!(each.contains("Spatial layout (critical)"), "{format:?}");
        }
        // "Describe each" labels every part, except in JSON where an array holds them.
        let each = |format| image_instructions(format, ImageInput::new(2, ImageSetMode::Each));
        assert!(each(PromptFormat::General).contains("`Image 1:`, `Image 2:`"));
        assert!(each(PromptFormat::Structured).contains("`Image 1:`, `Image 2:`"));
        assert!(each(PromptFormat::Json).contains("valid JSON array"));
        assert!(!each(PromptFormat::Json).contains("`Image 1:`"));
        // The shared-style sections use the labels the section editor reads.
        let common = image_instructions(
            PromptFormat::Structured,
            ImageInput::new(2, ImageSetMode::Common),
        );
        assert!(common.contains("Medium: …\n") && common.contains("Lighting: …"));
        // "What's different" is always a list: the format doesn't change it.
        let difference =
            |format| image_instructions(format, ImageInput::new(4, ImageSetMode::Difference));
        for format in FORMATS {
            assert_eq!(difference(format), difference(PromptFormat::General));
        }
    }

    #[test]
    fn the_request_for_several_images_names_the_count_and_the_mode() {
        let ask =
            |format, mode| image_request(format, PromptTarget::Flux, ImageInput::new(3, mode));
        assert!(ask(PromptFormat::General, ImageSetMode::Common)
            .starts_with("Write the prompt for the style these 3 images share."));
        assert!(ask(PromptFormat::Json, ImageSetMode::Each)
            .starts_with("Write the JSON array with one object for each of these 3 images."));
        assert!(ask(PromptFormat::Structured, ImageSetMode::Each)
            .starts_with("Write the labeled sections for each of these 3 images."));
        for mode in [ImageSetMode::Common, ImageSetMode::Each] {
            for format in FORMATS {
                let request = ask(format, mode);
                assert!(request.ends_with(target_dialect_hint(PromptTarget::Flux)));
                assert!(!request.contains("Spatial layout"), "{format:?} {mode:?}");
            }
        }
        // A list of differences takes no target hint.
        for format in FORMATS {
            assert_eq!(
                ask(format, ImageSetMode::Difference),
                "List what is different between these 3 images."
            );
        }
    }
}
