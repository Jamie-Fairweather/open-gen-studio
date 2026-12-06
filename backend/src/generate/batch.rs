//! Batch generates: one Generate with a batch count of N queues N jobs, one image each. With
//! a random seed (0) every image gets its own random seed, so the batch explores N different
//! images; with a fixed seed the images take that seed and the next ones. Either way each image
//! stores the seed that makes it again.
//! Each job also expands its own wildcards (`{red|blue}`, see [`super::wildcards`]), so the
//! images of one batch can differ in words as well as in seed. A caller that sends text it did
//! not take from the user's prompt bar (Chat) turns that off, so its prompt runs as written.

use super::wildcards::{expand_wildcards, random_pick, WILDCARD_KEYS};
use crate::generate::resolve_random_seeds;
use crate::ipc::GenerateBatch;
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;

/// Most images one Generate can queue.
pub const BATCH_MAX: u32 = 8;

/// One job of a batch: its control values and, for a batch of more than one, where it sits.
#[derive(Debug, Clone, PartialEq)]
pub struct BatchJob {
    /// The values this job runs with: the Studio's values with this job's seed.
    pub values: HashMap<String, Value>,
    /// `None` for a single image: it is not part of a batch.
    pub batch: Option<GenerateBatch>,
}

/// Split one Generate into `count` jobs. A random seed (0, or none for a batch) gives every
/// job its own random seed; a fixed seed is kept by the first job and each next job takes the
/// next seed. A seed that is not a whole number is left alone for the queue check to refuse.
/// With `wildcards`, every job picks its own option for each wildcard in its prompt and
/// negative prompt; without, the prompts are kept as written, `{a|b}` and all.
///
/// # Errors
/// When `count` is 0 or above [`BATCH_MAX`].
pub fn plan_batch(
    values: HashMap<String, Value>,
    count: u32,
    wildcards: bool,
) -> Result<Vec<BatchJob>, String> {
    if wildcards {
        plan_batch_with(values, count, Some(&mut random_pick))
    } else {
        plan_batch_with(values, count, None::<&mut fn(usize) -> usize>)
    }
}

/// [`plan_batch`] with `pick` choosing each wildcard's option (see [`expand_wildcards`]), or
/// `None` to leave the wildcards as written.
fn plan_batch_with(
    values: HashMap<String, Value>,
    count: u32,
    mut pick: Option<&mut impl FnMut(usize) -> usize>,
) -> Result<Vec<BatchJob>, String> {
    if count == 0 || count > BATCH_MAX {
        return Err(format!(
            "Batch count must be between 1 and {BATCH_MAX}, not {count}"
        ));
    }
    let mut values = values;
    if count > 1 && values.get("seed").is_none_or(Value::is_null) {
        // Without a seed every job would sample the same noise and make the same image.
        values.insert("seed".into(), json!(0));
    }
    let random = resolve_random_seeds(&mut values);
    if count == 1 {
        let mut values = values;
        if let Some(pick) = pick {
            expand_job_wildcards(&mut values, pick);
        }
        return Ok(vec![BatchJob {
            values,
            batch: None,
        }]);
    }
    // A seed that is not a whole number stays as sent, so the queue check refuses it
    // just as it would for a single image.
    let base = values
        .get("seed")
        .and_then(crate::recipe::value_f64)
        .filter(|n| n.is_finite() && n.fract() == 0.0)
        .map(|n| n as i64);
    let id = Uuid::new_v4().to_string();
    Ok((0..count)
        .map(|index| {
            let mut values = values.clone();
            if random {
                // Seeds next to each other give near-identical noise on some samplers, and a
                // random batch is meant to explore: each image rolls its own seed.
                if index > 0 {
                    values.insert("seed".into(), json!(0));
                    let _ = resolve_random_seeds(&mut values);
                }
            } else if let Some(base) = base {
                values.insert("seed".into(), json!(batch_seed(base, index)));
            }
            if let Some(pick) = pick.as_deref_mut() {
                expand_job_wildcards(&mut values, pick);
            }
            BatchJob {
                values,
                batch: Some(GenerateBatch {
                    id: id.clone(),
                    index,
                    count,
                }),
            }
        })
        .collect())
}

