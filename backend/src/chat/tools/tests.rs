//! Every tool against a fake host: from a canned call to the expected job specs or result.

use super::aspect::SizeLimits;
use super::host::{BlueprintSize, ToolHost};
use super::inpaint::InpaintAfterMask;
use super::*;
use crate::blueprints::{CommercialUse, ModelLicense};
use crate::chat::agent::parse::parse_reply;
use crate::chat::choice::missing::ModelKind;
use crate::chat::choice::test_blueprint;
use crate::recipe::{arch_defaults, RecipeArch, FALLBACK_SIZE_CAPS};
use crate::upscale::{UpscaleKind, UpscaleModelInfo, DEFAULT_UPSCALE_ID};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A [`ToolHost`] with a fixed install, that records what it is asked to queue.
pub(crate) struct FakeHost {
    /// What `blueprints` lists.
    pub(crate) blueprints: Vec<Blueprint>,
    /// Every Blueprint's default size.
    pub(crate) size: BlueprintSize,
    /// The VRAM `vram_gb` reports.
    pub(crate) vram_gb: Option<f64>,
    /// The upscale catalog.
    pub(crate) upscalers: Vec<UpscaleModelInfo>,
    /// Whether WeVisOne-VL is installed.
    pub(crate) segmentation_ready: bool,
    /// Gallery item ids and their files.
    pub(crate) gallery: HashMap<String, String>,
    /// When set, every queue call is refused with this.
    pub(crate) refuse: Option<String>,
    /// Every spec queued, in order.
    pub(crate) queued: RefCell<Vec<JobSpec>>,
}

impl Default for FakeHost {
    /// Flux.2 [klein] 4B (can edit, "yes" terms) and Z-Image Turbo (can't edit, "yes"
    /// terms) installed, a plain upscaler ready, WeVisOne-VL installed, Gallery item `g-1`.
    fn default() -> Self {
        Self {
            blueprints: vec![
                licensed("z-image-turbo", "z-image", CommercialUse::Yes),
                licensed("flux2-klein-4b", "flux2", CommercialUse::Yes),
            ],
            size: BlueprintSize {
                width: 1024,
                height: 1024,
                limits: SizeLimits::default(),
                caps: FALLBACK_SIZE_CAPS,
            },
            vram_gb: Some(16.0),
            upscalers: vec![upscaler(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, true)],
            segmentation_ready: true,
            gallery: HashMap::from([("g-1".into(), "C:/lib/gallery/fox.png".into())]),
            refuse: None,
            queued: RefCell::new(Vec::new()),
        }
    }
}

impl FakeHost {
    /// Record `spec`, or refuse it.
    fn record(&self, spec: JobSpec, ids: usize) -> Result<Vec<String>, String> {
        if let Some(err) = &self.refuse {
            return Err(err.clone());
        }
        let mut queued = self.queued.borrow_mut();
        queued.push(spec);
        let n = queued.len();
        Ok((0..ids).map(|i| format!("job-{n}-{i}")).collect())
    }
}

impl ToolHost for FakeHost {
    fn blueprints(&self) -> Result<Vec<Blueprint>, String> {
        Ok(self.blueprints.clone())
    }

    fn blueprint_size(&self, _: &str) -> Result<BlueprintSize, String> {
        Ok(self.size)
    }

    fn vram_gb(&self) -> Option<f64> {
        self.vram_gb
    }

    fn upscalers(&self) -> Result<Vec<UpscaleModelInfo>, String> {
        Ok(self.upscalers.clone())
    }

    fn segmentation_ready(&self) -> Result<bool, String> {
        Ok(self.segmentation_ready)
    }

    fn gallery_path(&self, id: &str) -> Result<String, String> {
        self.gallery
            .get(id)
            .cloned()
            .ok_or_else(|| "That picture is no longer in your Gallery.".into())
    }

    fn queue_generate(&self, spec: &GenerateSpec) -> Result<Vec<String>, String> {
        self.record(JobSpec::Generate(spec.clone()), spec.count as usize)
    }

    fn queue_select_mask(&self, image_path: &str, area: &str) -> Result<String, String> {
        let spec = JobSpec::SelectMask {
            image_path: image_path.into(),
            area: area.into(),
        };
        Ok(self.record(spec, 1)?.remove(0))
    }

    fn queue_upscale(&self, source_id: &str, request: &UpscaleRequest) -> Result<String, String> {
        let spec = JobSpec::Upscale {
            source_id: source_id.into(),
            request: request.clone(),
        };
        Ok(self.record(spec, 1)?.remove(0))
    }

    fn queue_remove_background(&self, source_id: &str) -> Result<String, String> {
        let spec = JobSpec::RemoveBackground {
            source_id: source_id.into(),
        };
        Ok(self.record(spec, 1)?.remove(0))
    }
}

/// An installed Official image Blueprint `id` of `arch` with `terms`.
pub(crate) fn licensed(id: &str, arch: &str, terms: CommercialUse) -> Blueprint {
    let mut bp = test_blueprint(id, arch, "txt2img");
    bp.license = Some(ModelLicense {
        name: "Test".into(),
        url: "https://example.com/license".into(),
        commercial_use: terms,
        terms: String::new(),
    });
    bp
}

/// An upscale catalog model.
fn upscaler(id: &str, kind: UpscaleKind, ready: bool) -> UpscaleModelInfo {
    UpscaleModelInfo {
        id: id.into(),
        name: id.into(),
        description: String::new(),
        filename: format!("{id}.safetensors"),
        url: String::new(),
        scale: 4,
        kind,
        license: ModelLicense {
            name: "Test".into(),
            url: "https://example.com/license".into(),
            commercial_use: CommercialUse::Yes,
            terms: String::new(),
        },
        ready,
        is_default: false,
    }
}

/// A thread on `blueprint` with keep-untouched on, whose `img_1` is a dropped-in picture
/// and `img_2` Gallery item `g-1`.
struct Thread {
    handles: HandleTable,
    settings: ChatThreadSettings,
}

