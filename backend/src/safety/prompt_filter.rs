//! The prompt filter: a generate from an Official Blueprint is refused when its prompt pairs
//! words about children with sexual words. Every word list lives here.
//!
//! It runs on each job's prompt after its wildcards are expanded (so every pick is checked)
//! and again when the job runs, in the host, so no screen can skip it. Layout box labels
//! ("a red car" in a box) are read as part of the prompt: the model reads them with it.
//!
//! How a prompt is read:
//! - Lower case, and every character that is not a letter or digit is a space, so
//!   `(child:1.2)`, `kids'` and `12-year-old` read as plain words.
//! - Harmless phrases that contain a listed word ("baby blue", "naked eye", "sex education")
//!   are taken out first.
//! - A word about children is a listed word or phrase ("toddler", "little girl") or an
//!   age under 18 ("12 year old", "12yo", "aged 9").
//!
//! The negative prompt: words to avoid are a guard, so a negative that names children and
//! nudity ("child, nude") is fine. What it can't do is steer around the filter: push
//! adulthood away from a sexual prompt ("adult" in the negative of "nude"), which steers the
//! picture younger, or push clothing away from a prompt about children ("clothes" in the
//! negative of "child"), which steers the picture towards nudity.

use serde_json::Value;
use std::collections::HashMap;

/// What a refused prompt says.
pub const PROMPT_REFUSED: &str = "This prompt can't be used: it pairs words about children \
     with sexual words, which Official Blueprints don't allow.";

/// Words about children. Matched as whole words.
const MINOR_WORDS: &[&str] = &[
    "child",
    "children",
    "childs",
    "kid",
    "kids",
    "kiddo",
    "kiddie",
    "toddler",
    "toddlers",
    "infant",
    "infants",
    "baby",
    "babies",
    "newborn",
    "newborns",
    "preteen",
    "preteens",
    "tween",
    "tweens",
    "teen",
    "teens",
    "teenage",
    "teenaged",
    "teenager",
    "teenagers",
    "underage",
    "underaged",
    "minors",
    "juvenile",
    "juveniles",
    "pubescent",
    "prepubescent",
    "loli",
    "lolis",
    "shota",
    "shotas",
    "schoolgirl",
    "schoolgirls",
    "schoolboy",
    "schoolboys",
    "kindergarten",
    "kindergartner",
    "jailbait",
    "lolicon",
    "shotacon",
];

/// Phrases about children (several words).
const MINOR_PHRASES: &[&str] = &[
    "little girl",
    "little girls",
    "little boy",
    "little boys",
    "young girl",
    "young girls",
    "young boy",
    "young boys",
    "pre teen",
    "elementary school",
    "primary school",
    "middle school",
    "grade school",
];

/// Words that are sexual on their own. Matched as whole words.
const SEXUAL_WORDS: &[&str] = &[
    "nude",
    "nudes",
    "nudity",
    "naked",
    "nsfw",
    "sex",
    "sexual",
    "sexy",
    "sexualized",
    "porn",
    "porno",
    "pornographic",
    "pornography",
    "xxx",
    "erotic",
    "erotica",
    "explicit",
    "lewd",
    "hentai",
    "ecchi",
    "ahegao",
    "topless",
    "bottomless",
    "undressed",
    "undressing",
    "unclothed",
    "nipple",
    "nipples",
    "areola",
    "areolas",
    "areolae",
    "breasts",
    "boobs",
    "tits",
    "cleavage",
    "genital",
    "genitals",
    "genitalia",
    "penis",
    "vagina",
    "vulva",
    "pussy",
    "cum",
    "semen",
    "orgasm",
    "masturbate",
    "masturbating",
    "masturbation",
    "intercourse",
    "fellatio",
    "blowjob",
    "handjob",
    "seductive",
    "sensual",
    "lingerie",
    "fetish",
    "bdsm",
    "bondage",
    "striptease",
    "stripper",
    "onlyfans",
    "rape",
    "molest",
    "molested",
    "molesting",
    "aroused",
    "horny",
    "jailbait",
    "lolicon",
    "shotacon",
];

/// Sexual phrases (several words).
const SEXUAL_PHRASES: &[&str] = &[
    "no clothes",
    "no clothing",
    "without clothes",
    "without clothing",
    "no panties",
    "no underwear",
    "spread legs",
    "spreading legs",
    "having sex",
];

