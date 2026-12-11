use crate::blueprints::{BlueprintControl, ManifestFile};
use crate::recipe::defaults::{guidance_default, manifest_arch_defaults};
use crate::recipe::values::{default_sampler_name, default_scheduler_name, value_f64};
use crate::recipe::{arch_profile, RecipeArch};
use serde::Serialize;
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

/// Largest seed: JavaScript's `Number.MAX_SAFE_INTEGER`, so a seed survives the trip
/// through the UI and gallery metadata exactly (a bigger one would round, or wrap
/// negative as an `i64`).
pub(crate) const SEED_MAX: u64 = 9_007_199_254_740_991;

/// A Blueprint whose default steps are at most this samples in a few steps (turbo,
/// Schnell, distilled); its Steps slider stops at [`FEW_STEP_MAX`].
const FEW_STEP_DEFAULT: f64 = 10.0;
/// Most steps a few-step Blueprint offers: more only burns the image.
const FEW_STEP_MAX: f64 = 16.0;
/// A Blueprint whose default CFG is at most this is distilled to sample near CFG 1;
/// its CFG slider stops at [`LOW_CFG_MAX`].
const LOW_CFG_DEFAULT: f64 = 2.0;
/// Highest CFG a low-CFG Blueprint offers.
const LOW_CFG_MAX: f64 = 10.0;

/// Control type of a ComfyUI sampler pick. The Studio lists the names itself
/// (`frontend/lib/comfy-samplers.ts`), as the Creator does.
pub(crate) const SAMPLER_CONTROL: &str = "sampler";
/// Control type of a ComfyUI scheduler pick (see [`SAMPLER_CONTROL`]).
pub(crate) const SCHEDULER_CONTROL: &str = "scheduler";
/// Longest sampler or scheduler name taken; ComfyUI's are far shorter.
const CHOICE_NAME_MAX: usize = 64;

/// The range of one number control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NumberRange {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub integer: bool,
}

impl NumberRange {
    const fn whole(min: f64, max: f64, step: f64) -> Self {
        Self {
            min,
            max,
            step,
            integer: true,
        }
    }

    const fn decimal(min: f64, max: f64) -> Self {
        Self {
            min,
            max,
            step: 0.1,
            integer: false,
        }
    }

    /// Widen the range so the Blueprint's own default always fits.
    fn including(self, default: f64) -> Self {
        Self {
            min: self.min.min(default),
            max: self.max.max(default),
            ..self
        }
    }
}

/// The values a Blueprint's own default for one sampling setting may be saved with. The
/// Creator refuses anything else, and shows the arch's default in place of a saved value
/// outside it. Wider than the Generate slider's stock range, which grows to take the saved
/// default (see `number_range`), so any value saved here can still be sent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Type)]
pub struct SavedDefaultRange {
    /// The setting's name in messages ("Steps").
    pub label: &'static str,
    /// Lowest value; the same as the Generate slider's lowest.
    pub min: f64,
    /// Highest value.
    pub max: f64,
    /// Arrow-key step in the Creator's field.
    pub step: f64,
    /// Whole numbers only.
    pub integer: bool,
}

/// Saved-default ranges by control id, for the settings the Creator edits: Steps, CFG and
/// Guidance. Zero, negatives and empty never save: 0 steps samples nothing, and CFG or
/// guidance below 1 is not a usable setting. Exported to TypeScript as
/// `SAVED_DEFAULT_RANGES`.
pub const SAVED_DEFAULT_RANGES: [(&str, SavedDefaultRange); 3] = [
    (
        "steps",
        SavedDefaultRange {
            label: "Steps",
            min: 1.0,
            max: 150.0,
            step: 1.0,
            integer: true,
        },
    ),
    (
        "cfg",
        SavedDefaultRange {
            label: "CFG",
            min: 1.0,
            max: 30.0,
            step: 0.5,
            integer: false,
        },
    ),
    (
        "guidance",
        SavedDefaultRange {
            label: "Guidance",
            min: 1.0,
            max: 30.0,
            step: 0.5,
            integer: false,
        },
    ),
];

