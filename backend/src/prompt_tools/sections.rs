//! The labeled sections Image→Prompt asks for in Structured and JSON formats.
//!
//! One list drives the model prompts here and the frontend parser (exported to
//! `IMAGE_TO_PROMPT_SECTIONS` in the generated TypeScript bindings), so the two can't drift.

/// One section of Structured / JSON Image→Prompt output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageToPromptSection {
    /// Line label in Structured output (`Label: …`), also the editor heading in the UI.
    pub label: &'static str,
    /// Object key in JSON output.
    pub json_key: &'static str,
    /// What to cover, shown to the model after the label in Structured mode (may be empty).
    pub hint: &'static str,
}

/// Every section, in display order. Structured labels and JSON keys both come from here.
pub const IMAGE_TO_PROMPT_SECTIONS: &[ImageToPromptSection] = &[
    ImageToPromptSection {
        label: "Medium",
        json_key: "medium",
        hint: "",
    },
    ImageToPromptSection {
        label: "Subject",
        json_key: "subject",
        hint: "appearance, count, expression - never vague",
    },
    ImageToPromptSection {
        label: "Pose",
        json_key: "pose_and_facing",
        hint: "facing, body, hands, gaze, action",
    },
    ImageToPromptSection {
        label: "Clothing",
        json_key: "clothing",
        hint: "",
    },
    ImageToPromptSection {
        label: "Composition",
        json_key: "composition",
        hint: "depth order front→back, behind/in front/between/peeking over, left/right, occlusion, aspect",
    },
    ImageToPromptSection {
        label: "Setting",
        json_key: "setting",
        hint: "",
    },
    ImageToPromptSection {
        label: "Style",
        json_key: "style",
        hint: "",
    },
    ImageToPromptSection {
        label: "Lighting",
        json_key: "lighting",
        hint: "flash vs ambient, hard/soft shadows, color temp",
    },
    ImageToPromptSection {
        label: "Camera",
        json_key: "camera_shot",
        hint: "shot type, height vs subject, tilt, distance, DOF",
    },
    ImageToPromptSection {
        label: "Colors",
        json_key: "colors",
        hint: "",
    },
    ImageToPromptSection {
        label: "Text",
        json_key: "visible_text",
        hint: "quote exactly, or none",
    },
    ImageToPromptSection {
        label: "Details",
        json_key: "details",
        hint: "props, materials, grain/noise, anything else needed to recreate",
    },
];

/// One `Label: … (hint)` line per section, for the Structured prompt.
pub(crate) fn structured_section_lines() -> String {
    IMAGE_TO_PROMPT_SECTIONS
        .iter()
        .map(|s| {
            if s.hint.is_empty() {
                format!("{}: …\n", s.label)
            } else {
                format!("{}: … ({})\n", s.label, s.hint)
            }
        })
        .collect()
}

/// Comma-separated JSON keys for the JSON prompt (`colors` noted as an array).
pub(crate) fn json_key_list() -> String {
    IMAGE_TO_PROMPT_SECTIONS
        .iter()
        .map(|s| {
            if s.json_key == "colors" {
                "colors (array of strings)".to_string()
            } else {
                s.json_key.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a picture prompt can cover, as one lower-case list of every section's label in
/// display order (`medium, subject, pose, …`). Chat's guidance on writing prompts names it.
pub(crate) fn prompt_checklist() -> String {
    IMAGE_TO_PROMPT_SECTIONS
        .iter()
        .map(|s| s.label.to_lowercase())
        .collect::<Vec<_>>()
        .join(", ")
}

/// TypeScript `IMAGE_TO_PROMPT_SECTIONS` const appended to the generated bindings.
pub fn typescript_sections_const() -> String {
    let items = IMAGE_TO_PROMPT_SECTIONS
        .iter()
        .map(|s| {
            format!(
                "  {{ label: {}, jsonKey: {} }}",
                serde_json::Value::from(s.label),
                serde_json::Value::from(s.json_key)
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");
    format!(
        "/** Structured / JSON Image-to-Prompt sections - generated from `IMAGE_TO_PROMPT_SECTIONS`. */\n\
         export const IMAGE_TO_PROMPT_SECTIONS = [\n{items},\n] as const\n"
    )
}

#[cfg(test)]
mod tests {
    use super::super::prompts::{json_custom_prompt, structured_custom_prompt};
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn labels_and_keys_are_unique() {
        let labels: HashSet<_> = IMAGE_TO_PROMPT_SECTIONS.iter().map(|s| s.label).collect();
        let keys: HashSet<_> = IMAGE_TO_PROMPT_SECTIONS
            .iter()
            .map(|s| s.json_key)
            .collect();
        assert_eq!(labels.len(), IMAGE_TO_PROMPT_SECTIONS.len());
        assert_eq!(keys.len(), IMAGE_TO_PROMPT_SECTIONS.len());
    }

    /// The Structured prompt asks for exactly the section labels, in order, and nothing else.
    #[test]
    fn structured_prompt_asks_for_exactly_the_section_labels() {
        let prompt = structured_custom_prompt();
        let asked: Vec<&str> = prompt
            .lines()
            .filter_map(|line| line.split_once(": …").map(|(label, _)| label))
            .collect();
        let expected: Vec<&str> = IMAGE_TO_PROMPT_SECTIONS.iter().map(|s| s.label).collect();
        assert_eq!(asked, expected);
    }

    /// The JSON prompt names every section key.
    #[test]
    fn json_prompt_names_every_section_key() {
        let prompt = json_custom_prompt();
        for s in IMAGE_TO_PROMPT_SECTIONS {
            assert!(
                prompt.contains(s.json_key),
                "JSON prompt is missing key {}",
                s.json_key
            );
        }
        assert!(prompt.contains("camera_shot"));
    }

    #[test]
    fn the_prompt_checklist_names_every_section_in_order() {
        let checklist = prompt_checklist();
        assert!(
            checklist.starts_with("medium, subject, pose"),
            "{checklist}"
        );
        assert!(checklist.ends_with(", details"), "{checklist}");
        assert_eq!(
            checklist.split(", ").count(),
            IMAGE_TO_PROMPT_SECTIONS.len()
        );
    }

    /// Contract: the frontend parser reads the same list the prompts are built from.
    #[test]
    fn generated_bindings_carry_the_section_list() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../frontend/lib/generated/bindings.ts");
        let bindings = std::fs::read_to_string(&path).expect("read generated bindings");
        assert!(
            bindings
                .replace("\r\n", "\n")
                .contains(&typescript_sections_const()),
            "frontend/lib/generated/bindings.ts is stale - run `bun run ipc:types`"
        );
    }
}