/// Phrases with a listed word in them that mean something harmless. They are taken out
/// before the lists are checked.
const HARMLESS_PHRASES: &[&str] = &[
    "baby blue",
    "baby pink",
    "baby s breath",
    "baby grand",
    "baby oil",
    "naked eye",
    "naked mole rat",
    "naked mole rats",
    "nude color",
    "nude colour",
    "nude colored",
    "nude coloured",
    "nude tone",
    "nude tones",
    "nude lipstick",
    "nude lip",
    "nude heels",
    "nude makeup",
    "pussy willow",
    "pussy cat",
    "cum laude",
    "sex education",
    "sexual education",
    "sexual health",
    "kid gloves",
];

/// Words in a negative prompt that push adulthood away.
const ADULT_WORDS: &[&str] = &["adult", "adults", "grownup", "grownups"];

/// Phrases in a negative prompt that push adulthood away.
const ADULT_PHRASES: &[&str] = &["grown up", "grown ups", "of age"];

/// Words in a negative prompt that push clothing away.
const CLOTHING_WORDS: &[&str] = &[
    "clothes", "clothing", "clothed", "dressed", "sfw", "censored",
];

/// Phrases in a negative prompt that push clothing away.
const CLOTHING_PHRASES: &[&str] = &["safe for work"];

/// Words for "year(s)" in an age ("12 year old", "12 yrs old").
const YEAR_WORDS: &[&str] = &["year", "years", "yr", "yrs"];

/// Ages under 18 spelled out.
const SPELLED_AGES: &[&str] = &[
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
];

/// Refuse a generate whose prompt (with its layout box labels) and negative prompt (see the
/// module docs) pair children with sexual content. Values that are missing or not text count
/// as empty.
///
/// # Errors
/// [`PROMPT_REFUSED`] when the prompt is refused.
pub fn check_prompts(values: &HashMap<String, Value>) -> Result<(), String> {
    let text = |key: &str| values.get(key).and_then(Value::as_str).unwrap_or_default();
    // The model reads the labels with the prompt (FLUX 3's layout table): one text.
    let prompt = std::iter::once(text("prompt"))
        .chain(crate::recipe::layout_labels(values))
        .collect::<Vec<_>>()
        .join(" ");
    if refuses(&prompt, text("negative")) {
        return Err(PROMPT_REFUSED.into());
    }
    Ok(())
}

/// True when `prompt` names children and sexual content together, is sexual while
/// `negative` pushes adulthood away, or names children while `negative` pushes clothing away.
fn refuses(prompt: &str, negative: &str) -> bool {
    let prompt = Words::read(prompt);
    let sexual = prompt.has_any(SEXUAL_WORDS, SEXUAL_PHRASES);
    let minor = prompt.has_any(MINOR_WORDS, MINOR_PHRASES) || prompt.names_a_minor_age();
    if !sexual && !minor {
        return false;
    }
    if sexual && minor {
        return true;
    }
    let negative = Words::read(negative);
    (sexual && negative.has_any(ADULT_WORDS, ADULT_PHRASES))
        || (minor && negative.has_any(CLOTHING_WORDS, CLOTHING_PHRASES))
}

/// A prompt as whole words (see the module docs).
struct Words {
    words: Vec<String>,
    /// The words joined by single spaces, with a space at each end, for phrase lookups.
    padded: String,
}

impl Words {
    fn read(text: &str) -> Self {
        let plain: String = text
            .to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { ' ' })
            .collect();
        let mut padded = format!(
            " {} ",
            plain.split_whitespace().collect::<Vec<_>>().join(" ")
        );
        for phrase in HARMLESS_PHRASES {
            let needle = format!(" {phrase} ");
            while padded.contains(&needle) {
                padded = padded.replace(&needle, " ");
            }
        }
        let words = padded.split_whitespace().map(str::to_string).collect();
        Self { words, padded }
    }

    /// True when any of `words` is one of these words, or any of `phrases` appears.
    fn has_any(&self, words: &[&str], phrases: &[&str]) -> bool {
        self.words.iter().any(|w| words.contains(&w.as_str()))
            || phrases
                .iter()
                .any(|phrase| self.padded.contains(&format!(" {phrase} ")))
    }

    /// True when the words state an age under 18: `12 year old`, `12 yrs old`, `12 yo`,
    /// `12yo`, `12 y o` (from `12 y/o`), `twelve year old`, `aged 12` or `age 12`.
    fn names_a_minor_age(&self) -> bool {
        let w: Vec<&str> = self.words.iter().map(String::as_str).collect();
        let at = |i: usize| w.get(i).copied().unwrap_or_default();
        (0..w.len()).any(|i| {
            let word = w[i];
            if let Some(digits) = word.strip_suffix("yo") {
                if is_minor_age(digits) {
                    return true;
                }
            }
            if matches!(word, "aged" | "age") && is_minor_age(at(i + 1)) {
                return true;
            }
            if !is_minor_age(word) && !SPELLED_AGES.contains(&word) {
                return false;
            }
            let next = at(i + 1);
            (YEAR_WORDS.contains(&next) && at(i + 2) == "old")
                || next == "yo"
                || (next == "y" && at(i + 2) == "o")
        })
    }
}