/// `SAVED_DEFAULT_RANGES` as TypeScript, appended to the generated bindings so the
/// Creator never keeps its own copy.
pub fn typescript_saved_default_ranges_const() -> String {
    let rows = SAVED_DEFAULT_RANGES
        .iter()
        .map(|(id, range)| {
            let row = serde_json::to_string(range).unwrap_or_default();
            format!("  {id}: {row}")
        })
        .collect::<Vec<_>>()
        .join(",\n");
    format!(
        "/** Values a Blueprint's own Steps, CFG and Guidance defaults may be saved with - generated from `recipe::SAVED_DEFAULT_RANGES`. */\n\
         export const SAVED_DEFAULT_RANGES = {{\n{rows},\n}} as const satisfies Record<string, SavedDefaultRange>\n"
    )
}

/// The range of the synthetic number control `id` for a Blueprint whose default is
/// `default`; `None` for an id that is not a number control. Steps and CFG follow the
/// model: a few-step or low-CFG Blueprint gets a short slider, a slow one a long one.
pub(crate) fn number_range(id: &str, default: f64) -> Option<NumberRange> {
    let range = match id {
        "seed" => NumberRange::whole(0.0, SEED_MAX as f64, 1.0),
        // ComfyUI latents are multiples of 8, up to its `MAX_RESOLUTION`.
        "width" | "height" => NumberRange::whole(64.0, 16_384.0, 8.0),
        "steps" => {
            let max = if default <= FEW_STEP_DEFAULT {
                FEW_STEP_MAX
            } else {
                (default * 2.0).max(50.0)
            };
            NumberRange::whole(1.0, max, 1.0)
        }
        // CFG 1 already skips the negative; below it only weakens the prompt.
        "cfg" => NumberRange::decimal(
            1.0,
            if default <= LOW_CFG_DEFAULT {
                LOW_CFG_MAX
            } else {
                20.0
            },
        ),
        "guidance" => NumberRange::decimal(1.0, 10.0),
        _ => return None,
    };
    Some(range.including(default))
}

/// UI controls for a recipe when the manifest omits `controls[]`.
pub fn synthetic_controls(manifest: &ManifestFile) -> Vec<BlueprintControl> {
    let caps = &manifest.capabilities;
    let defaults = &manifest.defaults;
    let stock = manifest_arch_defaults(manifest);
    let profile = RecipeArch::parse(&manifest.arch).map(arch_profile);
    let mut out = vec![text_control("prompt", "Prompt", None)];
    if caps.negative {
        // The Blueprint's own negative (Qwen Image 2512's model-card one), else empty.
        let negative = defaults
            .get("negative")
            .and_then(Value::as_str)
            .unwrap_or_default();
        out.push(text_control(
            "negative",
            "Negative prompt",
            Some(json!(negative)),
        ));
    }
    out.extend([
        num_control("width", "Width", "basic", defaults, json!(stock.size)),
        num_control("height", "Height", "basic", defaults, json!(stock.size)),
        num_control("seed", "Seed (0 = random)", "core", defaults, json!(0)),
        num_control("steps", "Steps", "core", defaults, json!(stock.steps)),
    ]);
    if stock.guidance.is_some() {
        // Guidance-distilled archs sample at CFG 1, so CFG is never a control. Flux
        // Schnell and Flux.2 [klein] have no guidance input either: they get neither.
        if let Some(guidance) = guidance_default(manifest) {
            out.push(num_control(
                "guidance",
                "Guidance",
                "core",
                defaults,
                json!(guidance),
            ));
        }
    } else if profile.is_none_or(|p| p.has_cfg) {
        // Not for an arch with no CFG at all (Ideogram 4.6): the control would do nothing.
        out.push(num_control(
            "cfg",
            "CFG",
            "core",
            defaults,
            json!(stock.cfg),
        ));
    }
    out.push(choice_control(
        SAMPLER_CONTROL,
        "Sampler",
        default_sampler_name(manifest),
    ));
    // Flux.2 and Ideogram 4 / 4.6 schedule with their own node: a scheduler pick would do
    // nothing.
    if profile.is_none_or(|p| p.named_scheduler) {
        out.push(choice_control(
            SCHEDULER_CONTROL,
            "Scheduler",
            default_scheduler_name(manifest),
        ));
    }
    out
}

