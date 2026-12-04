//! Target dialect hints and custom/enhance prompt strings.

use super::sections::{json_key_list, structured_section_lines};
use super::types::{PromptFormat, PromptTarget};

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

/// Image to Prompt's system prompt for output `format`: the rules the model follows, sent
/// as `TextGenerateV2`'s `system_prompt` so they read as standing instructions rather than
/// as part of the user's message.
pub(crate) fn image_instructions(format: PromptFormat) -> String {
    match format {
        PromptFormat::General => general_custom_prompt(),
        PromptFormat::Structured => structured_custom_prompt(),
        PromptFormat::Json => json_custom_prompt(),
        PromptFormat::GraphicDesign => graphic_custom_prompt(),
    }
}

/// Image to Prompt's user turn, sent beside the image as `TextGenerateV2`'s `prompt`: a
/// short ask for `format`'s shape, then the hint for `target`. The full rules are in
/// [`image_instructions`].
pub(crate) fn image_request(format: PromptFormat, target: PromptTarget) -> String {
    let ask = match format {
        PromptFormat::General => "Write the prompt for this image.",
        PromptFormat::Structured => "Write the labeled sections for this image.",
        PromptFormat::Json => "Write the JSON object for this image.",
        PromptFormat::GraphicDesign => "Write the graphic-design brief for this image.",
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
        enhance_request, enhance_system_prompt, image_instructions, image_request,
        target_dialect_hint,
    };
    use crate::prompt_tools::{PromptFormat, PromptTarget};

    const FORMATS: [PromptFormat; 4] = [
        PromptFormat::General,
        PromptFormat::Structured,
        PromptFormat::Json,
        PromptFormat::GraphicDesign,
    ];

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
        assert!(image_instructions(PromptFormat::Json).contains("valid JSON object"));
        assert!(image_instructions(PromptFormat::Structured).contains("labeled sections"));
        assert!(image_instructions(PromptFormat::General).contains("single dense"));
        assert!(image_instructions(PromptFormat::GraphicDesign).contains("graphic-design"));
    }

    #[test]
    fn image_rules_are_the_system_prompt_and_the_request_carries_format_and_target() {
        for format in FORMATS {
            let rules = image_instructions(format);
            assert!(rules.starts_with("You turn images into text-to-image prompts."));
            assert!(!rules.contains("Optimize for"), "{format:?}");

            let request = image_request(format, PromptTarget::StableDiffusion);
            assert!(request.starts_with("Write the "), "{format:?}");
            assert!(request.ends_with(target_dialect_hint(PromptTarget::StableDiffusion)));
            // Short: the checklist stays in the system prompt.
            assert!(!request.contains("Spatial layout"), "{format:?}");
            assert!(image_request(format, PromptTarget::Auto).ends_with("this image."));
        }
        assert!(image_request(PromptFormat::Json, PromptTarget::Flux).contains("JSON object"));
    }
}
