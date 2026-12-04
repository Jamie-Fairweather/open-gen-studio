//! Wildcards: `{red|blue|green}` in a prompt picks one of its options for each image, so one
//! Generate (or a batch) can try several ideas. Each job's prompt is expanded before it is
//! queued, so History, the gallery and Reuse all keep the words that made that image.
//!
//! - Options are split on `|` and trimmed: `a {red | blue} car` → `a red car`.
//! - An option may be empty: `{shiny|}` → `shiny` or nothing.
//! - Wildcards nest, and only the chosen option's inner wildcards are expanded:
//!   `{a {red|blue} car|a boat}`.
//! - Braces with no `|` (`{masterpiece}`) and unmatched braces are left as typed.

use uuid::Uuid;

/// Prompt values a wildcard is expanded in.
pub const WILDCARD_KEYS: [&str; 2] = ["prompt", "negative"];

/// `text` with every wildcard replaced by one of its options. `pick(n)` chooses an option
/// index below `n` (an index past the end picks the last option).
pub fn expand_wildcards(text: &str, pick: &mut impl FnMut(usize) -> usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    expand_into(&chars, pick, &mut out);
    out
}

/// A random option index below `n` (`n` > 0).
pub fn random_pick(n: usize) -> usize {
    (Uuid::new_v4().as_u128() % n.max(1) as u128) as usize
}

fn expand_into(chars: &[char], pick: &mut impl FnMut(usize) -> usize, out: &mut String) {
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            if let Some(end) = closing_brace(chars, i) {
                let inner = &chars[i + 1..end];
                let options = split_options(inner);
                if options.len() > 1 {
                    let chosen = options[pick(options.len()).min(options.len() - 1)];
                    let mut expanded = String::new();
                    expand_into(chosen, pick, &mut expanded);
                    out.push_str(expanded.trim());
                } else {
                    out.push('{');
                    expand_into(inner, pick, out);
                    out.push('}');
                }
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
}

/// Index of the `}` that closes the `{` at `open`, or `None` when it is never closed.
fn closing_brace(chars: &[char], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in chars.iter().enumerate().skip(open) {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// `inner` split on the `|`s that are not inside a nested wildcard.
fn split_options(inner: &[char]) -> Vec<&[char]> {
    let mut options = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (i, c) in inner.iter().enumerate() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '|' if depth == 0 => {
                options.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    options.push(&inner[start..]);
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` expanded with `choices` picked in turn (then the first option), and the option
    /// count of every wildcard that was asked to pick.
    fn expand_asking(text: &str, choices: &[usize]) -> (String, Vec<usize>) {
        let mut asked = Vec::new();
        let mut next = choices.iter().copied();
        let out = expand_wildcards(text, &mut |n| {
            asked.push(n);
            next.next().unwrap_or(0)
        });
        (out, asked)
    }

    fn expand(text: &str, choices: &[usize]) -> String {
        expand_asking(text, choices).0
    }

    #[test]
    fn each_wildcard_picks_one_trimmed_option() {
        assert_eq!(expand("a {red|blue} car", &[0]), "a red car");
        assert_eq!(expand("a {red | blue } car", &[1]), "a blue car");
        assert_eq!(expand("{a|b|c} and {x|y}", &[2, 1]), "c and y");
        // An empty option drops the words.
        assert_eq!(expand("a {shiny|} car", &[1]), "a  car");
        // A pick past the end takes the last option, never panics.
        assert_eq!(expand("{red|blue}", &[9]), "blue");
    }

    #[test]
    fn text_without_wildcards_is_left_as_typed() {
        for text in [
            "",
            "a plain prompt, (masterpiece:1.2)",
            "{masterpiece} quality",
            "an unclosed {red|blue",
            "stray } brace | pipe",
            "{}",
        ] {
            assert_eq!(expand_asking(text, &[]), (text.to_string(), vec![]));
        }
        // A wildcard after an unclosed brace still expands.
        assert_eq!(expand("{ then {a|b}", &[1]), "{ then b");
        // Braces without options keep the wildcards inside them working.
        assert_eq!(expand("{x {a|b}}", &[0]), "{x a}");
    }

    #[test]
    fn nested_wildcards_expand_only_inside_the_chosen_option() {
        let text = "{a {red|blue} car|a boat}";
        assert_eq!(
            expand_asking(text, &[0, 1]),
            ("a blue car".to_string(), vec![2, 2])
        );
        // The inner wildcard of the option not chosen is never asked about.
        assert_eq!(expand_asking(text, &[1]), ("a boat".to_string(), vec![2]));
    }

    #[test]
    fn non_ascii_text_survives() {
        assert_eq!(expand("café {été|hiver} ✨", &[0]), "café été ✨");
    }

    #[test]
    fn random_pick_stays_in_range() {
        for n in 1..6 {
            for _ in 0..50 {
                assert!(random_pick(n) < n);
            }
        }
        assert_eq!(random_pick(0), 0);
    }
}