/// A sampler or scheduler pick; its id is its type. The default is the Blueprint's own.
fn choice_control(kind: &str, label: &str, default: &str) -> BlueprintControl {
    BlueprintControl {
        id: kind.into(),
        control_type: kind.into(),
        node_id: String::new(),
        input: String::new(),
        label: label.into(),
        group: "core".into(),
        default: Some(json!(default)),
        min: None,
        max: None,
        step: None,
        integer: false,
    }
}

/// Whether `name` could be a ComfyUI sampler or scheduler id (`dpmpp_2m`, `karras`):
/// lowercase snake_case. ComfyUI itself refuses a well-formed name it does not know.
fn is_choice_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= CHOICE_NAME_MAX
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// A prompt text area.
fn text_control(id: &str, label: &str, default: Option<Value>) -> BlueprintControl {
    BlueprintControl {
        id: id.into(),
        control_type: "textarea".into(),
        node_id: String::new(),
        input: String::new(),
        label: label.into(),
        group: "prompt".into(),
        default,
        min: None,
        max: None,
        step: None,
        integer: false,
    }
}

/// A number control whose default is the Blueprint's own (when it is a number), else
/// `fallback`, with the range [`number_range`] gives it.
fn num_control(
    id: &str,
    label: &str,
    group: &str,
    defaults: &Map<String, Value>,
    fallback: Value,
) -> BlueprintControl {
    let default = defaults
        .get(id)
        .filter(|v| value_f64(v).is_some())
        .cloned()
        .unwrap_or(fallback);
    let range = value_f64(&default).and_then(|d| number_range(id, d));
    BlueprintControl {
        id: id.into(),
        control_type: "number".into(),
        node_id: String::new(),
        input: String::new(),
        label: label.into(),
        group: group.into(),
        default: Some(default),
        min: range.map(|r| r.min),
        max: range.map(|r| r.max),
        step: range.map(|r| r.step),
        integer: range.is_some_and(|r| r.integer),
    }
}