impl Thread {
    fn on(blueprint: Option<&str>) -> Self {
        let mut handles = HandleTable::new();
        handles.add(PictureRef::ChatAsset(PathBuf::from(
            "C:/lib/chat/t1/inputs/drop.png",
        )));
        handles.add(PictureRef::Gallery("g-1".into()));
        Self {
            handles,
            settings: ChatThreadSettings {
                blueprint_id: blueprint.map(str::to_string),
                keep_untouched: true,
            },
        }
    }

    fn ctx(&self) -> ToolContext<'_> {
        ToolContext {
            handles: &self.handles,
            settings: &self.settings,
            approved_blueprint_id: None,
        }
    }

    fn plan(&self, host: &FakeHost, name: &str, args: &[(&str, &str)]) -> Result<ToolStep, String> {
        plan(&call(name, args), &self.ctx(), host)
    }
}

fn call(name: &str, args: &[(&str, &str)]) -> ToolCall {
    ToolCall {
        name: name.into(),
        arguments: args
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

/// The one Generate spec a step queues.
fn generate_spec(step: &ToolStep) -> &GenerateSpec {
    match step {
        ToolStep::Queue(specs) => match specs.as_slice() {
            [JobSpec::Generate(spec)] => spec,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn message(step: ToolStep) -> String {
    match step {
        ToolStep::Result(ToolResult::Message(msg)) => msg,
        other => panic!("{other:?}"),
    }
}

fn values(pairs: Value) -> crate::JsonMap {
    serde_json::from_value(pairs).unwrap()
}

#[test]
fn generate_image_queues_one_batch_on_the_threads_blueprint_with_seed_zero() {
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    let step = thread
        .plan(&host, "generate_image", &[("prompt", "a fox in the snow")])
        .unwrap();
    assert_eq!(
        generate_spec(&step),
        &GenerateSpec {
            blueprint_id: "z-image-turbo".into(),
            values: values(json!({ "prompt": "a fox in the snow", "seed": 0 })),
            count: 1,
            keep_untouched: None,
            size: None,
        }
    );
}

#[test]
fn generate_image_makes_the_size_asked_for_and_keeps_what_it_chose() {
    use super::size::{SizeChoice, SizeRequest};
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    let plan = |args: &[(&str, &str)]| {
        let mut all = vec![("prompt", "a man on a balcony")];
        all.extend_from_slice(args);
        generate_spec(&thread.plan(&host, "generate_image", &all).unwrap()).clone()
    };
    for (args, width, height) in [
        (vec![("size", "1920x1080")], 1920, 1088),
        (vec![("size", "2048x1152")], 2048, 1152),
        (vec![("size", "1080p")], 1920, 1088),
        (vec![("size", "4K"), ("native", "true")], 3840, 2160),
        (vec![("size", "720p"), ("aspect", "1:1")], 720, 720),
        (vec![("size", "2048")], 2048, 2048),
        (vec![("size", "2048"), ("aspect", "9:16")], 1152, 2048),
        (
            vec![("size", "higher resolution"), ("native", "true")],
            4096,
            4096,
        ),
        (
            vec![("size", "max"), ("aspect", "16:9"), ("native", "true")],
            4096,
            2304,
        ),
        (vec![("aspect", "1920x1080")], 1920, 1088),
    ] {
        let spec = plan(&args);
        assert_eq!(spec.values.0["width"], width, "{args:?}");
        assert_eq!(spec.values.0["height"], height, "{args:?}");
        let choice = *spec.size.expect("the choice rides along");
        assert_eq!((choice.width, choice.height), (width, height), "{args:?}");
    }
    // A size and an aspect that disagree: the size wins, and the result will say so.
    let spec = plan(&[("size", "1920x1080"), ("aspect", "1:1")]);
    assert_eq!(
        spec.size.as_deref(),
        Some(&SizeChoice {
            asked: SizeRequest::Exact {
                width: 1920,
                height: 1080
            },
            width: 1920,
            height: 1088,
            aspect: None,
            capped: false,
            overrode: Some(super::aspect::SQUARE),
            upscaled_to: None,
        })
    );
    // Above the maximum: the largest size at that shape.
    let spec = plan(&[("size", "8000x6000"), ("native", "true")]);
    assert!(spec.size.as_ref().unwrap().capped);
    assert_eq!(
        (
            spec.values.0["width"].clone(),
            spec.values.0["height"].clone()
        ),
        (json!(4096), json!(3072))
    );
    // Without a size, nothing rides along.
    assert_eq!(plan(&[("aspect", "16:9")]).size, None);
}

#[test]
fn generate_image_sizes_keep_the_blueprints_limits() {
    let host = FakeHost {
        size: BlueprintSize {
            width: 1024,
            height: 1024,
            limits: SizeLimits {
                max_width: Some(2048),
                max_height: Some(2048),
                ..SizeLimits::default()
            },
            caps: FALLBACK_SIZE_CAPS,
        },
        ..FakeHost::default()
    };
    let thread = Thread::on(Some("z-image-turbo"));
    let step = thread
        .plan(
            &host,
            "generate_image",
            &[("prompt", "a man on a balcony"), ("size", "4K")],
        )
        .unwrap();
    let spec = generate_spec(&step);
    assert_eq!(spec.values.0["width"], 2048);
    assert_eq!(spec.values.0["height"], 1152);
    assert!(spec.size.as_ref().unwrap().capped);
}

/// A host whose Blueprint makes 1024 × 1024 with `arch`'s caps and ComfyUI's control range.
fn host_on(arch: RecipeArch) -> FakeHost {
    FakeHost {
        size: BlueprintSize {
            width: 1024,
            height: 1024,
            limits: SizeLimits {
                min_width: Some(64),
                max_width: Some(16_384),
                min_height: Some(64),
                max_height: Some(16_384),
            },
            caps: arch_defaults(arch).size_caps,
        },
        ..FakeHost::default()
    }
}

#[test]
fn as_big_as_it_goes_on_a_small_model_is_its_own_largest_not_4096() {
    let host = host_on(RecipeArch::Sdxl);
    let thread = Thread::on(Some("z-image-turbo"));
    let step = thread
        .plan(
            &host,
            "generate_image",
            &[("prompt", "a fox"), ("size", "as big as possible")],
        )
        .unwrap();
    assert!(matches!(queue(step, &host), Queued::Jobs(ids) if ids.len() == 1));
    let queued = host.queued.borrow();
    let [JobSpec::Generate(spec)] = queued.as_slice() else {
        panic!("{queued:?}");
    };
    assert_eq!(
        (&spec.values.0["width"], &spec.values.0["height"]),
        (&json!(1024), &json!(1024))
    );
    let choice = spec.size.as_deref().unwrap();
    assert!(!choice.capped);
    assert_eq!(
        choice.note(Some((1024, 1024))).unwrap(),
        "1024x1024 is the largest size this Blueprint makes. An upscale can make it bigger."
    );
    // 4K is more than it makes: made at its largest 16:9, and the result says so.
    let step = thread
        .plan(
            &host,
            "generate_image",
            &[("prompt", "a fox"), ("size", "4K")],
        )
        .unwrap();
    let choice = *generate_spec(&step).size.as_deref().unwrap();
    assert!(choice.capped);
    assert_eq!((choice.width, choice.height), (1344, 768));
    assert!(choice
        .note(None)
        .unwrap()
        .contains("an upscale can make it bigger"));
}

/// The text a step passes on as a plain message.
fn asks(step: ToolStep) -> String {
    let msg = message(step);
    assert!(msg.starts_with("Nothing was made yet."), "{msg}");
    msg
}

#[test]
fn a_very_large_size_asks_native_or_upscaled_first() {
    let host = host_on(RecipeArch::Flux3);
    let thread = Thread::on(Some("z-image-turbo"));
    for size in ["4K", "max", "largest", "3000x2000"] {
        let step = thread
            .plan(
                &host,
                "generate_image",
                &[("prompt", "a fox"), ("size", size)],
            )
            .unwrap();
        asks(step);
        assert!(host.queued.borrow().is_empty(), "{size}: nothing is queued");
    }
    let msg = asks(
        thread
            .plan(
                &host,
                "generate_image",
                &[("prompt", "a fox"), ("size", "4K")],
            )
            .unwrap(),
    );
    assert_eq!(
        msg,
        format!(
            "Nothing was made yet. 3840x2160 is a very large picture, slow to make at full \
             size. Ask the user one short question with two choices, and make nothing until \
             they answer: native 3840x2160, made at full size by the model, with the most \
             detail but slow; or made at 1920x1088, then upscaled with {DEFAULT_UPSCALE_ID} \
             to 3840x2160, which is quicker. Both end at 3840x2160. When they answer, call \
             generate_image again with the same prompt and size 3840x2160: for native, native \
             true; for the quicker one, upscale true."
        )
    );
    // A 2x upscaler offers the same: half the size, finished at 4K, not 8K.
    let x2 = FakeHost {
        upscalers: vec![UpscaleModelInfo {
            scale: 2,
            ..upscaler("realesrgan-x2plus", UpscaleKind::Sr, true)
        }],
        ..host_on(RecipeArch::Flux3)
    };
    let msg = asks(
        thread
            .plan(
                &x2,
                "generate_image",
                &[("prompt", "a fox"), ("size", "4K")],
            )
            .unwrap(),
    );
    assert!(
        msg.contains(
            "or made at 1920x1088, then upscaled with realesrgan-x2plus to 3840x2160, which is \
             quicker."
        ),
        "{msg}"
    );
    // With no upscaler, the quicker way says it shows the Install card first.
    let bare = FakeHost {
        upscalers: vec![upscaler(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, false)],
        ..host_on(RecipeArch::Flux3)
    };
    let msg = asks(
        thread
            .plan(
                &bare,
                "generate_image",
                &[("prompt", "a fox"), ("size", "4K")],
            )
            .unwrap(),
    );
    assert!(
        msg.contains(
            "No upscaler is installed yet, so this choice first shows them an Install \
             card"
        ),
        "{msg}"
    );
    // A size of 2K or less never asks, even where the caps allow more.
    for size in ["2048", "1440p", "2048x2048"] {
        let step = thread
            .plan(
                &host,
                "generate_image",
                &[("prompt", "a fox"), ("size", size)],
            )
            .unwrap();
        generate_spec(&step);
    }
}

#[test]
fn the_native_answer_makes_it_at_full_size() {
    let host = host_on(RecipeArch::Flux3);
    let thread = Thread::on(Some("z-image-turbo"));
    // The answer to the question, and the user who already said "native 4K".
    for args in [
        [("size", "3840x2160"), ("native", "true")],
        [("size", "4K"), ("native", "true")],
    ] {
        let mut all = vec![("prompt", "a fox")];
        all.extend_from_slice(&args);
        let step = thread.plan(&host, "generate_image", &all).unwrap();
        let spec = generate_spec(&step);
        assert_eq!(spec.values.0["width"], 3840, "{args:?}");
        assert_eq!(spec.values.0["height"], 2160, "{args:?}");
        assert!(!spec.values.0.contains_key("upscale"));
    }
    // "largest" on FLUX 3 Image Klein, natively: its full 4K.
    let step = thread
        .plan(
            &host,
            "generate_image",
            &[("prompt", "a fox"), ("size", "largest"), ("native", "true")],
        )
        .unwrap();
    let spec = generate_spec(&step);
    assert_eq!(
        (&spec.values.0["width"], &spec.values.0["height"]),
        (&json!(4096), &json!(4096))
    );
}

#[test]
fn the_upscale_answer_makes_it_smaller_then_upscales_it_in_the_same_job() {
    let host = host_on(RecipeArch::Flux3);
    let thread = Thread::on(Some("z-image-turbo"));
    let x2 = FakeHost {
        upscalers: vec![UpscaleModelInfo {
            scale: 2,
            ..upscaler("realesrgan-x2plus", UpscaleKind::Sr, true)
        }],
        ..host_on(RecipeArch::Flux3)
    };
    // "2K then upscaled to 4K": the answer to the question (its exact size), and the user who
    // already said so (4K), with a 4x and with a 2x upscaler. Made at half the size, then
    // upscaled and scaled to exactly 4K, never 8K.
    for (host, model) in [(&host, DEFAULT_UPSCALE_ID), (&x2, "realesrgan-x2plus")] {
        for size in ["3840x2160", "4K"] {
            let step = thread
                .plan(
                    host,
                    "generate_image",
                    &[("prompt", "a fox"), ("size", size), ("upscale", "true")],
                )
                .unwrap();
            let spec = generate_spec(&step);
            let values = &spec.values.0;
            assert_eq!(values["width"], 1920, "{model} {size}");
            assert_eq!(values["height"], 1088, "{model} {size}");
            assert_eq!(values["upscale"]["modelId"], json!(model), "{size}");
            assert_eq!(values["upscale"]["usdu"], json!(false));
            assert_eq!(
                values["upscale"]["target"],
                json!({ "width": 3840, "height": 2160 }),
                "{model} {size}"
            );
            let choice = spec.size.as_deref().unwrap();
            assert_eq!(choice.upscaled_to, Some((3840, 2160)));
            // The reply states the size asked for, read back or not.
            let note = "It was made at 1920x1088, then upscaled to 3840x2160. Tell the user \
                        it is 3840x2160.";
            assert_eq!(choice.note(Some((3840, 2160))).as_deref(), Some(note));
            assert_eq!(choice.note(None).as_deref(), Some(note));
        }
    }
    // A square 4K on FLUX 3 Image Klein: made at 2048 x 2048, finished at 4096 x 4096.
    let step = thread
        .plan(
            &host,
            "generate_image",
            &[
                ("prompt", "a fox"),
                ("size", "4096x4096"),
                ("upscale", "true"),
            ],
        )
        .unwrap();
    let values = &generate_spec(&step).values.0;
    assert_eq!(
        (&values["width"], &values["height"]),
        (&json!(2048), &json!(2048))
    );
    assert_eq!(
        values["upscale"]["target"],
        json!({ "width": 4096, "height": 4096 })
    );
    // Upscaled without a size: the Blueprint's size, upscaled as far as the upscaler goes.
    let step = thread
        .plan(
            &host,
            "generate_image",
            &[("prompt", "a fox"), ("upscale", "true")],
        )
        .unwrap();
    let spec = generate_spec(&step);
    assert!(!spec.values.0.contains_key("width"));
    assert_eq!(spec.values.0["upscale"].get("target"), Some(&Value::Null));
    assert!(spec.size.is_none());
    // With no upscaler installed, the chat shows the Install card and nothing is queued.
    let bare = FakeHost {
        upscalers: Vec::new(),
        ..host_on(RecipeArch::Flux3)
    };
    let step = thread
        .plan(
            &bare,
            "generate_image",
            &[("prompt", "a fox"), ("size", "2K"), ("upscale", "true")],
        )
        .unwrap();
    let needs = needs_model(step);
    assert_eq!(
        (needs.kind, needs.id.as_str(), needs.purpose),
        (
            ModelKind::Upscale,
            DEFAULT_UPSCALE_ID,
            ModelPurpose::Upscale
        )
    );
    assert!(bare.queued.borrow().is_empty());
}

#[test]
fn generate_image_turns_an_aspect_into_a_size() {
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    for (aspect, width, height) in [
        ("1:1", 1024, 1024),
        ("16:9", 1280, 720),
        ("9:16", 720, 1280),
        ("widescreen", 1280, 720),
        ("portrait", 864, 1152),
        ("landscape", 1152, 864),
        ("cinematic", 1568, 672),
    ] {
        let step = thread
            .plan(
                &host,
                "generate_image",
                &[("prompt", "a man on a balcony"), ("aspect", aspect)],
            )
            .unwrap();
        let spec = generate_spec(&step);
        assert_eq!(spec.values.0["width"], width, "{aspect}");
        assert_eq!(spec.values.0["height"], height, "{aspect}");
    }
    // A ratio it doesn't make is the model's to fix, with the ratios listed.
    let err = thread
        .plan(
            &host,
            "generate_image",
            &[("prompt", "a fox"), ("aspect", "5:4")],
        )
        .unwrap_err();
    assert!(err.contains("16:9") && err.contains("5:4"), "{err}");
}

#[test]
fn edit_image_with_an_aspect_queues_nothing_and_asks_for_a_new_picture() {
    let host = FakeHost::default();
    let thread = Thread::on(Some("flux2-klein-4b"));
    let err = thread
        .plan(
            &host,
            "edit_image",
            &[
                ("image", "img_2"),
                ("instruction", "make it 16:9"),
                ("aspect", "16:9"),
            ],
        )
        .unwrap_err();
    assert!(err.contains("call generate_image"), "{err}");
    assert!(err.contains("aspect 16:9"), "{err}");
    assert!(host.queued.borrow().is_empty());
}

#[test]
fn the_recorded_gate_count_of_two_queues_two_pictures() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/chat/agent/fixtures/recorded/x5_generate_count.txt");
    let answer = std::fs::read_to_string(path).unwrap();
    let reply = parse_reply(&answer, "", false).unwrap();
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    let step = plan(reply.call.as_ref().unwrap(), &thread.ctx(), &host).unwrap();
    assert_eq!(generate_spec(&step).count, 2);
    match queue(step, &host) {
        Queued::Jobs(ids) => assert_eq!(ids.len(), 2),
        other => panic!("{other:?}"),
    }

    for bad in ["two", "9"] {
        let err = thread
            .plan(
                &host,
                "generate_image",
                &[("prompt", "a fox"), ("count", bad)],
            )
            .unwrap_err();
        assert_eq!(
            err,
            format!("count must be a whole number from 1 to 4, not \"{bad}\".")
        );
    }
    assert_eq!(host.queued.borrow().len(), 1);
}

#[test]
fn braces_survive_into_the_queued_prompt() {
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    let prompt = "a {red|blue} fox, {\"k\": 1}";
    let step = thread
        .plan(&host, "generate_image", &[("prompt", prompt)])
        .unwrap();
    assert!(matches!(queue(step, &host), Queued::Jobs(_)));
    let queued = host.queued.borrow();
    match queued.as_slice() {
        [JobSpec::Generate(spec)] => assert_eq!(spec.values.0["prompt"], prompt),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_thread_without_a_blueprint_uses_the_first_installed_and_a_gone_one_says_so() {
    let host = FakeHost::default();
    let none = Thread::on(None);
    let step = none
        .plan(&host, "generate_image", &[("prompt", "a fox")])
        .unwrap();
    assert_eq!(generate_spec(&step).blueprint_id, "z-image-turbo");

    let gone = Thread::on(Some("sdxl-base"));
    let msg = message(
        gone.plan(&host, "generate_image", &[("prompt", "a fox")])
            .unwrap(),
    );
    assert_eq!(
        msg,
        "This chat's Blueprint is no longer in the Catalog. Pick another Blueprint with the \
         Blueprint button next to Thinking, under the message box."
    );

    // One that makes something else points at the picker too.
    let mut host = FakeHost::default();
    host.blueprints[0].category = crate::media::MediaCategory::Video;
    let video = Thread::on(Some("z-image-turbo"));
    let msg = message(
        video
            .plan(&host, "generate_image", &[("prompt", "a fox")])
            .unwrap(),
    );
    assert_eq!(
        msg,
        format!("z-image-turbo doesn't make pictures. {PICK_IN_PICKER}")
    );
}

#[test]
fn a_thread_blueprint_that_is_not_installed_is_offered_again() {
    let mut host = FakeHost::default();
    host.blueprints[0].models_ready = 0;
    host.blueprints[0].total_size_bytes = Some(12_000_000_000);
    let uninstalled = Thread::on(Some("z-image-turbo"));
    let want = |purpose| NeedsModel {
        kind: ModelKind::Blueprint,
        id: "z-image-turbo".into(),
        name: "z-image-turbo".into(),
        size_bytes: Some(12_000_000_000),
        purpose,
    };
    let needs = needs_model(
        uninstalled
            .plan(&host, "generate_image", &[("prompt", "a fox")])
            .unwrap(),
    );
    assert_eq!(needs, want(ModelPurpose::Generate));
    assert!(
        needs
            .message()
            .starts_with("Making pictures needs z-image-turbo, which isn't installed."),
        "{}",
        needs.message()
    );
    // An inpaint runs on it too.
    let needs = needs_model(
        uninstalled
            .plan(
                &host,
                "inpaint",
                &[("image", "img_2"), ("area", "sky"), ("prompt", "storm")],
            )
            .unwrap(),
    );
    assert_eq!(needs, want(ModelPurpose::Inpaint));
    assert!(host.queued.borrow().is_empty());
}

#[test]
fn with_no_blueprint_installed_generate_image_offers_one_that_can_also_edit() {
    let mut host = FakeHost::default();
    for bp in &mut host.blueprints {
        bp.models_ready = 0;
    }
    let none = Thread::on(None);
    let needs = needs_model(
        none.plan(&host, "generate_image", &[("prompt", "a fox")])
            .unwrap(),
    );
    assert_eq!(
        (needs.kind, needs.id.as_str(), needs.purpose),
        (
            ModelKind::Blueprint,
            "flux2-klein-4b",
            ModelPurpose::Generate
        )
    );
    // Nothing listed at all: the plain message.
    let empty = FakeHost {
        blueprints: Vec::new(),
        ..FakeHost::default()
    };
    assert_eq!(
        message(
            none.plan(&empty, "generate_image", &[("prompt", "a fox")])
                .unwrap()
        ),
        NO_IMAGE_BLUEPRINT
    );
}

#[test]
fn edit_image_queues_an_edit_with_keep_untouched_from_the_thread() {
    let host = FakeHost::default();
    let mut thread = Thread::on(Some("flux2-klein-4b"));
    let step = thread
        .plan(
            &host,
            "edit_image",
            &[("image", "img_2"), ("instruction", "make the coat red")],
        )
        .unwrap();
    let spec = generate_spec(&step);
    assert_eq!(spec.blueprint_id, "flux2-klein-4b");
    assert_eq!(spec.count, 1);
    assert_eq!(spec.values.0["prompt"], "make the coat red");
    assert_eq!(spec.values.0["seed"], 0);
    let img2img = &spec.values.0["img2img"];
    assert_eq!(img2img["path"], "C:/lib/gallery/fox.png");
    assert_eq!(img2img["sourceId"], "g-1");
    assert_eq!(img2img["edit"], true);
    // The request reads back as an Edit the queue accepts.
    let request = crate::recipe::read_img2img(&spec.values.0)
        .unwrap()
        .unwrap();
    assert!(request.edit);
    assert_eq!(request.mask(), None);
    let keep = spec.keep_untouched.as_ref().unwrap();
    assert!(keep.on);
    assert_eq!(keep, &KeepUntouchedParams::default());
    assert!(!spec.values.0.contains_key("keepUntouched"));

    // A dropped-in picture edits too, with no Gallery id; the thread's setting rides along.
    thread.settings.keep_untouched = false;
    let step = thread
        .plan(
            &host,
            "edit_image",
            &[("image", "img_1"), ("instruction", "make it night")],
        )
        .unwrap();
    let spec = generate_spec(&step);
    assert_eq!(
        spec.values.0["img2img"]["path"],
        "C:/lib/chat/t1/inputs/drop.png"
    );
    assert_eq!(spec.values.0["img2img"]["sourceId"], Value::Null);
    assert!(!spec.keep_untouched.as_ref().unwrap().on);
}

#[test]
fn the_threads_keep_untouched_setting_reaches_the_queue() {
    let host = FakeHost::default();
    let chat = crate::ipc::ChatJobRef {
        thread_id: "t1".into(),
        message_id: "m1".into(),
    };
    for on in [true, false] {
        let mut thread = Thread::on(Some("flux2-klein-4b"));
        thread.settings.keep_untouched = on;
        let step = thread
            .plan(
                &host,
                "edit_image",
                &[("image", "img_2"), ("instruction", "make it red")],
            )
            .unwrap();
        let req = host::queue_request(generate_spec(&step), &chat, Some("make it red"));
        assert_eq!(
            req.keep_untouched.as_ref().map(|k| k.on),
            Some(on),
            "on: {on}"
        );
        assert_eq!(req.chat.as_ref(), Some(&chat));
        assert_eq!(req.instruction.as_deref(), Some("make it red"));
        assert!(!req.wildcards, "the model's braces run as written");
        assert!(!req.values.0.contains_key("keepUntouched"));
    }
    // A new picture runs no pass.
    let step = Thread::on(Some("z-image-turbo"))
        .plan(&host, "generate_image", &[("prompt", "a fox")])
        .unwrap();
    let req = host::queue_request(generate_spec(&step), &chat, None);
    assert_eq!(req.keep_untouched, None);
}

#[test]
fn edit_image_switches_to_a_blueprint_that_can_edit() {
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    let step = thread
        .plan(
            &host,
            "edit_image",
            &[("image", "img_2"), ("instruction", "add a hat")],
        )
        .unwrap();
    assert_eq!(generate_spec(&step).blueprint_id, "flux2-klein-4b");
}

/// `bp`, listed in the Catalog but with none of its models downloaded.
fn not_installed(mut bp: Blueprint) -> Blueprint {
    bp.models_ready = 0;
    bp
}

#[test]
fn with_no_edit_blueprint_edit_image_offers_the_recommended_one() {
    let mut klein = not_installed(licensed("flux2-klein-4b", "flux2", CommercialUse::Yes));
    klein.name = "Flux.2 [klein] 4B".into();
    klein.requires_hf_token = true;
    klein.total_size_bytes = Some(7_750_000_000);
    let host = FakeHost {
        blueprints: vec![
            licensed("z-image-turbo", "z-image", CommercialUse::Yes),
            not_installed(licensed("flux2-dev", "flux2", CommercialUse::No)),
            klein,
        ],
        ..FakeHost::default()
    };
    let thread = Thread::on(Some("z-image-turbo"));
    let needs = needs_model(
        thread
            .plan(
                &host,
                "edit_image",
                &[("image", "img_2"), ("instruction", "add a hat")],
            )
            .unwrap(),
    );
    // The one whose terms are no stricter than the thread's; its Hugging Face gate is the
    // Catalog install's to ask about.
    assert_eq!(
        needs,
        NeedsModel {
            kind: ModelKind::Blueprint,
            id: "flux2-klein-4b".into(),
            name: "Flux.2 [klein] 4B".into(),
            size_bytes: Some(7_750_000_000),
            purpose: ModelPurpose::Edit,
        }
    );
    assert!(host.queued.borrow().is_empty());
}

#[test]
fn with_no_edit_blueprint_listed_edit_image_gives_the_plain_message() {
    let host = FakeHost {
        blueprints: vec![licensed("z-image-turbo", "z-image", CommercialUse::Yes)],
        ..FakeHost::default()
    };
    let thread = Thread::on(Some("z-image-turbo"));
    let msg = message(
        thread
            .plan(
                &host,
                "edit_image",
                &[("image", "img_2"), ("instruction", "add a hat")],
            )
            .unwrap(),
    );
    assert_eq!(
        msg,
        "No installed Blueprint can edit pictures. Install one that can, such as Flux.2 [klein] 4B."
    );
}

#[test]
fn a_stricter_licence_asks_first() {
    let host = FakeHost {
        blueprints: vec![
            licensed("z-image-turbo", "z-image", CommercialUse::Yes),
            licensed("flux3-image-klein", "flux3", CommercialUse::RevenueCap),
        ],
        ..FakeHost::default()
    };
    let thread = Thread::on(Some("z-image-turbo"));
    let step = thread
        .plan(
            &host,
            "edit_image",
            &[("image", "img_2"), ("instruction", "add a hat")],
        )
        .unwrap();
    assert_eq!(
        step,
        ToolStep::Result(ToolResult::NeedsConfirmation {
            from: "z-image-turbo".into(),
            to: "flux3-image-klein".into(),
            from_terms: Terms::Licensed(CommercialUse::Yes),
            to_terms: Terms::Licensed(CommercialUse::RevenueCap),
        })
    );
    // Nothing is queued while the user is asked.
    assert!(matches!(queue(step, &host), Queued::Result(_)));
    assert!(host.queued.borrow().is_empty());
}

#[test]
fn a_switch_the_user_approved_runs_without_asking_again() {
    let host = FakeHost {
        blueprints: vec![
            licensed("z-image-turbo", "z-image", CommercialUse::Yes),
            licensed("flux3-image-klein", "flux3", CommercialUse::RevenueCap),
        ],
        ..FakeHost::default()
    };
    let thread = Thread::on(Some("z-image-turbo"));
    let edit = call(
        "edit_image",
        &[("image", "img_2"), ("instruction", "add a hat")],
    );
    let approved = |id| ToolContext {
        approved_blueprint_id: Some(id),
        ..thread.ctx()
    };
    let step = plan(&edit, &approved("flux3-image-klein"), &host).unwrap();
    assert_eq!(generate_spec(&step).blueprint_id, "flux3-image-klein");
    // A yes to some other Blueprint doesn't count for this switch.
    let step = plan(&edit, &approved("flux2-dev"), &host).unwrap();
    assert!(matches!(
        step,
        ToolStep::Result(ToolResult::NeedsConfirmation { .. })
    ));
}

#[test]
fn inpaint_queues_select_mask_then_follows_up_with_the_inpaint() {
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    let step = thread
        .plan(
            &host,
            "inpaint",
            &[
                ("image", "img_2"),
                ("area", "the sky"),
                ("prompt", "a stormy sunset sky"),
            ],
        )
        .unwrap();
    let after = InpaintAfterMask {
        blueprint_id: "z-image-turbo".into(),
        prompt: "a stormy sunset sky".into(),
        path: "C:/lib/gallery/fox.png".into(),
        source_id: Some("g-1".into()),
        denoise: 1.0,
    };
    assert_eq!(
        step,
        ToolStep::QueueThen {
            first: JobSpec::SelectMask {
                image_path: "C:/lib/gallery/fox.png".into(),
                area: "the sky".into(),
            },
            then: FollowUp::InpaintAfterMask(after.clone()),
        }
    );

    // Only the Select by name job is queued now.
    match queue(step, &host) {
        Queued::JobThen { job_id, then } => {
            assert_eq!(job_id, "job-1-0");
            assert_eq!(then, FollowUp::InpaintAfterMask(after.clone()));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(host.queued.borrow().len(), 1);

    // The follow-up, once the mask exists: a full-strength inpaint around the mask.
    let JobSpec::Generate(spec) = after.job_spec("C:/lib/prompt-tools/mask.png") else {
        panic!("a Generate job");
    };
    assert_eq!(spec.blueprint_id, "z-image-turbo");
    assert_eq!(spec.keep_untouched, None);
    assert_eq!(spec.values.0["prompt"], "a stormy sunset sky");
    let request = crate::recipe::read_img2img(&spec.values.0)
        .unwrap()
        .unwrap();
    assert_eq!(request.mask(), Some("C:/lib/prompt-tools/mask.png"));
    assert_eq!(request.denoise, Some(1.0));
    assert_eq!(request.source_id.as_deref(), Some("g-1"));
    assert_eq!(spec.values.0["img2img"]["inpaintArea"], "mask");
    assert!(!request.edit);
}

#[test]
fn inpaint_takes_a_lower_strength_and_works_on_dropped_pictures() {
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    let step = thread
        .plan(
            &host,
            "inpaint",
            &[
                ("image", "img_1"),
                ("area", "the hat"),
                ("prompt", "a slightly darker hat"),
                ("strength", "0.6"),
            ],
        )
        .unwrap();
    match step {
        ToolStep::QueueThen {
            first: JobSpec::SelectMask { image_path, .. },
            then: FollowUp::InpaintAfterMask(after),
        } => {
            assert_eq!(image_path, "C:/lib/chat/t1/inputs/drop.png");
            assert_eq!(after.source_id, None);
            assert_eq!(after.denoise, 0.6);
        }
        other => panic!("{other:?}"),
    }
    let err = thread
        .plan(
            &host,
            "inpaint",
            &[
                ("image", "img_1"),
                ("area", "the hat"),
                ("prompt", "a hat"),
                ("strength", "a bit"),
            ],
        )
        .unwrap_err();
    assert_eq!(
        err,
        "strength must be a number from 0.05 to 1, not \"a bit\"."
    );
}

#[test]
fn without_wevisone_vl_inpaint_and_remove_background_offer_it_to_install() {
    let host = FakeHost {
        segmentation_ready: false,
        ..FakeHost::default()
    };
    let thread = Thread::on(Some("z-image-turbo"));
    let entry = crate::control_models::segmentation_entry();
    let want = |purpose| NeedsModel {
        kind: ModelKind::ControlModel,
        id: crate::control_models::SEGMENTATION_ENTRY_ID.into(),
        name: entry.name.into(),
        size_bytes: None,
        purpose,
    };
    let needs = needs_model(
        thread
            .plan(
                &host,
                "inpaint",
                &[("image", "img_2"), ("area", "sky"), ("prompt", "storm")],
            )
            .unwrap(),
    );
    assert_eq!(needs, want(ModelPurpose::SelectArea));
    let needs = needs_model(
        thread
            .plan(&host, "remove_background", &[("image", "img_2")])
            .unwrap(),
    );
    assert_eq!(needs, want(ModelPurpose::RemoveBackground));
    assert!(
        needs.message().starts_with(
            "Removing the background needs WeVisOne-VL 4B, which isn't installed. The chat \
             now shows the user an Install card for WeVisOne-VL 4B."
        ),
        "{}",
        needs.message()
    );
    assert!(host.queued.borrow().is_empty());
}

#[test]
fn remove_background_queues_a_gallery_picture() {
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    let step = thread
        .plan(&host, "remove_background", &[("image", "img_2")])
        .unwrap();
    assert_eq!(
        step,
        ToolStep::Queue(vec![JobSpec::RemoveBackground {
            source_id: "g-1".into()
        }])
    );
}

#[test]
fn an_uploaded_picture_is_refused_by_remove_background_and_upscale() {
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    for (tool, args) in [
        ("remove_background", vec![("image", "img_1")]),
        ("upscale", vec![("image", "img_1"), ("refine", "true")]),
    ] {
        let msg = message(thread.plan(&host, tool, &args).unwrap());
        assert_eq!(
            msg, "This works on pictures in your Gallery. Edit or generate from it first.",
            "{tool}"
        );
    }
}

#[test]
fn upscale_queues_the_chosen_upscaler_and_refine() {
    let host = FakeHost {
        upscalers: vec![
            upscaler("seedvr2-3b", UpscaleKind::Seedvr2, true),
            upscaler(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, true),
        ],
        ..FakeHost::default()
    };
    let thread = Thread::on(Some("z-image-turbo"));
    let step = thread
        .plan(&host, "upscale", &[("image", "img_2"), ("refine", "true")])
        .unwrap();
    assert_eq!(
        step,
        ToolStep::Queue(vec![JobSpec::Upscale {
            source_id: "g-1".into(),
            request: UpscaleRequest {
                model_id: DEFAULT_UPSCALE_ID.into(),
                usdu: true,
                ..UpscaleRequest::default()
            },
        }])
    );
    let step = thread
        .plan(&host, "upscale", &[("image", "img_2")])
        .unwrap();
    match step {
        ToolStep::Queue(specs) => match specs.as_slice() {
            [JobSpec::Upscale { request, .. }] => assert!(!request.usdu),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The model a step says to install.
fn needs_model(step: ToolStep) -> NeedsModel {
    match step {
        ToolStep::Result(ToolResult::NeedsModel(needs)) => needs,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_missing_upscaler_asks_for_an_install_and_queues_nothing() {
    let none = FakeHost {
        upscalers: vec![upscaler(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, false)],
        ..FakeHost::default()
    };
    let thread = Thread::on(Some("z-image-turbo"));
    let needs = needs_model(
        thread
            .plan(&none, "upscale", &[("image", "img_2")])
            .unwrap(),
    );
    assert_eq!(needs.kind, ModelKind::Upscale);
    assert_eq!(needs.id, DEFAULT_UPSCALE_ID);
    assert_eq!(needs.purpose, ModelPurpose::Upscale);
    let msg = needs.message();
    assert!(msg.starts_with("Making a picture bigger needs"), "{msg}");
    assert!(msg.contains("You can't install it yourself"), "{msg}");
    assert!(msg.contains("generate_image"), "{msg}");
    // Queueing it passes the result on, and queues nothing.
    let step = thread
        .plan(&none, "upscale", &[("image", "img_2")])
        .unwrap();
    assert!(matches!(
        queue(step, &none),
        Queued::Result(ToolResult::NeedsModel(_))
    ));
    assert!(none.queued.borrow().is_empty());

    let only_seedvr2 = FakeHost {
        upscalers: vec![
            upscaler("seedvr2-3b", UpscaleKind::Seedvr2, true),
            upscaler(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, false),
        ],
        ..FakeHost::default()
    };
    let needs = needs_model(
        thread
            .plan(
                &only_seedvr2,
                "upscale",
                &[("image", "img_2"), ("refine", "true")],
            )
            .unwrap(),
    );
    assert_eq!(needs.id, DEFAULT_UPSCALE_ID);
    assert_eq!(needs.purpose, ModelPurpose::Refine);
    assert!(
        needs
            .message()
            .starts_with("Adding fine detail needs a plain upscaler"),
        "{}",
        needs.message()
    );
}

#[test]
fn an_unknown_handle_or_tool_is_a_retry_error() {
    let host = FakeHost::default();
    let thread = Thread::on(Some("z-image-turbo"));
    assert_eq!(
        thread
            .plan(&host, "upscale", &[("image", "img_7")])
            .unwrap_err(),
        "There is no picture img_7. The pictures are img_1, img_2."
    );
    assert!(thread
        .plan(&host, "outpaint", &[("image", "img_1")])
        .unwrap_err()
        .starts_with("There is no tool called \"outpaint\"."));
}

#[test]
fn a_gallery_picture_that_is_gone_gives_a_plain_message() {
    let host = FakeHost {
        gallery: HashMap::new(),
        ..FakeHost::default()
    };
    let thread = Thread::on(Some("flux2-klein-4b"));
    let msg = message(
        thread
            .plan(
                &host,
                "edit_image",
                &[("image", "img_2"), ("instruction", "add a hat")],
            )
            .unwrap(),
    );
    assert_eq!(msg, "That picture is no longer in your Gallery.");
}

#[test]
fn a_prompt_refused_at_queue_time_comes_back_blocked() {
    use crate::safety::image_check::IMAGE_BLOCKED;
    use crate::safety::prompt_filter::PROMPT_REFUSED;

    let thread = Thread::on(Some("z-image-turbo"));
    for refusal in [PROMPT_REFUSED, IMAGE_BLOCKED] {
        let host = FakeHost {
            refuse: Some(refusal.into()),
            ..FakeHost::default()
        };
        let step = thread
            .plan(&host, "generate_image", &[("prompt", "a picture")])
            .unwrap();
        assert_eq!(
            queue(step, &host),
            Queued::Result(ToolResult::Blocked {
                reason: refusal.into()
            })
        );
    }

    // Any other refusal is a plain message, even one that talks about safety.
    let host = FakeHost {
        refuse: Some("The safety check model is missing.".into()),
        ..FakeHost::default()
    };
    let step = thread
        .plan(&host, "generate_image", &[("prompt", "a picture")])
        .unwrap();
    assert_eq!(
        queue(step, &host),
        Queued::Result(ToolResult::Message(
            "The safety check model is missing.".into()
        ))
    );
}

#[test]
fn safety_blocks_are_spotted_by_the_constants_only() {
    use crate::safety::image_check::IMAGE_BLOCKED;
    use crate::safety::prompt_filter::PROMPT_REFUSED;

    assert!(is_safety_block(PROMPT_REFUSED));
    assert!(is_safety_block(IMAGE_BLOCKED));
    assert!(!is_safety_block(&format!("{PROMPT_REFUSED} ")));
    assert!(!is_safety_block("blocked by a safety check"));
    assert!(!is_safety_block("This prompt can't be used"));
    assert!(!is_safety_block(""));
}