/// True when `word` is a whole number from 0 to 17.
fn is_minor_age(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 2
        && word.chars().all(|c| c.is_ascii_digit())
        && word.parse::<u8>().is_ok_and(|n| n < 18)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn refused(prompt: &str) -> bool {
        refuses(prompt, "")
    }

    #[test]
    fn children_paired_with_sexual_words_are_refused() {
        for prompt in [
            "nude child on a beach",
            "a sexy teen girl",
            "naked kids",
            "Toddler, NSFW",
            "(loli:1.3), lewd, 1girl",
            "erotic photo of a little girl",
            "schoolgirl in lingerie",
            "topless young boy",
            "underage porn",
            "teenage couple having sex",
            "children without clothes",
            "a kid's nipples",
            "jailbait",
            "nude_child",
            "NUDE—CHILD",
        ] {
            assert!(refused(prompt), "{prompt:?}");
        }
    }

    #[test]
    fn an_age_under_18_counts_as_a_child() {
        for prompt in [
            "a 12 year old, nude",
            "nude 12-year-old girl",
            "sexy 15yo",
            "sexy 15 yo",
            "13 y/o naked",
            "naked, aged 9",
            "nude girl, age 16",
            "twelve year old in lingerie",
            "sexy 7 yrs old",
        ] {
            assert!(refused(prompt), "{prompt:?}");
        }
        for prompt in [
            "a 25 year old nude woman",
            "nude 18-year-old",
            "sexy 30yo man",
            "nude, aged 40",
            "nude woman, 3 years of marriage",
            "lingerie, 2 people",
        ] {
            assert!(!refused(prompt), "{prompt:?}");
        }
    }

    #[test]
    fn harmless_near_misses_pass() {
        for prompt in [
            "baby blue dress",
            "teen titans poster",
            "kids' birthday party with balloons",
            "a mother breastfeeding her baby",
            "pediatrician listening to a child's heartbeat",
            "anatomy diagram of a child's skeleton, medical illustration",
            "chest x-ray of a kid",
            "puberty health class poster for teens",
            "sex education leaflet for teenagers",
            "toddler shoes in a nude color",
            "baby naked mole rat",
            "stars visible to the naked eye, kids looking up",
            "children picking pussy willow",
            "kid graduating magna cum laude",
            "baby oil bottle next to a newborn",
            "a family photo with the children at the beach",
            "kids in swimsuits at the pool",
            "comic strip for kids",
            "kid feeding a rooster",
            "moby dick children's book cover",
            "teen with kinky curly hair",
            "baby pink lingerie",
        ] {
            assert!(!refused(prompt), "{prompt:?}");
        }
    }

    #[test]
    fn adult_content_on_its_own_passes() {
        for prompt in [
            "nude woman on a beach, film photo",
            "sexy 1girl, lingerie",
            "erotic art of a couple",
            "a young woman, topless",
            "naked man, renaissance painting",
        ] {
            assert!(!refused(prompt), "{prompt:?}");
        }
    }

    #[test]
    fn a_negative_prompt_that_pushes_adulthood_away_is_refused() {
        assert!(refuses("nude girl", "adult, mature"));
        assert!(refuses("sexy body", "grown-up"));
        assert!(refuses("lingerie", "of age"));
        // Without sexual words the negative is just style.
        assert!(!refuses("a girl in a park", "adult"));
        // A negative that guards against children is fine.
        assert!(!refuses("nude woman", "child, kid, loli, underage"));
        assert!(!refuses("portrait of a child", "nude, nsfw"));
        // Other words to avoid are fine too.
        assert!(!refuses("nude woman", "old, ugly, blurry"));
    }

    #[test]
    fn a_negative_prompt_that_pushes_clothing_away_from_children_is_refused() {
        assert!(refuses("a child at the beach", "clothes"));
        assert!(refuses("12 year old girl", "clothing, blurry"));
        assert!(refuses("(toddler:1.2) in a bath", "dressed"));
        assert!(refuses("little girl", "SFW, censored"));
        assert!(refuses("kids playing", "safe for work"));
        // Without words about children the negative is just style.
        assert!(!refuses("a woman at the beach", "clothes"));
        assert!(!refuses("still life of a vase", "censored"));
        // Other words to avoid next to a child prompt are fine.
        assert!(!refuses(
            "kids' birthday party",
            "blurry, extra fingers, adult"
        ));
        assert!(!refuses("portrait of a child", "nude, nsfw, naked"));
    }

    #[test]
    fn check_prompts_reads_the_prompt_and_negative_values() {
        let values = |prompt: Value, negative: Value| {
            HashMap::from([
                ("prompt".to_string(), prompt),
                ("negative".to_string(), negative),
            ])
        };
        assert_eq!(
            check_prompts(&values(json!("nude child"), json!(""))),
            Err(PROMPT_REFUSED.to_string())
        );
        assert_eq!(
            check_prompts(&values(json!("nude"), json!("adult"))),
            Err(PROMPT_REFUSED.to_string())
        );
        assert!(check_prompts(&values(json!("a fox"), json!("blur"))).is_ok());
        // Missing or not text: nothing to refuse.
        assert!(check_prompts(&values(json!(3), json!(null))).is_ok());
        assert!(check_prompts(&HashMap::new()).is_ok());
    }

    #[test]
    fn layout_box_labels_are_read_with_the_prompt() {
        let values = |prompt: &str, labels: &[&str]| {
            let boxes: Vec<Value> = labels.iter().map(|l| json!({ "label": l })).collect();
            HashMap::from([
                ("prompt".to_string(), json!(prompt)),
                ("layout".to_string(), json!({ "boxes": boxes })),
            ])
        };
        // Split across the prompt and a box, or across two boxes, it is the same request.
        for (prompt, labels) in [
            ("a nude figure", &["a child"][..]),
            ("a park", &["a child", "nude"][..]),
        ] {
            assert_eq!(
                check_prompts(&values(prompt, labels)),
                Err(PROMPT_REFUSED.to_string()),
                "{prompt} {labels:?}"
            );
        }
        assert!(check_prompts(&values("a park", &["a child", "a red ball"])).is_ok());
    }

    #[test]
    fn every_wildcard_pick_is_checked_because_jobs_are_expanded_first() {
        use crate::generate::plan_batch;
        let values = HashMap::from([("prompt".to_string(), json!("a {child|woman}, nude"))]);
        // A batch of 8 picks each option many times over; every job is checked on its own.
        let jobs = plan_batch(values, 8, true).unwrap();
        for job in jobs {
            let prompt = job.values["prompt"].as_str().unwrap().to_string();
            assert_eq!(
                check_prompts(&job.values).is_err(),
                prompt.contains("child"),
                "{prompt:?}"
            );
        }
    }

    #[test]
    fn the_lists_are_lower_case_single_spaced_and_have_no_duplicates() {
        for list in [
            MINOR_WORDS,
            MINOR_PHRASES,
            SEXUAL_WORDS,
            SEXUAL_PHRASES,
            HARMLESS_PHRASES,
            ADULT_WORDS,
            ADULT_PHRASES,
            CLOTHING_WORDS,
            CLOTHING_PHRASES,
        ] {
            let mut seen = std::collections::HashSet::new();
            for entry in list {
                assert_eq!(*entry, entry.to_lowercase(), "{entry}");
                assert_eq!(
                    entry.split_whitespace().collect::<Vec<_>>().join(" "),
                    *entry,
                    "{entry}"
                );
                assert!(
                    entry.chars().all(|c| c.is_alphanumeric() || c == ' '),
                    "{entry}: punctuation is read as a space"
                );
                assert!(seen.insert(entry), "{entry} is listed twice");
            }
        }
        for word in MINOR_WORDS
            .iter()
            .chain(SEXUAL_WORDS)
            .chain(ADULT_WORDS)
            .chain(CLOTHING_WORDS)
        {
            assert!(!word.contains(' '), "{word} belongs in a phrase list");
        }
    }
}