/// Expand the wildcards in one job's prompt and negative prompt. Values that are not text
/// are left for the queue check.
fn expand_job_wildcards(
    values: &mut HashMap<String, Value>,
    pick: &mut impl FnMut(usize) -> usize,
) {
    for key in WILDCARD_KEYS {
        if let Some(Value::String(text)) = values.get_mut(key) {
            *text = expand_wildcards(text, pick);
        }
    }
}

/// The seed of image `index` in a batch whose first seed is `base`: `base + index`, wrapping
/// from the top of the seed range back to 1, so it stays a valid seed and never becomes 0
/// ("random"). A `base` outside the range is left out of range for the queue check to refuse.
fn batch_seed(base: i64, index: u32) -> i64 {
    let max = crate::recipe::SEED_MAX as i64;
    let next = base.saturating_add(i64::from(index));
    if (1..=max).contains(&base) && next > max {
        next - max
    } else {
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(seed: Value) -> HashMap<String, Value> {
        HashMap::from([
            ("prompt".to_string(), json!("a fox")),
            ("seed".to_string(), seed),
        ])
    }

    fn seeds(jobs: &[BatchJob]) -> Vec<i64> {
        jobs.iter()
            .map(|job| job.values["seed"].as_i64().unwrap())
            .collect()
    }

    #[test]
    fn a_single_image_is_one_job_with_no_batch() {
        let jobs = plan_batch(values(json!(42)), 1, true).unwrap();
        assert_eq!(
            jobs,
            vec![BatchJob {
                values: values(json!(42)),
                batch: None
            }]
        );
    }

    #[test]
    fn a_batch_queues_one_job_per_image_with_increasing_seeds() {
        let jobs = plan_batch(values(json!(42)), 4, true).unwrap();
        assert_eq!(seeds(&jobs), vec![42, 43, 44, 45]);
        let id = &jobs[0].batch.as_ref().unwrap().id;
        for (i, job) in jobs.iter().enumerate() {
            let batch = job.batch.as_ref().unwrap();
            assert_eq!((&batch.id, batch.index, batch.count), (id, i as u32, 4));
            assert_eq!(job.values["prompt"], json!("a fox"));
        }
        // Two Generates are two batches.
        let again = plan_batch(values(json!(42)), 2, true).unwrap();
        assert_ne!(&again[0].batch.as_ref().unwrap().id, id);
    }

    /// Every seed is a valid, non-random seed and no two are the same or next to each other.
    fn assert_independent_random(got: &[i64]) {
        let max = crate::recipe::SEED_MAX as i64;
        assert!(got.iter().all(|s| (1..=max).contains(s)), "{got:?}");
        for (i, a) in got.iter().enumerate() {
            for b in &got[i + 1..] {
                assert!((a - b).abs() > 1, "seeds should be independent: {got:?}");
            }
        }
    }

    #[test]
    fn a_random_seed_gives_every_image_its_own_random_seed() {
        for seed in [json!(0), json!("0")] {
            let jobs = plan_batch(values(seed), 4, true).unwrap();
            assert_independent_random(&seeds(&jobs));
        }
        // No seed at all: random too, never the same image three times.
        let jobs = plan_batch(HashMap::from([("prompt".into(), json!("a fox"))]), 3, true).unwrap();
        assert_independent_random(&seeds(&jobs));
        // A single image without a seed is left as it was.
        let single = plan_batch(HashMap::new(), 1, true).unwrap();
        assert!(!single[0].values.contains_key("seed"));
    }

    #[test]
    fn seeds_wrap_from_the_top_of_the_range_to_one() {
        let max = crate::recipe::SEED_MAX as i64;
        let jobs = plan_batch(values(json!(max - 1)), 4, true).unwrap();
        assert_eq!(seeds(&jobs), vec![max - 1, max, 1, 2]);
    }

    #[test]
    fn an_out_of_range_seed_stays_out_of_range() {
        // The queue check refuses it, as it would for a single image.
        let jobs = plan_batch(values(json!(-5)), 2, true).unwrap();
        assert_eq!(seeds(&jobs), vec![-5, -4]);
    }

    #[test]
    fn a_seed_that_is_not_a_whole_number_is_left_for_the_queue_check() {
        // One image with these seeds is refused; a batch must not quietly fix them up.
        for seed in [json!("abc"), json!(42.5), json!([1])] {
            let jobs = plan_batch(values(seed.clone()), 3, true).unwrap();
            assert!(jobs.iter().all(|job| job.values["seed"] == seed), "{seed}");
        }
        // A whole number written as text or a float still counts up.
        assert_eq!(
            seeds(&plan_batch(values(json!("42.0")), 2, true).unwrap()),
            vec![42, 43]
        );
    }

    #[test]
    fn a_null_seed_is_random_for_a_batch() {
        let got = seeds(&plan_batch(values(Value::Null), 3, true).unwrap());
        assert_independent_random(&got);
    }

    fn texts(jobs: &[BatchJob], key: &str) -> Vec<String> {
        jobs.iter()
            .map(|job| job.values[key].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn each_job_expands_its_own_wildcards() {
        let mut sent = values(json!(7));
        sent.insert("prompt".into(), json!("a {red|blue|green} car"));
        sent.insert("negative".into(), json!("{blurry|dark}"));
        // Each job picks for its prompt, then its negative.
        let mut picks = [0, 1, 1, 0, 2, 1].into_iter();
        let jobs = plan_batch_with(sent, 3, Some(&mut |_| picks.next().unwrap())).unwrap();
        assert_eq!(
            texts(&jobs, "prompt"),
            vec!["a red car", "a blue car", "a green car"]
        );
        assert_eq!(texts(&jobs, "negative"), vec!["dark", "blurry", "dark"]);
        // Seeds still count up as before.
        assert_eq!(seeds(&jobs), vec![7, 8, 9]);
    }

    #[test]
    fn a_single_image_expands_its_wildcards_too() {
        let mut sent = values(json!(1));
        sent.insert("prompt".into(), json!("{a fox|a cat} at dawn"));
        let jobs = plan_batch_with(sent, 1, Some(&mut |n| n - 1)).unwrap();
        assert_eq!(texts(&jobs, "prompt"), vec!["a cat at dawn"]);
        assert_eq!(jobs[0].batch, None);
        // The real picker always chooses one of the options.
        let mut sent = values(json!(1));
        sent.insert("prompt".into(), json!("{a|b}"));
        let jobs = plan_batch(sent, 4, true).unwrap();
        assert!(texts(&jobs, "prompt").iter().all(|p| p == "a" || p == "b"));
    }

    #[test]
    fn without_wildcards_the_prompts_stay_as_written() {
        let mut sent = values(json!(7));
        sent.insert("prompt".into(), json!("a {a|b} car"));
        sent.insert("negative".into(), json!("{blurry|dark}"));
        for count in [1, 3] {
            let jobs = plan_batch(sent.clone(), count, false).unwrap();
            assert!(texts(&jobs, "prompt").iter().all(|p| p == "a {a|b} car"));
            assert!(texts(&jobs, "negative")
                .iter()
                .all(|n| n == "{blurry|dark}"));
            // Seeds are planned just the same.
            assert_eq!(seeds(&jobs), (7..7 + i64::from(count)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn values_that_are_not_text_are_left_for_the_queue_check() {
        let mut sent = values(json!(1));
        sent.insert("prompt".into(), json!(["{a|b}"]));
        let jobs = plan_batch_with(sent, 2, Some(&mut |_| panic!("nothing to pick"))).unwrap();
        assert!(jobs
            .iter()
            .all(|job| job.values["prompt"] == json!(["{a|b}"])));
    }

    #[test]
    fn the_count_must_be_in_range() {
        for count in [0, BATCH_MAX + 1] {
            assert_eq!(
                plan_batch(values(json!(1)), count, true).unwrap_err(),
                format!("Batch count must be between 1 and {BATCH_MAX}, not {count}")
            );
        }
        assert_eq!(
            plan_batch(values(json!(1)), BATCH_MAX, true).unwrap().len(),
            8
        );
    }
}
