//! Cut the chatter a model sometimes writes after a single prompt.
//!
//! Formats that return one prompt (General, Graphic design, Prompt Enhance) should be one
//! block of prose. Models sometimes keep going after it: a `---` rule, a `**Note:**`, an
//! italic "heading", a quoted second version, an `[End]` tag. Everything from the first such
//! paragraph on is dropped. Structured and JSON output use labels and markup on purpose, so
//! they don't come through here.

use super::run::starts_with_meta_label;

/// Openings that mean the model has stopped prompting and started talking about it.
const CHATTER_OPENINGS: &[&str] = &[
    "here is",
    "here's",
    "alternative",
    "alternatively",
    "version 2",
    "option 2",
    "variation",
    "prompt length",
    "generated prompt",
    "(generated",
    "final prompt",
    "end of prompt",
];

/// The prompt a single-prompt format returned, without anything the model wrote after it.
/// Paragraphs are kept up to the first one that is a separator, a note, a heading, a quoted
/// alternative, an end tag or other chatter. Text with nothing to cut comes back trimmed.
pub(crate) fn keep_first_prompt(text: &str) -> String {
    let mut kept: Vec<String> = Vec::new();
    for paragraph in paragraphs(text) {
        // A quote is the prompt itself when it comes first, a second version after it.
        let alternative = !kept.is_empty() && paragraph.starts_with('>');
        if alternative || is_chatter(paragraph) {
            if kept.is_empty() {
                // Leading chatter ("Here is the prompt:") comes before the prompt, not after.
                continue;
            }
            break;
        }
        kept.push(unquote(paragraph));
    }
    kept.join("\n\n").trim().to_string()
}

/// Blank-line separated paragraphs, trimmed, without empty ones.
fn paragraphs(text: &str) -> impl Iterator<Item = &str> {
    let mut out = Vec::new();
    let mut start = 0;
    let lines: Vec<(usize, &str)> = text
        .split_inclusive('\n')
        .scan(0usize, |pos, line| {
            let at = *pos;
            *pos += line.len();
            Some((at, line))
        })
        .collect();
    for (at, line) in &lines {
        if line.trim().is_empty() {
            out.push(&text[start..*at]);
            start = at + line.len();
        }
    }
    out.push(&text[start..]);
    out.into_iter().map(str::trim).filter(|p| !p.is_empty())
}

/// A paragraph that isn't part of the prompt.
fn is_chatter(paragraph: &str) -> bool {
    let p = paragraph.trim();
    let lower = p.to_lowercase();
    is_rule(p)
        || is_end_tag(p)
        || is_heading(p)
        || starts_with_meta_label(p)
        || CHATTER_OPENINGS.iter().any(|o| lower.starts_with(o))
}

/// `---`, `***`, `___`, `===` and the like.
fn is_rule(p: &str) -> bool {
    let compact: String = p.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && compact
            .chars()
            .all(|c| matches!(c, '-' | '*' | '_' | '=' | '~'))
}

/// A short bracketed tag on its own: `[End]`, `(end)`, `[/prompt]`.
fn is_end_tag(p: &str) -> bool {
    let opens = p.starts_with('[') || p.starts_with('(');
    let closes = p.ends_with(']') || p.ends_with(')');
    opens && closes && p.chars().count() <= 24 && !p.contains(' ')
        || opens && closes && p.to_lowercase().contains("end")
}

/// A markdown heading, or a line that is wholly italic or bold (`*Prompt notes*`).
fn is_heading(p: &str) -> bool {
    if p.starts_with('#') {
        return true;
    }
    let single_line = !p.contains('\n');
    let wrapped =
        (p.starts_with('*') && p.ends_with('*')) || (p.starts_with('_') && p.ends_with('_'));
    single_line && wrapped && p.len() > 2
}

/// A prompt the model wrote as a quote (`> A red fox…`) without the quote marks.
fn unquote(p: &str) -> String {
    p.lines()
        .map(|l| l.trim_start().strip_prefix('>').map_or(l, str::trim_start))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::keep_first_prompt;

    #[test]
    fn jamies_rambling_output_keeps_only_the_first_prompt() {
        let text = "A photorealistic fantasy illustration of a snow beast in a canyon gorge.\n\n\
**Note:** The final output should be generated using ultra-realism settings.\n\n\
*Prompt Length Adjustments Applied For Turbo Generation Optimization*\n\n\
---\n\n\
*(Generated Prompt Format Consistent With Z-Image/Krea Turbo Model Specifications)*\n\n\
---\n\n\
> Photorealistic fantasy illustration featuring colossal snow monster.\n\n\
[End]";
        assert_eq!(
            keep_first_prompt(text),
            "A photorealistic fantasy illustration of a snow beast in a canyon gorge."
        );
    }

    #[test]
    fn stops_at_each_kind_of_chatter() {
        for tail in [
            "---",
            "***",
            "[End]",
            "(end of prompt)",
            "# Notes",
            "*Prompt notes*",
            "**Generated for Flux**",
            "> A second version of the prompt.",
            "Note: shot on film.",
            "**Disclaimer:** generated.",
            "Alternative: a darker take.",
            "Here is a shorter version: a fox.",
        ] {
            let text = format!("A red fox in snow.\n\n{tail}\n\nMore chatter.");
            assert_eq!(keep_first_prompt(&text), "A red fox in snow.", "{tail}");
        }
    }

    #[test]
    fn keeps_a_real_second_paragraph() {
        let text =
            "A cluttered desk under a lamp.\n\nNotebooks and pens are scattered on the left.";
        assert_eq!(keep_first_prompt(text), text);
    }

    #[test]
    fn drops_leading_chatter_and_quote_marks() {
        assert_eq!(
            keep_first_prompt("Here is the prompt:\n\n> A red fox in snow.\n\n---\n\n[End]"),
            "A red fox in snow."
        );
    }

    #[test]
    fn plain_text_comes_back_trimmed() {
        assert_eq!(keep_first_prompt("  A red fox.  \n"), "A red fox.");
        assert_eq!(
            keep_first_prompt("A *bold* fox, ---ish."),
            "A *bold* fox, ---ish."
        );
    }
}