/// Check every number setting in `values` against the Blueprint's control ranges, and
/// every sampler or scheduler pick for a ComfyUI-shaped name, so a bad value fails with
/// a plain message before it reaches ComfyUI. A missing or `null` setting (or an empty
/// pick) is fine: the compiler falls back to the Blueprint default.
///
/// # Errors
/// Names the first setting that is not a number, not whole when it must be, out of
/// range, or not a sampler or scheduler name.
pub(crate) fn check_values(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
) -> Result<(), String> {
    for control in synthetic_controls(manifest) {
        let Some(raw) = values.get(&control.id).filter(|v| !v.is_null()) else {
            continue;
        };
        // "Seed (0 = random)" reads as "Seed" in a message.
        let name = control.label.split(" (").next().unwrap_or(&control.id);
        if control.control_type == SAMPLER_CONTROL || control.control_type == SCHEDULER_CONTROL {
            // The Blueprint's own name always passes, even when a custom node gave it
            // another shape (`AYS SDXL`): the Studio sends it back unchanged.
            let own = control.default.as_ref().and_then(Value::as_str);
            if !raw
                .as_str()
                .is_some_and(|s| s.is_empty() || is_choice_name(s) || Some(s) == own)
            {
                return Err(format!(
                    "{name} must be a ComfyUI {} name, not {raw}",
                    control.control_type
                ));
            }
            continue;
        }
        let (Some(min), Some(max)) = (control.min, control.max) else {
            continue;
        };
        let Some(n) = value_f64(raw).filter(|n| n.is_finite()) else {
            return Err(format!("{name} must be a number, not {raw}"));
        };
        if control.integer && n.fract() != 0.0 {
            return Err(format!("{name} must be a whole number, not {n}"));
        }
        if n < min || n > max {
            return Err(format!("{name} must be between {min} and {max}, not {n}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest(arch: &str, defaults: Value) -> ManifestFile {
        serde_json::from_value(json!({
            "id": "t",
            "name": "T",
            "category": "image",
            "runtime": "comfyui",
            "arch": arch,
            "defaults": defaults
        }))
        .expect("manifest")
    }

    fn control(controls: &[BlueprintControl], id: &str) -> Option<Value> {
        controls
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.default.clone().unwrap())
    }

    #[test]
    fn cfg_defaults_are_floats_from_the_arch_table() {
        let controls = synthetic_controls(&manifest("qwen-image", json!({})));
        assert_eq!(control(&controls, "cfg"), Some(json!(2.5)));
        let controls = synthetic_controls(&manifest("chroma", json!({})));
        assert_eq!(control(&controls, "cfg"), Some(json!(3.5)));
        assert_eq!(control(&controls, "steps"), Some(json!(26)));
        let controls = synthetic_controls(&manifest("sd15", json!({})));
        assert_eq!(control(&controls, "width"), Some(json!(512)));
    }

    #[test]
    fn the_blueprint_default_wins_over_the_arch() {
        let controls = synthetic_controls(&manifest("sd3.5", json!({ "cfg": 1.2, "steps": 4 })));
        assert_eq!(control(&controls, "cfg"), Some(json!(1.2)));
        assert_eq!(control(&controls, "steps"), Some(json!(4)));
    }

    #[test]
    fn guidance_archs_show_guidance_not_cfg() {
        let controls = synthetic_controls(&manifest("flux2", json!({})));
        assert_eq!(control(&controls, "guidance"), Some(json!(4.0)));
        assert_eq!(control(&controls, "cfg"), None);
        let controls = synthetic_controls(&manifest("flux", json!({ "guidance": 3.0 })));
        assert_eq!(control(&controls, "guidance"), Some(json!(3.0)));
    }

    #[test]
    fn flux_schnell_has_neither_guidance_nor_cfg() {
        let controls = synthetic_controls(&manifest(
            "flux",
            json!({ "fluxVariant": "schnell", "steps": 4 }),
        ));
        assert_eq!(control(&controls, "guidance"), None);
        assert_eq!(control(&controls, "cfg"), None);
        assert_eq!(control(&controls, "steps"), Some(json!(4)));
    }

    fn range(controls: &[BlueprintControl], id: &str) -> (f64, f64, f64, bool) {
        let c = controls.iter().find(|c| c.id == id).expect("control");
        (
            c.min.expect("min"),
            c.max.expect("max"),
            c.step.expect("step"),
            c.integer,
        )
    }

    #[test]
    fn steps_range_follows_the_model() {
        // Turbo / Schnell: a short slider.
        let turbo = synthetic_controls(&manifest("z-image", json!({ "steps": 8 })));
        assert_eq!(range(&turbo, "steps"), (1.0, 16.0, 1.0, true));
        let schnell = synthetic_controls(&manifest(
            "flux",
            json!({ "fluxVariant": "schnell", "steps": 4 }),
        ));
        assert_eq!(range(&schnell, "steps").1, 16.0);
        // A slow model is never capped below its own default (Krea 2 RAW is 52).
        let raw = synthetic_controls(&manifest("krea2", json!({ "steps": 52 })));
        assert_eq!(range(&raw, "steps").1, 104.0);
        let sdxl = synthetic_controls(&manifest("sdxl", json!({})));
        assert_eq!(range(&sdxl, "steps"), (1.0, 56.0, 1.0, true));
    }

    #[test]
    fn cfg_and_guidance_are_decimal_and_follow_the_model() {
        let sdxl = synthetic_controls(&manifest("sdxl", json!({})));
        assert_eq!(range(&sdxl, "cfg"), (1.0, 20.0, 0.1, false));
        let turbo = synthetic_controls(&manifest("sd3.5", json!({ "cfg": 1.2 })));
        assert_eq!(range(&turbo, "cfg"), (1.0, 10.0, 0.1, false));
        let flux = synthetic_controls(&manifest("flux", json!({})));
        assert_eq!(range(&flux, "guidance"), (1.0, 10.0, 0.1, false));
    }

    #[test]
    fn seed_and_size_are_whole_numbers() {
        let controls = synthetic_controls(&manifest("sdxl", json!({})));
        assert_eq!(range(&controls, "seed"), (0.0, SEED_MAX as f64, 1.0, true));
        assert_eq!(range(&controls, "width"), (64.0, 16_384.0, 8.0, true));
        let prompt = controls.iter().find(|c| c.id == "prompt").unwrap();
        assert_eq!(
            (prompt.min, prompt.max, prompt.integer),
            (None, None, false)
        );
    }

    #[test]
    fn a_default_outside_the_stock_range_widens_it() {
        let controls = synthetic_controls(&manifest("flux", json!({ "guidance": 12.5 })));
        assert_eq!(range(&controls, "guidance").1, 12.5);
        let controls = synthetic_controls(&manifest("sdxl", json!({ "cfg": 0.5 })));
        assert_eq!(range(&controls, "cfg").0, 0.5);
    }

    #[test]
    fn every_saved_default_range_starts_at_the_slider_floor() {
        for (id, saved) in SAVED_DEFAULT_RANGES {
            // A saved default at either end of its range: the Generate slider keeps its
            // floor (nothing below it can be saved) and stretches to take the top.
            let low = number_range(id, saved.min).expect("a number control");
            assert_eq!(low.min, saved.min, "{id}");
            assert_eq!(low.integer, saved.integer, "{id}");
            let high = number_range(id, saved.max).expect("a number control");
            assert!(high.max >= saved.max, "{id}");
            assert!(saved.min < saved.max && saved.step > 0.0, "{id}");
        }
    }

    #[test]
    fn every_arch_default_can_be_saved_in_the_creator() {
        // The Creator shows the arch's default when a saved one is missing or unusable,
        // and Save refuses what is out of range: the stock values must pass.
        let fits = |id: &str, value: f64| {
            let (_, range) = SAVED_DEFAULT_RANGES
                .iter()
                .find(|(key, _)| *key == id)
                .expect("a saved-default range");
            (range.min..=range.max).contains(&value) && (!range.integer || value.fract() == 0.0)
        };
        for arch in RecipeArch::ALL {
            let stock = crate::recipe::defaults::arch_defaults(*arch);
            assert!(fits("steps", f64::from(stock.steps)), "{arch:?} steps");
            assert!(fits("cfg", stock.cfg), "{arch:?} cfg");
            if let Some(guidance) = stock.guidance {
                assert!(fits("guidance", guidance), "{arch:?} guidance");
            }
        }
    }

    #[test]
    fn saved_default_ranges_are_exported_by_id() {
        let ts = typescript_saved_default_ranges_const();
        for want in [
            "export const SAVED_DEFAULT_RANGES = {\n",
            "  steps: {\"label\":\"Steps\",\"min\":1.0,\"max\":150.0,\"step\":1.0,\"integer\":true},\n",
            "  cfg: {\"label\":\"CFG\",\"min\":1.0,\"max\":30.0,\"step\":0.5,\"integer\":false},\n",
            "  guidance: {\"label\":\"Guidance\",",
            "} as const satisfies Record<string, SavedDefaultRange>\n",
        ] {
            assert!(ts.contains(want), "{ts}");
        }
    }

    #[test]
    fn the_negative_box_starts_with_the_blueprint_negative() {
        let mut bp = manifest("qwen-image", json!({ "negative": "blurry, low quality" }));
        bp.capabilities.negative = true;
        let controls = synthetic_controls(&bp);
        assert_eq!(
            control(&controls, "negative"),
            Some(json!("blurry, low quality"))
        );
        // No negative (or not a string): an empty box.
        for defaults in [json!({}), json!({ "negative": 3 })] {
            let mut bp = manifest("qwen-image", defaults);
            bp.capabilities.negative = true;
            assert_eq!(
                control(&synthetic_controls(&bp), "negative"),
                Some(json!(""))
            );
        }
        // A Blueprint without a negative input gets no box, whatever its defaults say.
        let none = manifest("qwen-image", json!({ "negative": "blurry" }));
        assert_eq!(control(&synthetic_controls(&none), "negative"), None);
    }

    #[test]
    fn a_junk_blueprint_default_falls_back_to_the_arch() {
        let controls = synthetic_controls(&manifest("sdxl", json!({ "steps": "lots" })));
        assert_eq!(control(&controls, "steps"), Some(json!(28)));
        assert_eq!(range(&controls, "steps").1, 56.0);
    }

    fn values(pairs: &[(&str, Value)]) -> HashMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn check_values_accepts_in_range_and_missing_settings() {
        let bp = manifest("z-image", json!({ "steps": 8, "cfg": 1 }));
        assert_eq!(check_values(&bp, &HashMap::new()), Ok(()));
        let ok = values(&[
            ("seed", json!(SEED_MAX)),
            ("steps", json!("12")),
            ("cfg", json!(2.5)),
            ("width", Value::Null),
            ("prompt", json!("a cat")),
        ]);
        assert_eq!(check_values(&bp, &ok), Ok(()));
    }

    #[test]
    fn check_values_rejects_bad_seeds() {
        let bp = manifest("sdxl", json!({}));
        let out_of_range = "Seed must be between 0 and 9007199254740991";
        for (seed, message) in [
            (json!(-1), out_of_range),
            (json!(SEED_MAX + 1), out_of_range),
            (json!(u64::MAX), out_of_range),
            (json!(1.5), "Seed must be a whole number, not 1.5"),
            (json!(""), "Seed must be a number, not \"\""),
            (json!("abc"), "Seed must be a number"),
            (json!(true), "Seed must be a number"),
        ] {
            let err = check_values(&bp, &values(&[("seed", seed.clone())]))
                .expect_err(&format!("{seed} should be refused"));
            assert!(err.starts_with(message), "{seed}: {err}");
        }
    }

    #[test]
    fn sampler_and_scheduler_picks_start_at_the_blueprint_default() {
        let pony = synthetic_controls(&manifest("pony", json!({})));
        assert_eq!(control(&pony, "sampler"), Some(json!("euler_ancestral")));
        assert_eq!(control(&pony, "scheduler"), Some(json!("karras")));
        let pick = pony.iter().find(|c| c.id == "sampler").unwrap();
        assert_eq!(
            (pick.control_type.as_str(), pick.group.as_str()),
            (SAMPLER_CONTROL, "core")
        );
        assert_eq!((pick.min, pick.max, pick.step), (None, None, None));

        // The Blueprint's own sampler wins over the arch's.
        let mut own = manifest("sdxl", json!({}));
        own.sampler = "dpmpp_2m".into();
        own.scheduler = "karras".into();
        let controls = synthetic_controls(&own);
        assert_eq!(control(&controls, "sampler"), Some(json!("dpmpp_2m")));
        assert_eq!(control(&controls, "scheduler"), Some(json!("karras")));
    }

    #[test]
    fn a_model_without_cfg_offers_no_cfg() {
        let controls = synthetic_controls(&manifest("ideogram4.6", json!({})));
        assert_eq!(control(&controls, "cfg"), None);
        assert_eq!(control(&controls, "guidance"), None);
        assert_eq!(control(&controls, "steps"), Some(json!(12)));
        // Ideogram 4 steers with CFG through its dual-model guider.
        let ideogram4 = synthetic_controls(&manifest("ideogram4", json!({})));
        assert_eq!(control(&ideogram4, "cfg"), Some(json!(7.0)));
    }

    #[test]
    fn archs_with_their_own_scheduler_node_offer_no_scheduler() {
        for arch in ["flux2", "ideogram4", "ideogram4.6"] {
            let controls = synthetic_controls(&manifest(arch, json!({})));
            assert_eq!(
                control(&controls, "sampler"),
                Some(json!("euler")),
                "{arch}"
            );
            assert_eq!(control(&controls, "scheduler"), None, "{arch}");
        }
    }

    #[test]
    fn check_values_takes_sampler_names_and_refuses_junk() {
        let bp = manifest("sdxl", json!({}));
        let ok = values(&[
            ("sampler", json!("dpmpp_2m_sde_gpu")),
            ("scheduler", json!("karras")),
        ]);
        assert_eq!(check_values(&bp, &ok), Ok(()));
        // Empty or null falls back to the Blueprint's own.
        let unset = values(&[("sampler", json!("")), ("scheduler", Value::Null)]);
        assert_eq!(check_values(&bp, &unset), Ok(()));
        for junk in [json!(3), json!("Euler A"), json!("euler\"; x"), json!(true)] {
            let err = check_values(&bp, &values(&[("sampler", junk.clone())]))
                .expect_err(&format!("{junk} should be refused"));
            assert!(
                err.starts_with("Sampler must be a ComfyUI sampler name"),
                "{junk}: {err}"
            );
        }
        let err = check_values(&bp, &values(&[("scheduler", json!("x".repeat(65)))])).unwrap_err();
        assert!(err.starts_with("Scheduler must be a ComfyUI scheduler name"));

        // A Blueprint whose own scheduler comes from a custom node keeps working: the
        // Studio sends that default back as is.
        let mut custom = manifest("sdxl", json!({}));
        custom.scheduler = "AYS SDXL".into();
        let own = values(&[("scheduler", json!("AYS SDXL"))]);
        assert_eq!(check_values(&custom, &own), Ok(()));
        let other = values(&[("scheduler", json!("AYS SD1"))]);
        assert!(check_values(&custom, &other).is_err());
    }

    #[test]
    fn check_values_rejects_out_of_range_steps_cfg_guidance_and_size() {
        let turbo = manifest("z-image", json!({ "steps": 8, "cfg": 1 }));
        let err = check_values(&turbo, &values(&[("steps", json!(30))])).unwrap_err();
        assert_eq!(err, "Steps must be between 1 and 16, not 30");
        let err = check_values(&turbo, &values(&[("steps", json!(4.5))])).unwrap_err();
        assert_eq!(err, "Steps must be a whole number, not 4.5");
        let err = check_values(&turbo, &values(&[("cfg", json!(0.8))])).unwrap_err();
        assert_eq!(err, "CFG must be between 1 and 10, not 0.8");
        let err = check_values(&turbo, &values(&[("width", json!(0))])).unwrap_err();
        assert_eq!(err, "Width must be between 64 and 16384, not 0");
        let flux = manifest("flux", json!({}));
        let err = check_values(&flux, &values(&[("guidance", json!(-2))])).unwrap_err();
        assert_eq!(err, "Guidance must be between 1 and 10, not -2");
        assert_eq!(
            check_values(&flux, &values(&[("guidance", json!(3.5))])),
            Ok(())
        );
    }
}
