//! Every shipped Blueprint in `content/blueprints` compiles to a valid graph: as the UI
//! first opens it, with a LoRA stack, with each upscaler, starting from an image (img2img),
//! repainting part of one (inpaint and outpaint), steered by a ControlNet image, and as an
//! upscale-only graph for an existing image. Plus
//! the compiler's error paths (missing model roles, bad manifests, broken LoRA wiring).
//!
//! The graph tests run over a corpus: the shipped Blueprints plus the user-made ones in
//! `test_blueprints/`, which stand in for the arches and variants the app still runs but no
//! Official Blueprint uses any more (SD 1.5 for its ControlNets and users' own checkpoints,
//! SD 3.5 for users' own checkpoints, Illustrious v-pred for users' own Illustrious and
//! NoobAI checkpoints, Flux.1 Schnell's `fluxVariant`). The content checks (hashes,
//! licenses, defaults) read the shipped Blueprints only.

use super::controlnet::{ControlNetMethod, ControlType, CONTROLNET_STRENGTH_DEFAULT};
use super::controls::SAVED_DEFAULT_RANGES;
use super::graph_check::{assert_valid_graph, link_of, node_spec, nodes_of_class};
use super::img2img::{IMG2IMG_DENOISE_DEFAULT, IMG2IMG_DENOISE_MIN};
use super::inpaint::{InpaintPlan, OutpaintRequest, PixelBox};
use super::lora::{apply_lora_stack, lora_stack, LoraWiring};
use super::upscale_tail::denoise_schedule_steps;
use super::{
    arch_profile, compile, compile_upscale, synthetic_controls, RecipeArch, StyleReference,
};
use crate::blueprints::{choose_files, read_manifest, FileNeeds, ManifestFile, ModelEntry};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

const PROMPT: &str = "a red fox in fresh snow";
const NEGATIVE: &str = "blurry";

/// Folder names of the shipped Blueprints (`_template` folders are not Blueprints).
fn shipped_ids() -> Vec<String> {
    let root = blueprints_root();
    let mut ids: Vec<String> = fs::read_dir(&root)
        .unwrap_or_else(|e| panic!("read {}: {e}", root.display()))
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.join("manifest.json").is_file())
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('_'))
        .collect();
    ids.sort();
    ids
}

fn blueprints_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("blueprints")
}

/// User-made Blueprints for the arches and variants no shipped Blueprint covers.
fn mine_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("recipe")
        .join("test_blueprints")
}

/// Folder names of the user-made test Blueprints.
fn mine_ids() -> Vec<String> {
    let root = mine_root();
    let mut ids: Vec<String> = fs::read_dir(&root)
        .unwrap_or_else(|e| panic!("read {}: {e}", root.display()))
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.join("manifest.json").is_file())
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    ids.sort();
    ids
}

/// Every Blueprint the graph tests compile: the shipped ones, then the user-made ones.
fn corpus_ids() -> Vec<String> {
    shipped_ids().into_iter().chain(mine_ids()).collect()
}

/// Whether `manifest` only edits (`flowType` `edit`, such as Qwen Image Edit 2511): every
/// job it runs edits a picture, so it never varies, repaints or takes a ControlNet image.
fn edits_only(manifest: &ManifestFile) -> bool {
    manifest.flow_type.trim() == "edit"
}

/// The corpus Blueprints that can vary, repaint and take a ControlNet image: all but the
/// ones that only edit ([`edits_only`]), whose edit tests are their own.
fn varying_ids() -> Vec<String> {
    corpus_ids()
        .into_iter()
        .filter(|id| !edits_only(&load(id)))
        .collect()
}

/// Load a shipped (or user-made test) manifest with the same check the app uses.
fn load(id: &str) -> ManifestFile {
    let shipped = blueprints_root().join(id);
    let dir = if shipped.join("manifest.json").is_file() {
        shipped
    } else {
        mine_root().join(id)
    };
    read_manifest(&dir, id).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// What the Studio sends for a Blueprint it just opened: every control's default, and for a
/// Blueprint that only edits ([`edits_only`]) the picture it edits, staged by the run (it
/// can't generate without one).
fn ui_values(manifest: &ManifestFile) -> HashMap<String, Value> {
    let values = default_values(manifest);
    if edits_only(manifest) {
        with_edit(values)
    } else {
        values
    }
}

/// Every control's default, the prompt and (where it takes one) the negative, with no
/// picture.
fn default_values(manifest: &ManifestFile) -> HashMap<String, Value> {
    let mut values: HashMap<String, Value> = synthetic_controls(manifest)
        .into_iter()
        .filter_map(|c| Some((c.id, c.default?)))
        .collect();
    values.insert("prompt".into(), json!(PROMPT));
    if manifest.capabilities.negative {
        values.insert("negative".into(), json!(NEGATIVE));
    }
    values
}

fn compile_ok(id: &str, manifest: &ManifestFile, values: &HashMap<String, Value>) -> Value {
    let graph = compile(manifest, values).unwrap_or_else(|e| panic!("{id}: {e}"));
    assert_valid_graph(id, &graph);
    graph
}

fn class_of<'a>(graph: &'a Value, id: &str) -> &'a str {
    graph[id]["class_type"].as_str().unwrap_or_default()
}

/// Every string input in the graph (model file names, prompts, …).
fn string_inputs(graph: &Value) -> HashSet<&str> {
    graph
        .as_object()
        .into_iter()
        .flat_map(|nodes| nodes.values())
        .filter_map(|node| node["inputs"].as_object())
        .flat_map(|inputs| inputs.values())
        .filter_map(Value::as_str)
        .collect()
}

/// Every `(consumer_id, input, source_id, slot)` link in the graph.
fn links(graph: &Value) -> Vec<(&str, &str, &str, usize)> {
    let mut out = Vec::new();
    for (id, node) in graph.as_object().into_iter().flatten() {
        for (input, _) in node["inputs"].as_object().into_iter().flatten() {
            if let Some((from, slot)) = link_of(graph, id, input) {
                out.push((id.as_str(), input.as_str(), from, slot));
            }
        }
    }
    out
}

#[test]
fn the_corpus_has_a_blueprint_for_every_arch() {
    let ids = shipped_ids();
    assert!(
        ids.len() >= 14,
        "only {} shipped Blueprints: {ids:?}",
        ids.len()
    );
    // A user-made test Blueprint with a shipped id would never be loaded.
    for id in mine_ids() {
        assert!(!ids.contains(&id), "test_blueprints/{id} is also shipped");
        assert!(
            load(&id).license.is_none(),
            "{id}: a user-made Blueprint states no license"
        );
    }
    let covered: HashSet<RecipeArch> = corpus_ids()
        .iter()
        .map(|id| {
            let m = load(id);
            RecipeArch::parse(&m.arch).unwrap_or_else(|| panic!("{id}: unknown arch {}", m.arch))
        })
        .collect();
    for arch in RecipeArch::ALL {
        assert!(
            covered.contains(arch),
            "no Blueprint in the corpus uses {arch}: the graph tests below would not cover it"
        );
    }
}

#[test]
fn every_shipped_blueprint_renders_one_image_per_job() {
    // A batch is N queued jobs, each with its own seed (`generate::batch`), never a latent
    // batch: a stray `batch` value must not turn one job into several images.
    for id in corpus_ids() {
        let manifest = load(&id);
        let mut values = ui_values(&manifest);
        values.insert("batch".into(), json!(4));
        let graph = compile_ok(&id, &manifest, &values);
        let sizes: Vec<&Value> = graph
            .as_object()
            .into_iter()
            .flat_map(|nodes| nodes.values())
            .filter_map(|node| node["inputs"].get("batch_size"))
            .collect();
        // An edit Blueprint samples from its one picture's latent, never an empty batch.
        assert!(
            !sizes.is_empty() || edits_only(&manifest),
            "{id}: no latent with a batch_size"
        );
        assert!(
            sizes.iter().all(|size| **size == json!(1)),
            "{id}: batch_size {sizes:?}"
        );
    }
}

#[test]
fn every_shipped_download_pins_a_sha256() {
    // `bun scripts/pin-hashes.mjs` fills these in after a URL is added or changed.
    for id in shipped_ids() {
        for model in load(&id).models.iter().flat_map(ModelEntry::every_file) {
            if model.url.trim().is_empty() {
                continue;
            }
            let sha = model.sha256.as_deref().unwrap_or_default();
            assert!(
                crate::download::is_sha256_hex(sha) && sha == sha.to_ascii_lowercase(),
                "{id}: {} has no sha256 (run bun scripts/pin-hashes.mjs)",
                model.filename
            );
        }
    }
}

#[test]
fn every_shipped_hugging_face_download_names_a_commit() {
    // A branch link (`resolve/main`) serves whatever was uploaded last, so one upstream
    // re-upload would fail the pinned sha256 on every install. `bun scripts/pin-hashes.mjs`
    // moves branch links to the commit their hash was read from.
    for id in shipped_ids() {
        for model in load(&id).models.iter().flat_map(ModelEntry::every_file) {
            if crate::providers::detect(&model.url)
                != Some(crate::providers::ProviderKind::HuggingFace)
            {
                continue;
            }
            assert!(
                crate::providers::hf_link_names_commit(&model.url),
                "{id}: {} is not pinned to a commit (run bun scripts/pin-hashes.mjs)",
                model.url
            );
        }
    }
}

#[test]
fn every_shipped_custom_node_is_pinned_to_a_commit() {
    // An unpinned entry would fail every install of the pack; catch it here instead.
    for id in shipped_ids() {
        crate::blueprints::checked_custom_nodes(
            &id,
            &load(&id),
            crate::ipc::CatalogOrigin::Official,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}

#[test]
fn every_shipped_blueprint_states_its_license() {
    for id in shipped_ids() {
        let license = load(&id)
            .license
            .unwrap_or_else(|| panic!("{id} has no \"license\""));
        assert!(!license.name.trim().is_empty(), "{id}: license name");
        assert!(!license.terms.trim().is_empty(), "{id}: license terms");
        assert!(
            license.url.starts_with("https://"),
            "{id}: license url {:?} must be https",
            license.url
        );
    }
}

#[test]
fn every_shipped_blueprint_sets_size_caps_its_default_fits() {
    use super::{manifest_size_caps, SIZE_CAP_STEPS};
    use crate::blueprints::ManifestSize;
    for id in shipped_ids() {
        let manifest = load(&id);
        // All three keys, each one the app reads as written (none falls back to the arch).
        let Some(ManifestSize {
            max_megapixels: Some(mp),
            max_side: Some(side),
            step: Some(step),
        }) = manifest.size
        else {
            panic!("{id}: \"size\" needs maxMegapixels, maxSide and step");
        };
        let caps = manifest_size_caps(&manifest);
        assert_eq!(
            (
                caps.max_megapixels,
                i64::from(caps.max_side),
                i64::from(caps.step)
            ),
            (mp, side, step),
            "{id}: a size key is out of range"
        );
        assert!(SIZE_CAP_STEPS.contains(&caps.step), "{id}");
        assert_eq!(caps.max_side % caps.step, 0, "{id}: maxSide off its grid");
        // The size it opens at is one it makes well.
        let (width, height) = super::defaults::size_val(&manifest, &HashMap::new());
        let (width, height) = (width as u32, height as u32);
        assert!(
            caps.fits(width, height),
            "{id}: its default {width}x{height} is over its caps {caps:?}"
        );
        assert_eq!((width % caps.step, height % caps.step), (0, 0), "{id}");
    }
}

#[test]
fn the_makers_largest_size_fits_each_official_blueprint() {
    // The guard against rounding a cap down too far: the largest size each maker lists
    // must still fit.
    for (id, width, height) in [
        ("ideogram4", 2048, 2048),
        // "At most 4096 x 4096" (ComfyUI's Ideogram 4.6 tutorial).
        ("ideogram4-6", 4096, 4096),
        ("krea2-turbo", 2048, 2048),
        ("z-image-base", 2048, 2048),
        ("qwen-image-2-1", 2400, 1792),
        ("qwen-image", 1664, 928),
        ("qwen-image-2512-fast", 1664, 928),
        ("qwen-image", 1328, 1328),
        ("animagine-xl-4", 1536, 640),
        ("flux3-image-klein", 4096, 4096),
        ("flux-dev", 1440, 1376),
        ("krea2-raw", 1024, 1024),
    ] {
        let caps = super::manifest_size_caps(&load(id));
        assert!(
            caps.fits(width, height),
            "{id}: {width}x{height} over {caps:?}"
        );
    }
    // And the small models stop well short of 4096.
    for id in ["animagine-xl-4", "sdxl-base", "pony-v6", "krea2-raw"] {
        let caps = super::manifest_size_caps(&load(id));
        assert!(!caps.fits(1536, 1536), "{id}: {caps:?}");
    }
}

#[test]
fn sdxl_base_is_realvisxl_with_its_built_in_vae_and_card_settings() {
    // T07: the id stays `sdxl-base` so saved settings and images keep working.
    let manifest = load("sdxl-base");
    assert_eq!(manifest.name, "RealVisXL V5.0");
    assert_eq!(manifest.arch, "sdxl");
    let [checkpoint] = manifest.models.as_slice() else {
        panic!("one checkpoint and no separate VAE: {:?}", manifest.models);
    };
    assert_eq!(checkpoint.role, "checkpoint");
    assert_eq!(checkpoint.filename, "RealVisXL_V5.0_fp16.safetensors");
    assert!(checkpoint
        .url
        .starts_with("https://huggingface.co/SG161222/RealVisXL_V5.0/resolve/"));

    // The card: DPM++ SDE Karras, 30+ steps.
    let graph = compile_ok("sdxl-base", &manifest, &ui_values(&manifest));
    let ks = nodes_of_class(&graph, "KSampler")[0];
    assert_eq!(graph[ks]["inputs"]["sampler_name"], "dpmpp_sde");
    assert_eq!(graph[ks]["inputs"]["scheduler"], "karras");
    assert_eq!(graph[ks]["inputs"]["steps"], 30);
    // The checkpoint's own VAE decodes.
    assert!(nodes_of_class(&graph, "VAELoader").is_empty());
    let decode = nodes_of_class(&graph, "VAEDecode")[0];
    assert_eq!(link_of(&graph, decode, "vae"), Some(("1", 2)));
}

/// The recommended negative prompt on the cagliostrolab/animagine-xl-4.0 model card, copied
/// exactly.
const ANIMAGINE_4_NEGATIVE: &str = "lowres, bad anatomy, bad hands, text, error, missing finger, extra digits, fewer digits, cropped, worst quality, low quality, low score, bad score, average score, signature, watermark, username, blurry";

#[test]
fn animagine_xl_4_replaces_noobai_with_an_openly_licensed_sdxl_anime_model() {
    // T11: NoobAI XL V-Pred's license bans commercial use of the model and of its images.
    // Its arch (`illustrious`) stays for users' own checkpoints, so no shipped Blueprint
    // may still be NoobAI.
    let ids = shipped_ids();
    assert!(!ids.contains(&"noobai-vpred".to_string()), "{ids:?}");

    let manifest = load("animagine-xl-4");
    assert_eq!(manifest.name, "Animagine XL 4.0");
    assert_eq!(manifest.arch, "sdxl");
    let license = manifest.license.as_ref().expect("license");
    assert_eq!(license.name, "CreativeML Open RAIL++-M");
    assert_eq!(
        serde_json::to_value(license.commercial_use).unwrap(),
        json!("yes")
    );
    let [checkpoint] = manifest.models.as_slice() else {
        panic!("one checkpoint and no separate VAE: {:?}", manifest.models);
    };
    assert_eq!(checkpoint.role, "checkpoint");
    assert_eq!(checkpoint.filename, "animagine-xl-4.0-opt.safetensors");
    assert!(
        checkpoint
            .url
            .starts_with("https://huggingface.co/cagliostrolab/animagine-xl-4.0/resolve/"),
        "{}",
        checkpoint.url
    );
    assert!(checkpoint
        .sha256
        .as_deref()
        .unwrap_or_default()
        .starts_with("6327eca9"));

    // The Studio opens it with the card's negative in the box.
    let controls = synthetic_controls(&manifest);
    let negative = controls
        .iter()
        .find(|c| c.id == "negative")
        .expect("negative box");
    assert_eq!(negative.default, Some(json!(ANIMAGINE_4_NEGATIVE)));

    // The card: Euler a, CFG 5, 28 steps, 1024x1024, and no clip skip (a plain SDXL graph,
    // eps prediction).
    let mut values: HashMap<String, Value> = controls
        .into_iter()
        .filter_map(|c| Some((c.id, c.default?)))
        .collect();
    values.insert("prompt".into(), json!(PROMPT));
    let graph = compile_ok("animagine-xl-4", &manifest, &values);
    let ks = nodes_of_class(&graph, "KSampler")[0];
    assert_eq!(graph[ks]["inputs"]["sampler_name"], "euler_ancestral");
    assert_eq!(graph[ks]["inputs"]["scheduler"], "normal");
    assert_eq!(graph[ks]["inputs"]["steps"], 28);
    assert_eq!(graph[ks]["inputs"]["cfg"].as_f64(), Some(5.0));
    let latent = nodes_of_class(&graph, "EmptyLatentImage")[0];
    assert_eq!(graph[latent]["inputs"]["width"], 1024);
    assert_eq!(graph[latent]["inputs"]["height"], 1024);
    assert!(nodes_of_class(&graph, "CLIPSetLastLayer").is_empty());
    assert!(nodes_of_class(&graph, "ModelSamplingDiscrete").is_empty());
    let loader = nodes_of_class(&graph, "CheckpointLoaderSimple")[0];
    assert_eq!(graph[loader]["inputs"]["ckpt_name"], checkpoint.filename);
    let (neg, _) = link_of(&graph, ks, "negative").expect("negative link");
    assert_eq!(class_of(&graph, neg), "CLIPTextEncode");
    assert_eq!(graph[neg]["inputs"]["text"], ANIMAGINE_4_NEGATIVE);

    // Animagine was trained on Danbooru tags: Prompt Tools writes tag-style prompts for
    // `sdxl`.
    assert_eq!(
        arch_profile(RecipeArch::Sdxl).prompt_target,
        crate::prompt_tools::PromptTarget::StableDiffusion
    );
}

/// The negative prompt on the Qwen/Qwen-Image-2512 model card, copied exactly.
const QWEN_2512_NEGATIVE: &str = "低分辨率，低画质，肢体畸形，手指畸形，画面过饱和，蜡像感，人脸无细节，过度光滑，画面具有AI感。构图混乱。文字模糊，扭曲。";

#[test]
fn qwen_image_is_2512_with_the_template_settings_and_card_negative() {
    // T05: the id stays `qwen-image` so installs, saved settings and images keep working.
    let manifest = load("qwen-image");
    assert_eq!(manifest.name, "Qwen Image 2512");
    assert_eq!(manifest.minimum_vram_gb, Some(16));
    let unet = manifest
        .models
        .iter()
        .find(|m| m.role == "unet")
        .expect("unet");
    assert_eq!(unet.filename, "qwen_image_2512_fp8_e4m3fn.safetensors");
    assert_eq!(
        unet.url,
        "https://huggingface.co/Comfy-Org/Qwen-Image/resolve/1f12b17be14c89b026c51a91d67c32f84bb047bc/split_files/diffusion_models/qwen_image_2512_fp8_e4m3fn.safetensors"
    );
    assert!(unet
        .sha256
        .as_deref()
        .unwrap_or_default()
        .starts_with("5dc80554"));
    // Same encoder and VAE as before (Krea 2 shares the VAE).
    let files: Vec<&str> = manifest
        .models
        .iter()
        .map(|m| m.filename.as_str())
        .collect();
    assert!(
        files.contains(&"qwen_2.5_vl_7b_fp8_scaled.safetensors"),
        "{files:?}"
    );
    assert!(files.contains(&"qwen_image_vae.safetensors"), "{files:?}");

    // The Studio opens it with the card's negative in the box.
    let controls = synthetic_controls(&manifest);
    let negative = controls
        .iter()
        .find(|c| c.id == "negative")
        .expect("negative box");
    assert_eq!(negative.default, Some(json!(QWEN_2512_NEGATIVE)));

    // What the Studio sends for it untouched (every control's default) is the template
    // graph: 1328x1328, 50 steps, CFG 4, euler / simple, AuraFlow shift 3.1, and the
    // negative encoded, since CFG 4 > 1.
    let mut values: HashMap<String, Value> = controls
        .into_iter()
        .filter_map(|c| Some((c.id, c.default?)))
        .collect();
    values.insert("prompt".into(), json!(PROMPT));
    let graph = compile_ok("qwen-image", &manifest, &values);
    let latent = nodes_of_class(&graph, "EmptySD3LatentImage")[0];
    assert_eq!(graph[latent]["inputs"]["width"], 1328);
    assert_eq!(graph[latent]["inputs"]["height"], 1328);
    let ks = nodes_of_class(&graph, "KSampler")[0];
    assert_eq!(graph[ks]["inputs"]["steps"], 50);
    assert_eq!(graph[ks]["inputs"]["cfg"].as_f64(), Some(4.0));
    assert_eq!(graph[ks]["inputs"]["sampler_name"], "euler");
    assert_eq!(graph[ks]["inputs"]["scheduler"], "simple");
    let shift = nodes_of_class(&graph, "ModelSamplingAuraFlow")[0];
    assert_eq!(graph[shift]["inputs"]["shift"].as_f64(), Some(3.1));
    let unet_loader = nodes_of_class(&graph, "UNETLoader")[0];
    assert_eq!(
        graph[unet_loader]["inputs"]["unet_name"],
        "qwen_image_2512_fp8_e4m3fn.safetensors"
    );
    let (neg, _) = link_of(&graph, ks, "negative").expect("negative link");
    assert_eq!(class_of(&graph, neg), "CLIPTextEncode");
    assert_eq!(graph[neg]["inputs"]["text"], QWEN_2512_NEGATIVE);

    // A negative the user typed, or cleared, wins over the Blueprint's.
    for typed in ["blurry", ""] {
        values.insert("negative".into(), json!(typed));
        let graph = compile_ok("qwen-image", &manifest, &values);
        assert_eq!(graph[neg]["inputs"]["text"], typed);
    }
}

#[test]
fn qwen_image_2512_fast_is_the_merged_lightning_model_in_4_steps() {
    // T10: replaces Qwen Image Distill. A Blueprint can't bundle a LoRA, so it downloads
    // lightx2v's merged file (Qwen-Image-2512 with the 4-step Lightning LoRA baked in).
    let fast = load("qwen-image-2512-fast");
    assert_eq!(fast.arch, "qwen-image");
    assert_eq!(
        fast.license.as_ref().map(|l| l.name.as_str()),
        Some("Apache-2.0")
    );
    let unet = fast.models.iter().find(|m| m.role == "unet").unwrap();
    assert_eq!(
        unet.filename,
        "qwen_image_2512_fp8_e4m3fn_scaled_comfyui_4steps_v1.0.safetensors"
    );
    assert!(
        unet.url
            .starts_with("https://huggingface.co/lightx2v/Qwen-Image-2512-Lightning/resolve/"),
        "{}",
        unet.url
    );
    assert!(unet
        .sha256
        .as_deref()
        .unwrap_or_default()
        .starts_with("3e10fc0f"));

    // The encoder and VAE are Qwen Image 2512's own files, so with both installed it
    // downloads only its model.
    let full = load("qwen-image");
    for role in ["text_encoder", "vae"] {
        let mine = fast.models.iter().find(|m| m.role == role).unwrap();
        let theirs = full.models.iter().find(|m| m.role == role).unwrap();
        assert_eq!(
            (&mine.path, &mine.filename, &mine.url, &mine.sha256),
            (&theirs.path, &theirs.filename, &theirs.url, &theirs.sha256),
            "{role}"
        );
    }

    // Lightning's ComfyUI workflow: 4 steps, CFG 1, euler / simple, AuraFlow shift 3. At
    // CFG 1 the negative does nothing, so there is no box and the graph zeroes it.
    assert!(
        !synthetic_controls(&fast).iter().any(|c| c.id == "negative"),
        "no negative box at CFG 1"
    );
    let graph = compile_ok("qwen-image-2512-fast", &fast, &ui_values(&fast));
    let ks = nodes_of_class(&graph, "KSampler")[0];
    assert_eq!(graph[ks]["inputs"]["steps"], 4);
    assert_eq!(graph[ks]["inputs"]["cfg"].as_f64(), Some(1.0));
    assert_eq!(graph[ks]["inputs"]["sampler_name"], "euler");
    assert_eq!(graph[ks]["inputs"]["scheduler"], "simple");
    let shift = nodes_of_class(&graph, "ModelSamplingAuraFlow")[0];
    assert_eq!(graph[shift]["inputs"]["shift"].as_f64(), Some(3.0));
    let latent = nodes_of_class(&graph, "EmptySD3LatentImage")[0];
    assert_eq!(graph[latent]["inputs"]["width"], 1328);
    assert_eq!(graph[latent]["inputs"]["height"], 1328);
    let (neg, _) = link_of(&graph, ks, "negative").expect("negative link");
    assert_eq!(class_of(&graph, neg), "ConditioningZeroOut");
    let unet_loader = nodes_of_class(&graph, "UNETLoader")[0];
    assert_eq!(graph[unet_loader]["inputs"]["unet_name"], unet.filename);
}

#[test]
fn chroma_is_chroma1_hd_fp8mixed_with_the_shared_t5_and_template_graph() {
    // T06: the id stays `chroma` so installs, saved settings and images keep working.
    let manifest = load("chroma");
    assert_eq!(manifest.name, "Chroma1-HD");
    assert_eq!(manifest.minimum_vram_gb, Some(12));
    let role = |role: &str| {
        manifest
            .models
            .iter()
            .find(|m| m.role == role)
            .unwrap_or_else(|| panic!("{role}"))
    };
    let unet = role("unet");
    assert_eq!(unet.filename, "Chroma1-HD-fp8mixed.safetensors");
    assert_eq!(
        unet.url,
        "https://huggingface.co/Comfy-Org/Chroma1-HD/resolve/595f6c4194ea076c87f2d88f753f331edc221644/split_files/diffusion_models/Chroma1-HD-fp8mixed.safetensors"
    );
    assert!(unet
        .sha256
        .as_deref()
        .unwrap_or_default()
        .starts_with("a2928ca6"));

    // The fp8 T5 comes from exactly where the Flux.1 Blueprints get it, so a Flux user
    // already has it.
    let t5 = role("text_encoder");
    let flux_t5 = load("flux-dev")
        .models
        .into_iter()
        .find(|m| m.filename == "t5xxl_fp8_e4m3fn_scaled.safetensors")
        .expect("Flux.1 Dev ships the fp8 T5");
    assert_eq!(t5.filename, flux_t5.filename);
    assert_eq!(t5.path, flux_t5.path);
    assert_eq!((&t5.url, &t5.sha256), (&flux_t5.url, &flux_t5.sha256));
    assert_eq!(role("vae").filename, "ae.safetensors");
    // A Chroma Blueprint made in the Creator starts from the same T5.
    let slot = arch_profile(RecipeArch::Chroma)
        .slots
        .iter()
        .find(|s| s.role == "text_encoder")
        .expect("text_encoder slot");
    assert_eq!(slot.default_url, Some(t5.url.as_str()));

    // What the Studio sends untouched is the image_chroma_text_to_image template:
    // EmptySD3LatentImage 1024x1024, ModelSamplingAuraFlow 1, CLIPLoader type `chroma`
    // through T5TokenizerOptions(0, 0) into both prompts, CFG 3.5, euler, beta, 26 steps.
    let graph = compile_ok("chroma", &manifest, &ui_values(&manifest));
    let unet_loader = nodes_of_class(&graph, "UNETLoader")[0];
    assert_eq!(
        graph[unet_loader]["inputs"]["unet_name"],
        "Chroma1-HD-fp8mixed.safetensors"
    );
    assert_eq!(graph[unet_loader]["inputs"]["weight_dtype"], "default");
    let clip_loader = nodes_of_class(&graph, "CLIPLoader")[0];
    assert_eq!(
        graph[clip_loader]["inputs"]["clip_name"],
        "t5xxl_fp8_e4m3fn_scaled.safetensors"
    );
    assert_eq!(graph[clip_loader]["inputs"]["type"], "chroma");
    let latent = nodes_of_class(&graph, "EmptySD3LatentImage")[0];
    assert_eq!(graph[latent]["inputs"]["width"], 1024);
    assert_eq!(graph[latent]["inputs"]["height"], 1024);
    let shift = nodes_of_class(&graph, "ModelSamplingAuraFlow")[0];
    assert_eq!(graph[shift]["inputs"]["shift"].as_f64(), Some(1.0));
    let ks = nodes_of_class(&graph, "KSampler")[0];
    assert_eq!(graph[ks]["inputs"]["cfg"].as_f64(), Some(3.5));
    assert_eq!(graph[ks]["inputs"]["sampler_name"], "euler");
    assert_eq!(graph[ks]["inputs"]["scheduler"], "beta");
    assert_eq!(graph[ks]["inputs"]["steps"], 26);
    assert_eq!(graph[ks]["inputs"]["denoise"].as_f64(), Some(1.0));
    assert_eq!(link_of(&graph, ks, "model"), Some((shift, 0)));

    let [tokenizer] = nodes_of_class(&graph, "T5TokenizerOptions")[..] else {
        panic!("one T5TokenizerOptions");
    };
    assert_eq!(graph[tokenizer]["inputs"]["min_padding"], 0);
    assert_eq!(graph[tokenizer]["inputs"]["min_length"], 0);
    assert_eq!(link_of(&graph, tokenizer, "clip"), Some((clip_loader, 0)));
    for (input, text) in [("positive", PROMPT), ("negative", NEGATIVE)] {
        let (encoder, _) = link_of(&graph, ks, input).expect(input);
        assert_eq!(class_of(&graph, encoder), "CLIPTextEncode", "{input}");
        assert_eq!(graph[encoder]["inputs"]["text"], text, "{input}");
        assert_eq!(
            link_of(&graph, encoder, "clip"),
            Some((tokenizer, 0)),
            "{input} is tokenized with the template's options"
        );
    }

    // With LoRAs, the tokenizer options copy the patched CLIP, so both prompts see them.
    let graph = compile_ok("chroma", &manifest, &with_loras(ui_values(&manifest)));
    let tip = assert_lora_chain("chroma", &graph);
    let tokenizer = nodes_of_class(&graph, "T5TokenizerOptions")[0];
    assert_eq!(link_of(&graph, tokenizer, "clip"), Some((tip.as_str(), 1)));
}

/// True for one `org/repo` Hugging Face repo id.
fn is_hf_repo_id(repo: &str) -> bool {
    let parts: Vec<&str> = repo.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && !p.starts_with('.')
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
}

#[test]
fn every_shipped_license_gate_is_well_formed() {
    for id in shipped_ids() {
        for model in &load(&id).models {
            // Official manifests say `acceptance`, which gives the token gate too.
            assert!(
                !model.gated,
                "{id}: {} says \"gated\"; use \"acceptance\" instead",
                model.filename
            );
            let Some(gate) = &model.acceptance else {
                continue;
            };
            let file = &model.filename;
            assert!(is_hf_repo_id(&gate.check_repo), "{id}: {file} checkRepo");
            assert!(
                gate.check_revision.len() == 40
                    && gate
                        .check_revision
                        .chars()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "{id}: {file} checkRevision must be a full commit id"
            );
            let check_file = gate.check_file.as_str();
            assert!(
                !check_file.is_empty()
                    && !check_file.starts_with('/')
                    && !check_file.contains('\\')
                    && check_file.split('/').all(|s| !s.is_empty() && s != ".."),
                "{id}: {file} checkFile {check_file:?}"
            );
            assert_eq!(
                gate.hf_page,
                format!("https://huggingface.co/{}", gate.check_repo),
                "{id}: {file} hfPage is the page of the repo acceptance is checked in"
            );
        }
    }
}

#[test]
fn files_under_a_license_to_accept_name_the_makers_repo() {
    // Downloads from the makers' own gated repos are checked there. Black Forest Labs also
    // publishes open repos: FLUX.2 [klein] 4B and Flux.2 Dev's small-decoder VAE are
    // Apache-2.0 and download without a token, so they have no license to accept.
    let open_maker_repos = [
        "black-forest-labs/FLUX.2-klein-4b-fp8/",
        "black-forest-labs/FLUX.2-small-decoder/",
    ];
    for id in shipped_ids() {
        for model in load(&id).models.iter().flat_map(ModelEntry::every_file) {
            let from = |p: &str| {
                model
                    .url
                    .starts_with(&format!("https://huggingface.co/{p}"))
            };
            if open_maker_repos.iter().any(|p| from(p)) {
                assert!(
                    model.acceptance.is_none(),
                    "{id}: {} needs no license to accept",
                    model.filename
                );
                continue;
            }
            let gated_maker = [
                "black-forest-labs/",
                "stabilityai/stable-diffusion-3.5",
                "ideogram-ai/",
            ]
            .iter()
            .any(|p| from(p));
            if gated_maker {
                let gate = model
                    .acceptance
                    .as_ref()
                    .unwrap_or_else(|| panic!("{id}: {} comes from a gated repo", model.filename));
                assert!(
                    model
                        .url
                        .starts_with(&format!("https://huggingface.co/{}/", gate.check_repo)),
                    "{id}: {} is checked in another repo than it downloads from",
                    model.filename
                );
            }
        }
    }
    // Mirrors of licenses the maker gates: checked in the maker's repo first.
    for (id, role, repo) in [
        ("krea2-turbo", "unet", "krea/Krea-2-Turbo"),
        ("krea2-raw", "unet", "krea/Krea-2-Raw"),
        ("flux2-dev", "unet", "black-forest-labs/FLUX.2-dev"),
        ("ideogram4", "unet", "ideogram-ai/ideogram-4-fp8"),
        ("ideogram4", "unet_uncond", "ideogram-ai/ideogram-4-fp8"),
        // Ideogram's own ComfyUI repo is gated apart from its model card's repo: the
        // license is accepted where the file downloads from, or the download is refused.
        ("ideogram4-6", "unet", "ideogram-ai/Ideogram-4.6-dev-Comfy"),
    ] {
        let manifest = load(id);
        let model = manifest
            .models
            .iter()
            .find(|m| m.role == role)
            .unwrap_or_else(|| panic!("{id} has no {role}"));
        assert_eq!(
            model.acceptance.as_ref().map(|g| g.check_repo.as_str()),
            Some(repo),
            "{id}: {role}"
        );
    }
}

#[test]
fn a_shared_file_has_one_url_and_one_hash() {
    // Blueprints that save the same `path/filename` share one file on disk: whichever
    // installs first decides what the others get, so they must agree on where it comes from.
    type Source = (
        String,
        String,
        Option<String>,
        Option<crate::blueprints::LicenseAcceptance>,
    );
    let mut seen: HashMap<String, Source> = HashMap::new();
    for id in shipped_ids() {
        // A smaller alternative lands in the same folder: it may not take a shared name.
        for model in load(&id).models.iter().flat_map(ModelEntry::every_file) {
            if model.url.trim().is_empty() {
                continue;
            }
            let dest = format!(
                "{}/{}",
                model.path.trim_end_matches(['/', '\\']),
                model.filename
            );
            let this = (
                id.clone(),
                model.url.clone(),
                model.sha256.clone(),
                model.acceptance.clone(),
            );
            if let Some((first, url, sha, acceptance)) = seen.get(&dest) {
                assert_eq!(
                    (url, sha),
                    (&this.1, &this.2),
                    "{dest}: {first} and {id} download it from different sources"
                );
                assert_eq!(
                    acceptance, &this.3,
                    "{dest}: {first} and {id} gate it behind different licenses"
                );
            } else {
                seen.insert(dest, this);
            }
        }
    }
    // The audit's examples: each was fetched from two to four URLs before. Z-Image's fp8
    // encoder is offered by both Z-Image packs, under its own name (klein shares the bf16).
    for dest in [
        "vae/ae.safetensors",
        "text_encoders/clip_l.safetensors",
        "vae/qwen_image_vae.safetensors",
        "text_encoders/qwen_3_4b_fp8_mixed.safetensors",
    ] {
        assert!(seen.contains_key(dest), "{dest} is no longer shipped");
    }
}

#[test]
fn every_shipped_default_fits_its_generate_slider() {
    // The Generate rail draws Steps, CFG and Guidance from these same controls, and
    // `check_values` refuses anything outside them, so a pack default past the range
    // could not be sent as is (Krea 2 RAW's 52 steps were once over a fixed 50).
    for id in shipped_ids() {
        let manifest = load(&id);
        for control in synthetic_controls(&manifest) {
            let (Some(min), Some(max)) = (control.min, control.max) else {
                continue;
            };
            let name = format!("{id}: {}", control.id);
            let default = control
                .default
                .as_ref()
                .and_then(Value::as_f64)
                .unwrap_or_else(|| panic!("{name} has no number default"));
            // The pack's own value is the one shown, not silently swapped for the arch's.
            if let Some(own) = manifest.defaults.get(&control.id) {
                assert_eq!(own.as_f64(), Some(default), "{name}: pack default dropped");
            }
            assert!(
                (min..=max).contains(&default),
                "{name}: default {default} is outside {min}..={max}"
            );
            if control.integer {
                assert_eq!(default.fract(), 0.0, "{name}: {default} is not whole");
            }
            if ["steps", "cfg", "guidance"].contains(&control.id.as_str()) {
                assert!(
                    default < max,
                    "{name}: default {default} sits at the slider's top ({max})"
                );
            }
        }
        // What the Studio sends for a freshly opened pack passes the run-time check.
        assert_eq!(
            super::check_values(&manifest, &ui_values(&manifest)),
            Ok(()),
            "{id}"
        );
    }
}

#[test]
fn every_shipped_default_can_be_saved_in_the_creator() {
    // The Creator shows the arch's value in place of a saved default outside these
    // ranges, so a pack opened there and saved would quietly lose its own.
    for id in shipped_ids() {
        let manifest = load(&id);
        for (key, range) in SAVED_DEFAULT_RANGES {
            let Some(value) = manifest.defaults.get(key) else {
                continue;
            };
            let n = value
                .as_f64()
                .unwrap_or_else(|| panic!("{id}: {key} is not a number"));
            assert!(
                (range.min..=range.max).contains(&n) && (!range.integer || n.fract() == 0.0),
                "{id}: {key} {n} is outside the Creator's {}..={}",
                range.min,
                range.max
            );
        }
    }
}

#[test]
fn every_shipped_blueprint_compiles_to_a_valid_graph() {
    for id in corpus_ids() {
        let manifest = load(&id);
        let values = ui_values(&manifest);
        let graph = compile_ok(&id, &manifest, &values);
        let strings = string_inputs(&graph);
        // Each model the Blueprint downloads is wired in, so no slot reuses another's file.
        for model in &manifest.models {
            assert!(
                strings.contains(model.filename.as_str()),
                "{id}: model {} (role '{}') is not used by the graph",
                model.filename,
                model.role
            );
        }
        assert!(strings.contains(PROMPT), "{id}: prompt not encoded");
        let cfg = values.get("cfg").and_then(Value::as_f64).unwrap_or(1.0);
        if manifest.capabilities.negative && cfg > 1.0 {
            assert!(
                strings.contains(NEGATIVE),
                "{id}: negative prompt not encoded although CFG > 1"
            );
        }
        assert_eq!(
            nodes_of_class(&graph, "SaveImage").len(),
            1,
            "{id}: want exactly one SaveImage"
        );
    }
}

const LORA_LOADER_INPUTS: [&str; 5] = [
    "CheckpointLoaderSimple",
    "UNETLoader",
    "CLIPLoader",
    "DualCLIPLoader",
    "TripleCLIPLoader",
];

/// Check a two-LoRA stack: chained in order, fed by the Blueprint's loaders, and the
/// only reader of those loaders' MODEL and CLIP (so nothing samples or encodes
/// around it). Returns the stack tip's id.
fn assert_lora_chain(id: &str, graph: &Value) -> String {
    let loras = nodes_of_class(graph, "LoraLoader");
    assert_eq!(loras.len(), 2, "{id}: want 2 LoraLoader nodes");
    let (first, tip) = (loras[0], loras[1]);
    assert_eq!(
        graph[first]["inputs"]["lora_name"], "style.safetensors",
        "{id}"
    );
    assert_eq!(graph[first]["inputs"]["strength_model"], 0.5, "{id}");
    assert_eq!(graph[first]["inputs"]["strength_clip"], 0.5, "{id}");
    assert_eq!(
        graph[tip]["inputs"]["lora_name"], "detail.safetensors",
        "{id}"
    );
    assert_eq!(graph[tip]["inputs"]["strength_model"], -1.25, "{id}");
    assert_eq!(link_of(graph, tip, "model"), Some((first, 0)), "{id}");
    assert_eq!(link_of(graph, tip, "clip"), Some((first, 1)), "{id}");
    for input in ["model", "clip"] {
        let (from, _) = link_of(graph, first, input).unwrap();
        assert!(
            LORA_LOADER_INPUTS.contains(&class_of(graph, from)),
            "{id}: first LoRA {input} comes from {} not a loader",
            class_of(graph, from)
        );
    }

    let all = links(graph);
    for slot in [0, 1] {
        assert!(
            all.iter().any(|(_, _, from, s)| *from == tip && *s == slot),
            "{id}: LoRA tip output {slot} is never used"
        );
    }
    for (to, input, from, slot) in &all {
        let source = class_of(graph, from);
        if !LORA_LOADER_INPUTS.contains(&source) {
            continue;
        }
        let kind = node_spec(source).unwrap().outputs[*slot];
        if kind != "MODEL" && kind != "CLIP" {
            continue;
        }
        // A second diffusion model (Ideogram 4's unconditional one) gets its own
        // model-only chain, checked below.
        let model_only_chain = class_of(graph, to) == "LoraLoaderModelOnly";
        assert!(
            *to == first || model_only_chain,
            "{id}: {to}.{input} reads {kind} from {from} ({source}), bypassing the LoRA stack"
        );
    }
    assert_model_only_chains(id, graph);
    tip.to_string()
}

/// Every guider's second model (`model_negative`) goes through the same LoRAs, as a
/// `LoraLoaderModelOnly` chain fed by its own loader: with one model, a LoRA shifts
/// both CFG passes, so patching only the conditional model would multiply it by CFG.
fn assert_model_only_chains(id: &str, graph: &Value) {
    let guiders = nodes_of_class(graph, "DualModelGuider");
    // A style reference's own LoRA (USO, Krea 2) is not one of the user's.
    let style_lora = |id: &&str| {
        RecipeArch::ALL
            .iter()
            .flat_map(|a| arch_profile(*a).style_references)
            .flat_map(|s| crate::control_models::style_files(*s))
            .any(|f| graph[*id]["inputs"]["lora_name"] == f.filename)
    };
    let chain: Vec<&str> = nodes_of_class(graph, "LoraLoaderModelOnly")
        .into_iter()
        .filter(|id| !style_lora(id))
        .collect();
    if guiders.is_empty() {
        assert!(
            chain.is_empty(),
            "{id}: model-only LoRAs without a second model"
        );
        return;
    }
    assert_eq!(chain.len(), 2, "{id}: want 2 LoraLoaderModelOnly nodes");
    let (first, tip) = (chain[0], chain[1]);
    for (node, file, strength) in [
        (first, "style.safetensors", 0.5),
        (tip, "detail.safetensors", -1.25),
    ] {
        assert_eq!(graph[node]["inputs"]["lora_name"], file, "{id}");
        assert_eq!(graph[node]["inputs"]["strength_model"], strength, "{id}");
    }
    assert_eq!(link_of(graph, tip, "model"), Some((first, 0)), "{id}");
    let (loader, _) = link_of(graph, first, "model").unwrap();
    assert_eq!(class_of(graph, loader), "UNETLoader", "{id}");
    for guider in guiders {
        assert_eq!(
            link_of(graph, guider, "model_negative"),
            Some((tip, 0)),
            "{id}: the unconditional model skips the LoRA stack"
        );
    }
}

fn with_loras(mut values: HashMap<String, Value>) -> HashMap<String, Value> {
    values.insert(
        "loras".into(),
        json!([
            { "id": "style", "filename": "style.safetensors", "strength": 0.5 },
            { "id": "detail", "filename": "detail.safetensors", "strength": -1.25 }
        ]),
    );
    values
}

#[test]
fn every_shipped_blueprint_applies_a_lora_stack() {
    for id in corpus_ids() {
        let manifest = load(&id);
        if !manifest.capabilities.loras {
            continue;
        }
        let graph = compile_ok(&id, &manifest, &with_loras(ui_values(&manifest)));
        assert_lora_chain(&id, &graph);
    }
}

fn upscale_options() -> [(&'static str, Value); 4] {
    [
        (
            "sr",
            json!({ "modelId": "4x-ultrasharp", "filename": "4x-UltraSharp.pth", "scale": 4, "usdu": false }),
        ),
        (
            "usdu",
            json!({ "modelId": "realesrgan-x2plus", "filename": "RealESRGAN_x2plus.pth", "scale": 2, "usdu": true }),
        ),
        (
            "supir",
            json!({
                "modelId": "supir-v0q",
                "filename": "SUPIR-v0Q_fp16.safetensors",
                "scale": 2,
                "kind": "supir",
                "companionFilename": crate::upscale::SUPIR_SDXL_FILENAME
            }),
        ),
        (
            "seedvr2",
            json!({
                "modelId": "seedvr2-3b",
                "filename": "seedvr2_3b_int8_convrot.safetensors",
                "scale": 2,
                "kind": "seedvr2",
                "companionFilename": crate::upscale::SEEDVR2_VAE_FILENAME
            }),
        ),
    ]
}

/// `node` and every node it reads from, directly or not.
fn upstream<'a>(graph: &'a Value, node: &'a str) -> std::collections::HashSet<&'a str> {
    let mut seen = std::collections::HashSet::new();
    let mut todo = vec![node];
    while let Some(id) = todo.pop() {
        if !seen.insert(id) {
            continue;
        }
        let inputs = graph[id]["inputs"].as_object().into_iter().flatten();
        for (_, value) in inputs {
            if let Some([from, _]) = value.as_array().map(Vec::as_slice) {
                if let Some(from) = from.as_str() {
                    todo.push(from);
                }
            }
        }
    }
    seen
}

/// `graph` without its SUPIR or SeedVR2 tail, with the save reading the image the tail
/// read. Those restore with models of their own (loaders, sampler and decode that are not
/// the Blueprint's), so the checks on the Blueprint's own wiring (LoRAs, img2img, inpaint,
/// ControlNet) look at the graph the tail starts from; the tail itself is checked by the
/// upscale tests. Any other graph comes back as it is.
fn without_restore_tail(graph: &Value) -> Value {
    let Some(resize) = nodes_of_class(graph, "ImageScaleBy").first().copied() else {
        return graph.clone();
    };
    let (input, slot) = link_of(graph, resize, "image").expect("the tail reads an image");
    let save = nodes_of_class(graph, "SaveImage")[0];
    let (output, _) = link_of(graph, save, "images").expect("the save reads an image");
    let base = upstream(graph, input);
    let tail: Vec<String> = upstream(graph, output)
        .into_iter()
        .filter(|id| !base.contains(id))
        .map(str::to_string)
        .collect();
    let mut out = graph.clone();
    let nodes = out.as_object_mut().unwrap();
    for id in &tail {
        nodes.remove(id);
    }
    nodes[save]["inputs"]["images"] = json!([input, slot]);
    out
}

/// How many of the nodes that make a new image ([`SAMPLING_CLASSES`]) the upscale tail
/// `name` adds itself: SUPIR draws the restored image from an empty latent, SeedVR2
/// restores it in one sampler step; a plain upscale and Ultimate SD Upscale add none.
fn tail_sampling_nodes(name: &str, class: &str) -> usize {
    match (name, class) {
        ("supir", "EmptyLatentImage" | "KSampler" | "VAEDecode") => 1,
        ("seedvr2", "KSampler" | "VAEDecode") => 1,
        _ => 0,
    }
}

#[test]
fn every_shipped_blueprint_compiles_with_each_upscaler_and_loras() {
    for id in corpus_ids() {
        let manifest = load(&id);
        for (name, upscale) in upscale_options() {
            for loras in [false, true] {
                let label = format!("{id} + {name}{}", if loras { " + LoRAs" } else { "" });
                if loras && !manifest.capabilities.loras {
                    continue;
                }
                let mut values = ui_values(&manifest);
                if loras {
                    values = with_loras(values);
                }
                values.insert("upscale".into(), upscale.clone());
                let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
                if loras {
                    assert_lora_chain(&label, &graph);
                }

                // Ultimate SD Upscale samples each tile with the base image's (post-LoRA)
                // model and conditioning, or its guider and sampler. An edit's tiles keep the
                // plain conditioning instead (checked by its own tests).
                let usdu = nodes_of_class(&graph, "UltimateSDUpscale")
                    .first()
                    .copied()
                    .filter(|_| !edits_only(&manifest));
                if let Some(usdu) = usdu {
                    let base = nodes_of_class(&graph, "KSampler")[0];
                    for input in ["model", "positive", "negative"] {
                        assert_eq!(
                            link_of(&graph, usdu, input),
                            link_of(&graph, base, input),
                            "{label}: USDU {input}"
                        );
                    }
                }
                if let Some(usdu) = nodes_of_class(&graph, "UltimateSDUpscaleGuider").first() {
                    let base = nodes_of_class(&graph, "SamplerCustomAdvanced")[0];
                    for input in ["guider", "sampler"] {
                        assert_eq!(
                            link_of(&graph, usdu, input),
                            link_of(&graph, base, input),
                            "{label}: USDU {input}"
                        );
                    }
                    let (split, slot) = link_of(&graph, usdu, "sigmas").unwrap();
                    assert_eq!(class_of(&graph, split), "SplitSigmasDenoise", "{label}");
                    assert_eq!(slot, 1, "{label}: USDU must refine from the low sigmas");
                }
                let usdu_nodes = nodes_of_class(&graph, "UltimateSDUpscale").len()
                    + nodes_of_class(&graph, "UltimateSDUpscaleGuider").len();
                assert_eq!(usdu_nodes, usize::from(name == "usdu"), "{label}");
            }
        }
    }
}

/// Nodes that make a new image. An upscale-only graph loads one instead.
const SAMPLING_CLASSES: &[&str] = &[
    "EmptyLatentImage",
    "EmptySD3LatentImage",
    "EmptyFlux2LatentImage",
    "KSampler",
    "RandomNoise",
    "SamplerCustomAdvanced",
    "VAEDecode",
];

/// Nodes that start the upscale tail (one per graph): SUPIR and SeedVR2 start by resizing.
const TAIL_CLASSES: &[&str] = &[
    "ImageUpscaleWithModel",
    "UltimateSDUpscale",
    "UltimateSDUpscaleGuider",
    "ImageScaleBy",
];

#[test]
fn every_shipped_blueprint_compiles_an_upscale_only_graph() {
    const SOURCE: &str = "oga_upscale_source.png";
    for id in corpus_ids() {
        let manifest = load(&id);
        for (name, upscale) in upscale_options() {
            for loras in [false, true] {
                let label = format!(
                    "{id} upscale-only + {name}{}",
                    if loras { " + LoRAs" } else { "" }
                );
                if loras && !manifest.capabilities.loras {
                    continue;
                }
                let mut values = ui_values(&manifest);
                if loras {
                    values = with_loras(values);
                }
                let mut upscale = upscale.clone();
                upscale["sourceImage"] = json!(SOURCE);
                values.insert("upscale".into(), upscale);
                // The image was a Vary: the refine works on it, not on its start image.
                values = with_img2img(values, 0.5);
                // Nor on the control image it was made with (never staged for a refine).
                values.insert(
                    "controlnet".into(),
                    json!({ "path": "C:/gallery/pose.png", "controlType": "pose", "model": "p.safetensors" }),
                );
                let graph = compile_upscale(Some(&manifest), &values)
                    .unwrap_or_else(|e| panic!("{label}: {e}"));
                assert_valid_graph(&label, &graph);

                for class in SAMPLING_CLASSES {
                    assert_eq!(
                        nodes_of_class(&graph, class).len(),
                        tail_sampling_nodes(name, class),
                        "{label}: an upscale-only graph samples only in its tail ({class})"
                    );
                }
                let loaded = nodes_of_class(&graph, "LoadImage");
                assert_eq!(loaded.len(), 1, "{label}: want one LoadImage");
                assert_eq!(graph[loaded[0]]["inputs"]["image"], SOURCE, "{label}");
                let tail: Vec<&str> = TAIL_CLASSES
                    .iter()
                    .flat_map(|class| nodes_of_class(&graph, class))
                    .collect();
                assert_eq!(tail.len(), 1, "{label}: want one upscale node");
                assert_eq!(
                    link_of(&graph, tail[0], "image"),
                    Some((loaded[0], 0)),
                    "{label}: the upscale reads the loaded image"
                );

                if name == "usdu" {
                    // The refine keeps the Blueprint's (post-LoRA) model and conditioning.
                    if loras {
                        assert_lora_chain(&label, &graph);
                    }
                } else {
                    // A plain upscale, SUPIR or SeedVR2 loads none of the Blueprint's
                    // models: any loader is the tail's own (SUPIR's SDXL checkpoint,
                    // SeedVR2's model).
                    let sent = &values["upscale"];
                    let tail_files = [&sent["filename"], &sent["companionFilename"]];
                    for class in LORA_LOADER_INPUTS {
                        for loader in nodes_of_class(&graph, class) {
                            let inputs = &graph[loader]["inputs"];
                            let file = [&inputs["ckpt_name"], &inputs["unet_name"]]
                                .into_iter()
                                .find(|f| f.is_string())
                                .unwrap_or(&Value::Null);
                            assert!(tail_files.contains(&file), "{label}: {class} {file}");
                        }
                    }
                    assert!(nodes_of_class(&graph, "LoraLoader").is_empty(), "{label}");
                }
            }
        }
    }
}

#[test]
fn a_refine_without_its_blueprint_is_refused_but_a_plain_upscale_runs() {
    let (_, usdu) = &upscale_options()[1];
    let mut upscale = usdu.clone();
    upscale["sourceImage"] = json!("in.png");
    let values = HashMap::from([("upscale".to_string(), upscale.clone())]);
    let err = compile_upscale(None, &values).unwrap_err();
    assert!(err.contains("needs the Blueprint"), "{err}");

    upscale["usdu"] = json!(false);
    let values = HashMap::from([("upscale".to_string(), upscale)]);
    let graph = compile_upscale(None, &values).unwrap();
    assert_valid_graph("plain upscale", &graph);
    assert_eq!(nodes_of_class(&graph, "ImageUpscaleWithModel").len(), 1);

    // Nothing to load, or no model: nothing to run.
    let (_, sr) = &upscale_options()[0];
    let values = HashMap::from([("upscale".to_string(), sr.clone())]);
    assert!(compile_upscale(None, &values).is_err());
    assert!(compile_upscale(None, &HashMap::new()).is_err());
}

/// The start image's copy in ComfyUI's input folder, as a run names it.
const START_IMAGE: &str = "oga_img2img_start.png";

/// `values` with a Vary that the run has staged: start from `START_IMAGE`, redraw `denoise`.
fn with_img2img(mut values: HashMap<String, Value>, denoise: f64) -> HashMap<String, Value> {
    values.insert(
        "img2img".into(),
        json!({ "path": "C:/gallery/start.png", "denoise": denoise, "image": START_IMAGE }),
    );
    values
}

/// Empty latents a txt2img graph starts from.
const EMPTY_LATENT_CLASSES: &[&str] = &[
    "EmptyLatentImage",
    "EmptySD3LatentImage",
    "EmptyFlux2LatentImage",
];

/// Check `graph` (`txt2img` compiled the same with a Vary) starts from the image: loaded,
/// scaled and centre-cropped to the job's size, and encoded with the decode's VAE in the
/// empty latent's place; and its sampler redraws only `denoise` of the schedule.
fn assert_img2img(label: &str, graph: &Value, txt2img: &Value, denoise: f64) {
    let empty: Vec<&str> = EMPTY_LATENT_CLASSES
        .iter()
        .flat_map(|class| nodes_of_class(txt2img, class))
        .collect();
    assert_eq!(empty.len(), 1, "{label}: want one empty latent in txt2img");
    let latent = empty[0];
    for class in EMPTY_LATENT_CLASSES {
        assert!(
            nodes_of_class(graph, class).is_empty(),
            "{label}: img2img still starts from an empty {class}"
        );
    }

    let loads: Vec<&str> = nodes_of_class(graph, "LoadImage")
        .into_iter()
        .filter(|id| graph[*id]["inputs"]["image"] == START_IMAGE)
        .collect();
    assert_eq!(
        loads.len(),
        1,
        "{label}: want one LoadImage of the start image"
    );
    // A ControlNet scales its control image too: pick the start image's.
    let scale: Vec<&str> = nodes_of_class(graph, "ImageScale")
        .into_iter()
        .filter(|id| link_of(graph, id, "image") == Some((loads[0], 0)))
        .collect();
    assert_eq!(scale.len(), 1, "{label}: want the start image scaled once");
    let scale = scale[0];
    for side in ["width", "height"] {
        assert_eq!(
            graph[scale]["inputs"][side], txt2img[latent]["inputs"][side],
            "{label}: the start image is scaled to the job's {side}"
        );
    }
    assert_eq!(graph[scale]["inputs"]["crop"], "center", "{label}");

    assert_eq!(
        class_of(graph, latent),
        "VAEEncode",
        "{label}: encode in place"
    );
    assert_eq!(
        link_of(graph, latent, "pixels"),
        Some((scale, 0)),
        "{label}"
    );
    let decode = nodes_of_class(graph, "VAEDecode")[0];
    assert_eq!(
        link_of(graph, latent, "vae"),
        link_of(graph, decode, "vae"),
        "{label}: encode and decode with the same VAE"
    );

    let sampler = assert_sampler_denoise(label, graph, txt2img, denoise);
    assert_eq!(
        link_of(graph, sampler, "latent_image"),
        Some((latent, 0)),
        "{label}: the sampler starts from the encoded image"
    );
}

/// Check `graph`'s one sampler (`txt2img` compiled the same from noise) redraws only
/// `denoise` of its schedule; returns its id.
fn assert_sampler_denoise<'a>(
    label: &str,
    graph: &'a Value,
    txt2img: &Value,
    denoise: f64,
) -> &'a str {
    let samplers: Vec<&str> = ["KSampler", "SamplerCustomAdvanced"]
        .iter()
        .flat_map(|class| nodes_of_class(graph, class))
        .collect();
    assert_eq!(samplers.len(), 1, "{label}: want one sampler");
    let sampler = samplers[0];
    if class_of(graph, sampler) == "KSampler" {
        assert_eq!(graph[sampler]["inputs"]["denoise"], denoise, "{label}");
        assert_eq!(txt2img[sampler]["inputs"]["denoise"], 1.0, "{label}");
        return sampler;
    }
    // Custom sampling: the low-noise end of a longer schedule, so Steps still runs.
    let (split, slot) = link_of(graph, sampler, "sigmas").unwrap();
    assert_eq!(class_of(graph, split), "SplitSigmasDenoise", "{label}");
    assert_eq!(slot, 1, "{label}: img2img must sample the low sigmas");
    assert_eq!(graph[split]["inputs"]["denoise"], denoise, "{label}");
    let (scheduler, _) = link_of(graph, split, "sigmas").unwrap();
    assert_eq!(
        link_of(txt2img, sampler, "sigmas").map(|(id, _)| id),
        Some(scheduler),
        "{label}: split the Blueprint's own scheduler"
    );
    let steps = txt2img[scheduler]["inputs"]["steps"].as_i64().unwrap();
    assert_eq!(
        graph[scheduler]["inputs"]["steps"],
        json!(denoise_schedule_steps(steps, denoise)),
        "{label}"
    );
    sampler
}

#[test]
fn every_shipped_blueprint_compiles_an_img2img_graph() {
    for id in varying_ids() {
        let manifest = load(&id);
        let txt2img = compile_ok(&id, &manifest, &ui_values(&manifest));
        for denoise in [IMG2IMG_DENOISE_MIN, 0.35, IMG2IMG_DENOISE_DEFAULT, 1.0] {
            let label = format!("{id} img2img {denoise}");
            let values = with_img2img(ui_values(&manifest), denoise);
            let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
            assert_img2img(&label, &graph, &txt2img, denoise);
        }
    }
}

#[test]
fn every_shipped_blueprint_varies_with_loras_and_each_upscaler() {
    for id in varying_ids() {
        let manifest = load(&id);
        let txt2img = compile_ok(&id, &manifest, &ui_values(&manifest));
        for (name, upscale) in upscale_options() {
            let label = format!("{id} img2img + {name}");
            let mut values = with_img2img(ui_values(&manifest), 0.5);
            if manifest.capabilities.loras {
                values = with_loras(values);
            }
            values.insert("upscale".into(), upscale);
            let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
            assert_img2img(&label, &graph, &txt2img, 0.5);
            if manifest.capabilities.loras {
                assert_lora_chain(&label, &graph);
            }
        }
    }
}

#[test]
fn a_vary_needs_its_image_staged_and_an_img2img_blueprint_needs_a_vary() {
    let mut manifest = load("sdxl-base");
    let mut values = ui_values(&manifest);
    // The Studio's request, not yet staged by the run.
    values.insert(
        "img2img".into(),
        json!({ "path": "C:/gallery/start.png", "denoise": 0.5 }),
    );
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("not loaded into ComfyUI"), "{err}");
    values.insert("img2img".into(), json!({ "path": "a.png", "denoise": 3 }));
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("Vary strength must be between"), "{err}");

    // An img2img Blueprint compiles like any other once it has an image.
    manifest.flow_type = "img2img".into();
    let txt2img = compile_ok("sdxl-base", &load("sdxl-base"), &ui_values(&manifest));
    let graph = compile_ok(
        "img2img",
        &manifest,
        &with_img2img(ui_values(&manifest), 0.5),
    );
    assert_img2img("img2img Blueprint", &graph, &txt2img, 0.5);
    let err = compile(&manifest, &ui_values(&manifest)).unwrap_err();
    assert!(err.contains("starts from an image"), "{err}");

    // Its images still refine: the refine works on the image, not a start image.
    let (_, usdu) = &upscale_options()[1];
    let mut upscale = usdu.clone();
    upscale["sourceImage"] = json!("in.png");
    let mut values = ui_values(&manifest);
    values.insert("upscale".into(), upscale);
    let graph = compile_upscale(Some(&manifest), &values).unwrap();
    assert_valid_graph("img2img Blueprint refine", &graph);
}

/// The painted mask's copy in ComfyUI's input folder, as a run names it.
const MASK_IMAGE: &str = "oga_mask_start.png";

/// The start image's size as the run stages it: Jamie's 800 x 600 puppy and kitten.
const START_SIZE: (u32, u32) = (800, 600);

/// What the tests paint: the kitten, at the start image's pixels.
const KITTEN: PixelBox = PixelBox {
    x: 420,
    y: 180,
    width: 260,
    height: 300,
};

/// The outpaint the tests ask for: two sides grown, with its own feathering.
fn test_outpaint() -> Value {
    json!({ "left": 128, "bottom": 64, "feathering": 24 })
}

/// `values` with an inpaint the run has staged: start from `START_IMAGE` (of `START_SIZE`),
/// repaint under `MASK_IMAGE` (when `mask`, painted over `KITTEN`) and in `outpaint`'s new
/// border (when set).
fn with_inpaint(
    values: HashMap<String, Value>,
    denoise: f64,
    mask: bool,
    outpaint: Option<Value>,
) -> HashMap<String, Value> {
    with_painted_inpaint(values, denoise, mask.then_some(KITTEN), outpaint)
}

/// [`with_inpaint`] with the mask painted over `painted`.
fn with_painted_inpaint(
    mut values: HashMap<String, Value>,
    denoise: f64,
    painted: Option<PixelBox>,
    outpaint: Option<Value>,
) -> HashMap<String, Value> {
    let mut request = json!({
        "path": "C:/gallery/start.png",
        "denoise": denoise,
        "image": START_IMAGE,
        "imageSize": { "width": START_SIZE.0, "height": START_SIZE.1 }
    });
    if let Some(painted) = painted {
        request["maskPath"] = json!("C:/uploads/upload_mask.png");
        request["maskImage"] = json!(MASK_IMAGE);
        request["maskBox"] = json!(painted);
    }
    if let Some(o) = outpaint {
        request["outpaint"] = o;
    }
    values.insert("img2img".into(), request);
    values
}

/// The one node of `class` whose `input` links to `from`.
fn one_fed_by<'a>(
    label: &str,
    graph: &'a Value,
    class: &str,
    input: &str,
    from: (&str, usize),
) -> &'a str {
    let found: Vec<&str> = nodes_of_class(graph, class)
        .into_iter()
        .filter(|id| link_of(graph, id, input) == Some(from))
        .collect();
    assert_eq!(found.len(), 1, "{label}: want one {class} reading {from:?}");
    found[0]
}

/// The job's size: the empty latent's `width` x `height` in `txt2img`.
fn job_size(txt2img: &Value) -> (u32, u32) {
    let latent = EMPTY_LATENT_CLASSES
        .iter()
        .flat_map(|class| nodes_of_class(txt2img, class))
        .next()
        .expect("an empty latent");
    let side = |s: &str| txt2img[latent]["inputs"][s].as_u64().unwrap() as u32;
    (side("width"), side("height"))
}

/// The plan an inpaint of the tests' start image should compile to.
/// `steered`: the job has a ControlNet image, so the whole canvas is sampled.
fn expected_plan(
    painted: Option<PixelBox>,
    outpaint: Option<&Value>,
    steered: bool,
) -> InpaintPlan {
    let outpaint: Option<OutpaintRequest> =
        outpaint.map(|o| serde_json::from_value(o.clone()).unwrap());
    InpaintPlan::new(START_SIZE, outpaint.as_ref(), painted, steered).unwrap()
}

/// Check `graph` repaints only part of its start image and pastes it back onto the start
/// image at its own size. `txt2img` is the Blueprint compiled from noise (for the job's
/// size); `plain` is the same job without the inpaint (its sampler's conditioning is what
/// the inpaint must take). With `mask`, `MASK_IMAGE` is read from its red channel; with
/// `outpaint`, the start image is padded and the pad's border mask is repainted too (the
/// painted mask laid over it where the image now sits). The mask is grown and blurred; the
/// plan's region of the canvas is cropped (with the soft mask) and scaled to the working
/// size. A `KSampler` gets them through `InpaintModelConditioning` and samples with
/// `DifferentialDiffusion`; custom sampling through `SetLatentNoiseMask`. The decode is
/// scaled back to the region and pasted onto the canvas through the soft mask, in the
/// decode's place, so the saved image is the canvas: the start image plus the outpaint.
fn assert_inpaint(
    label: &str,
    graph: &Value,
    txt2img: &Value,
    plain: &Value,
    denoise: f64,
    mask: bool,
    outpaint: Option<&Value>,
) {
    assert_painted_inpaint(
        label,
        graph,
        txt2img,
        plain,
        denoise,
        mask.then_some(KITTEN),
        outpaint,
    );
}

/// [`assert_inpaint`] with the mask painted over `painted`.
fn assert_painted_inpaint(
    label: &str,
    graph: &Value,
    txt2img: &Value,
    plain: &Value,
    denoise: f64,
    painted: Option<PixelBox>,
    outpaint: Option<&Value>,
) {
    let mask = painted.is_some();
    let steered = !nodes_of_class(graph, "ControlNetApplyAdvanced").is_empty();
    let plan = expected_plan(painted, outpaint, steered);
    let working = plan.working_size(job_size(txt2img));
    let empty: Vec<&str> = EMPTY_LATENT_CLASSES
        .iter()
        .flat_map(|class| nodes_of_class(txt2img, class))
        .collect();
    let latent = empty[0];
    for class in EMPTY_LATENT_CLASSES {
        assert!(
            nodes_of_class(graph, class).is_empty(),
            "{label}: an inpaint still starts from an empty {class}"
        );
    }
    let loads: Vec<&str> = nodes_of_class(graph, "LoadImage")
        .into_iter()
        .filter(|id| graph[*id]["inputs"]["image"] == START_IMAGE)
        .collect();
    assert_eq!(
        loads.len(),
        1,
        "{label}: want one LoadImage of the start image"
    );
    let load = loads[0];

    // The canvas: the start image, padded for the outpaint. `ImagePadForOutpaint` gives the
    // border's mask (with the feathering) and, for a plain edge fill, its pixels;
    // `PadImageNode` mirrors the picture's edge into the border otherwise.
    let pads = nodes_of_class(graph, "ImagePadForOutpaint");
    let mirrors = nodes_of_class(graph, "PadImageNode");
    let (canvas, border) = match outpaint {
        Some(o) => {
            assert_eq!(pads.len(), 1, "{label}: want the start image padded once");
            let pad = pads[0];
            assert_eq!(link_of(graph, pad, "image"), Some((load, 0)), "{label}");
            for side in ["left", "top", "right", "bottom"] {
                let want = o.get(side).cloned().unwrap_or(json!(0));
                assert_eq!(graph[pad]["inputs"][side], want, "{label}: pad {side}");
            }
            assert_eq!(
                graph[pad]["inputs"]["feathering"], o["feathering"],
                "{label}: feathering"
            );
            let canvas = if o["edgeFill"] == "plain" {
                assert!(mirrors.is_empty(), "{label}: a plain edge isn't mirrored");
                pad
            } else {
                assert_eq!(mirrors.len(), 1, "{label}: want the edge mirrored once");
                let mirror = mirrors[0];
                assert_eq!(link_of(graph, mirror, "image"), Some((load, 0)), "{label}");
                let inputs = &graph[mirror]["inputs"];
                assert_eq!(inputs["padding_type"], "pad dimensions", "{label}");
                for side in ["left", "top", "right", "bottom"] {
                    let want = o.get(side).cloned().unwrap_or(json!(0));
                    assert_eq!(
                        inputs[format!("padding_type.{side}")],
                        want,
                        "{label}: mirror {side}"
                    );
                }
                assert_eq!(inputs["padding_style"], "mirror image", "{label}");
                // Mirror has no inputs of its own: no colour, no feathering.
                assert_eq!(inputs.as_object().unwrap().len(), 7, "{label}: {inputs}");
                // Its pixels are the canvas; the flat pad is only read for its mask.
                for (id, node) in graph.as_object().unwrap() {
                    for (input, value) in node["inputs"].as_object().unwrap() {
                        assert_ne!(
                            value,
                            &json!([pad, 0]),
                            "{label}: {id}.{input} reads the flat pad's pixels"
                        );
                    }
                }
                mirror
            };
            (canvas, Some((pad, 1)))
        }
        None => {
            assert!(pads.is_empty(), "{label}: nothing to outpaint");
            assert!(mirrors.is_empty(), "{label}: nothing to outpaint");
            (load, None)
        }
    };

    let loaded_masks = nodes_of_class(graph, "LoadImageMask");
    let repaint: (&str, usize) = if mask {
        assert_eq!(loaded_masks.len(), 1, "{label}: want one LoadImageMask");
        let loaded = loaded_masks[0];
        assert_eq!(graph[loaded]["inputs"]["image"], MASK_IMAGE, "{label}");
        assert_eq!(graph[loaded]["inputs"]["channel"], "red", "{label}");
        match border {
            None => (loaded, 0),
            Some(border) => {
                let both = one_fed_by(label, graph, "MaskComposite", "source", (loaded, 0));
                assert_eq!(link_of(graph, both, "destination"), Some(border), "{label}");
                let o = outpaint.unwrap();
                assert_eq!(graph[both]["inputs"]["x"], o["left"], "{label}");
                assert_eq!(graph[both]["inputs"]["y"], json!(0), "{label}: no top pad");
                assert_eq!(graph[both]["inputs"]["operation"], "add", "{label}");
                (both, 0)
            }
        }
    } else {
        assert!(loaded_masks.is_empty(), "{label}: no painted mask to load");
        assert!(nodes_of_class(graph, "MaskComposite").is_empty(), "{label}");
        border.expect("an inpaint has a mask or an outpaint")
    };

    // A soft edge: grown, then blurred.
    let grow = one_fed_by(label, graph, "GrowMask", "mask", repaint);
    assert_eq!(graph[grow]["inputs"]["expand"], 8, "{label}: grown");
    let grown_image = one_fed_by(label, graph, "MaskToImage", "mask", (grow, 0));
    let blur = one_fed_by(label, graph, "ImageBlur", "image", (grown_image, 0));
    assert_eq!(graph[blur]["inputs"]["blur_radius"], 8, "{label}: blurred");
    let soft = one_fed_by(label, graph, "ImageToMask", "image", (blur, 0));

    // The region: cropped out of the canvas (image and soft mask alike), or all of it.
    let region = plan.region;
    let (pixels, blend) = if plan.crops() {
        let crop = one_fed_by(label, graph, "ImageCrop", "image", (canvas, 0));
        let crop_mask = one_fed_by(label, graph, "CropMask", "mask", (soft, 0));
        for node in [crop, crop_mask] {
            for (input, want) in [
                ("x", region.x),
                ("y", region.y),
                ("width", region.width),
                ("height", region.height),
            ] {
                assert_eq!(graph[node]["inputs"][input], want, "{label}: crop {input}");
            }
        }
        (crop, crop_mask)
    } else {
        for class in ["ImageCrop", "CropMask"] {
            assert!(nodes_of_class(graph, class).is_empty(), "{label}: {class}");
        }
        (canvas, soft)
    };

    // Scaled to the working size, its shape kept, the mask with it.
    let scale = one_fed_by(label, graph, "ImageScale", "image", (pixels, 0));
    let to_image = one_fed_by(label, graph, "MaskToImage", "mask", (blend, 0));
    let mask_scale = one_fed_by(label, graph, "ImageScale", "image", (to_image, 0));
    for node in [scale, mask_scale] {
        assert_eq!(graph[node]["inputs"]["width"], working.0, "{label}");
        assert_eq!(graph[node]["inputs"]["height"], working.1, "{label}");
        assert_eq!(graph[node]["inputs"]["crop"], "disabled", "{label}");
    }
    let to_mask = one_fed_by(label, graph, "ImageToMask", "image", (mask_scale, 0));
    assert_eq!(graph[to_mask]["inputs"]["channel"], "red", "{label}");

    // Pasted back onto the canvas, in the decode's place.
    let decode = txt2img_decode(txt2img);
    let decodes = nodes_of_class(graph, "VAEDecode");
    assert_eq!(decodes.len(), 1, "{label}: want one VAEDecode");
    let decoded = decodes[0];
    assert_ne!(decoded, decode, "{label}: the decode moved");
    let back = one_fed_by(label, graph, "ImageScale", "image", (decoded, 0));
    assert_eq!(graph[back]["inputs"]["width"], region.width, "{label}");
    assert_eq!(graph[back]["inputs"]["height"], region.height, "{label}");
    assert_eq!(graph[back]["inputs"]["crop"], "disabled", "{label}");
    assert_eq!(class_of(graph, decode), "ImageCompositeMasked", "{label}");
    assert_eq!(
        link_of(graph, decode, "destination"),
        Some((canvas, 0)),
        "{label}: pasted onto the start image (plus the outpaint)"
    );
    assert_eq!(link_of(graph, decode, "source"), Some((back, 0)), "{label}");
    assert_eq!(link_of(graph, decode, "mask"), Some((blend, 0)), "{label}");
    assert_eq!(graph[decode]["inputs"]["x"], region.x, "{label}");
    assert_eq!(graph[decode]["inputs"]["y"], region.y, "{label}");
    assert_eq!(graph[decode]["inputs"]["resize_source"], false, "{label}");
    // The sampled pixels only reach the save through the paste.
    let readers: Vec<&str> = links(graph)
        .into_iter()
        .filter(|(_, _, from, _)| *from == decoded)
        .map(|(to, _, _, _)| to)
        .collect();
    assert_eq!(
        readers,
        vec![back],
        "{label}: only the paste reads the decode"
    );
    assert_eq!(
        plan.canvas,
        (
            START_SIZE.0
                + outpaint.map_or(0, |o| o["left"].as_u64().unwrap_or(0) as u32)
                + outpaint.map_or(0, |o| o["right"].as_u64().unwrap_or(0) as u32),
            START_SIZE.1
                + outpaint.map_or(0, |o| o["top"].as_u64().unwrap_or(0) as u32)
                + outpaint.map_or(0, |o| o["bottom"].as_u64().unwrap_or(0) as u32)
        ),
        "{label}: the finished image is the start image plus the outpaint"
    );

    let decode_vae = link_of(graph, decoded, "vae");
    let sampler = assert_sampler_denoise(label, graph, txt2img, denoise);
    assert_eq!(
        link_of(graph, decoded, "samples"),
        Some((sampler, 0)),
        "{label}"
    );
    if class_of(graph, sampler) == "KSampler" {
        let imcs = nodes_of_class(graph, "InpaintModelConditioning");
        assert_eq!(imcs.len(), 1, "{label}: want one InpaintModelConditioning");
        let imc = imcs[0];
        assert_eq!(link_of(graph, imc, "pixels"), Some((scale, 0)), "{label}");
        assert_eq!(link_of(graph, imc, "mask"), Some((to_mask, 0)), "{label}");
        assert_eq!(
            link_of(graph, imc, "vae"),
            decode_vae,
            "{label}: decode's VAE"
        );
        assert_eq!(graph[imc]["inputs"]["noise_mask"], true, "{label}");
        for (input, slot) in [("positive", 0), ("negative", 1)] {
            assert_eq!(
                link_of(graph, imc, input),
                link_of(plain, sampler, input),
                "{label}: the inpaint takes the sampler's own {input}"
            );
            assert_eq!(link_of(graph, sampler, input), Some((imc, slot)), "{label}");
        }
        assert_eq!(
            link_of(graph, sampler, "latent_image"),
            Some((imc, 2)),
            "{label}: the sampler starts from the masked image"
        );
        assert!(
            graph.get(latent).is_none(),
            "{label}: the empty latent is gone"
        );
        // Differential diffusion turns the soft edge into a soft change.
        let dds = nodes_of_class(graph, "DifferentialDiffusion");
        assert_eq!(dds.len(), 1, "{label}: want one DifferentialDiffusion");
        // A Fun ControlNet patches the model last, over the differential diffusion.
        assert_eq!(
            model_under_control_patch(graph, sampler),
            Some((dds[0], 0)),
            "{label}"
        );
        if nodes_of_class(graph, "LoraLoader").is_empty() {
            assert_eq!(
                link_of(graph, dds[0], "model"),
                model_under_control_patch(plain, sampler),
                "{label}: the sampler's own model"
            );
        } else {
            // It wraps the LoRA'd model: the LoRAs sit somewhere up its model chain.
            let mut chain = Vec::new();
            let mut at = dds[0];
            while let Some((from, _)) = link_of(graph, at, "model") {
                chain.push(class_of(graph, from));
                at = from;
            }
            assert!(
                chain.contains(&"LoraLoader"),
                "{label}: after the LoRAs, not on {chain:?}"
            );
        }
        return;
    }
    assert!(
        nodes_of_class(graph, "InpaintModelConditioning").is_empty(),
        "{label}"
    );
    assert!(
        nodes_of_class(graph, "DifferentialDiffusion").is_empty(),
        "{label}: custom sampling keeps its plain noise mask"
    );
    assert_eq!(class_of(graph, latent), "SetLatentNoiseMask", "{label}");
    assert_eq!(
        link_of(graph, latent, "mask"),
        Some((to_mask, 0)),
        "{label}"
    );
    let (encode, _) = link_of(graph, latent, "samples").unwrap();
    assert_eq!(class_of(graph, encode), "VAEEncode", "{label}");
    assert_eq!(
        link_of(graph, encode, "pixels"),
        Some((scale, 0)),
        "{label}"
    );
    assert_eq!(
        link_of(graph, encode, "vae"),
        decode_vae,
        "{label}: decode's VAE"
    );
    assert_eq!(
        link_of(graph, sampler, "latent_image"),
        Some((latent, 0)),
        "{label}: the sampler starts from the masked image"
    );
    // The scheduler shifts its schedule for the size it samples at.
    let (split, _) = link_of(graph, sampler, "sigmas").unwrap();
    let (scheduler, _) = link_of(graph, split, "sigmas").unwrap();
    if graph[scheduler]["inputs"].get("width").is_some() {
        assert_eq!(graph[scheduler]["inputs"]["width"], working.0, "{label}");
        assert_eq!(graph[scheduler]["inputs"]["height"], working.1, "{label}");
    }
    // The guider keeps its own conditioning.
    for input in ["guider", "noise", "sampler"] {
        assert_eq!(
            link_of(graph, sampler, input),
            link_of(plain, sampler, input),
            "{label}: {input}"
        );
    }
}

/// The decode node of `txt2img`: an inpaint pastes its result back in that node's place.
fn txt2img_decode(txt2img: &Value) -> &str {
    let decodes = nodes_of_class(txt2img, "VAEDecode");
    assert_eq!(decodes.len(), 1, "txt2img has one VAEDecode");
    decodes[0]
}

#[test]
fn every_shipped_blueprint_crops_a_mask_at_the_edges_and_corners() {
    let (w, h) = START_SIZE;
    let masks = [
        (
            "top left corner",
            PixelBox {
                x: 0,
                y: 0,
                width: 40,
                height: 30,
            },
        ),
        (
            "bottom right corner",
            PixelBox {
                x: w - 40,
                y: h - 30,
                width: 40,
                height: 30,
            },
        ),
        (
            "left edge",
            PixelBox {
                x: 0,
                y: 250,
                width: 30,
                height: 100,
            },
        ),
        (
            "top edge, wide",
            PixelBox {
                x: 100,
                y: 0,
                width: 600,
                height: 20,
            },
        ),
        (
            "a dot",
            PixelBox {
                x: 400,
                y: 300,
                width: 1,
                height: 1,
            },
        ),
        (
            "the whole image",
            PixelBox {
                x: 0,
                y: 0,
                width: w,
                height: h,
            },
        ),
    ];
    for id in varying_ids() {
        let manifest = load(&id);
        let txt2img = compile_ok(&id, &manifest, &ui_values(&manifest));
        for (name, painted) in masks {
            let label = format!("{id} inpaint {name}");
            let values = with_painted_inpaint(ui_values(&manifest), 1.0, Some(painted), None);
            let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
            assert_painted_inpaint(&label, &graph, &txt2img, &txt2img, 1.0, Some(painted), None);
            let plan = expected_plan(Some(painted), None, false);
            let region = plan.region;
            assert!(
                region.x + region.width <= w && region.y + region.height <= h,
                "{label}: {region:?} is inside the picture"
            );
            // Only the whole-image mask samples the whole picture.
            assert_eq!(plan.crops(), name != "the whole image", "{label}");
            assert_eq!(
                nodes_of_class(&graph, "ImageCrop").len(),
                usize::from(plan.crops()),
                "{label}"
            );
        }
    }
}

#[test]
fn every_shipped_blueprint_samples_the_whole_picture_when_asked_or_when_the_mask_is_big() {
    let dot = PixelBox {
        x: 400,
        y: 300,
        width: 10,
        height: 10,
    };
    // The kitten's region would cover most of the picture: it is not cropped.
    assert!(!expected_plan(Some(KITTEN), None, false).crops());
    assert!(expected_plan(Some(dot), None, false).crops());
    for id in varying_ids() {
        let manifest = load(&id);
        for (name, painted, area, crops) in [
            ("dot, around the mask", dot, None, true),
            ("dot, whole image", dot, Some("whole"), false),
            ("kitten, around the mask", KITTEN, Some("mask"), false),
        ] {
            let label = format!("{id} inpaint {name}");
            let mut values = with_painted_inpaint(ui_values(&manifest), 1.0, Some(painted), None);
            if let Some(area) = area {
                values.get_mut("img2img").unwrap()["inpaintArea"] = json!(area);
            }
            let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
            assert_eq!(
                nodes_of_class(&graph, "ImageCrop").len(),
                usize::from(crops),
                "{label}"
            );
            assert_eq!(
                nodes_of_class(&graph, "CropMask").len(),
                usize::from(crops),
                "{label}"
            );
            let pastes = nodes_of_class(&graph, "ImageCompositeMasked");
            assert_eq!(pastes.len(), 1, "{label}");
            let paste = &graph[pastes[0]]["inputs"];
            let (source, _) = link_of(&graph, pastes[0], "source").unwrap();
            let back = &graph[source]["inputs"];
            if crops {
                assert_ne!(
                    (&back["width"], &back["height"]),
                    (&json!(800), &json!(600))
                );
            } else {
                assert_eq!(
                    (&paste["x"], &paste["y"]),
                    (&json!(0), &json!(0)),
                    "{label}"
                );
                assert_eq!(
                    (&back["width"], &back["height"]),
                    (&json!(START_SIZE.0), &json!(START_SIZE.1)),
                    "{label}: the whole picture is pasted back"
                );
            }
        }
    }
}

#[test]
fn an_inpaint_with_a_control_image_samples_the_whole_picture_at_its_working_size() {
    let mut steered = 0;
    for id in varying_ids() {
        let manifest = load(&id);
        if !takes_controlnet(&manifest) {
            continue;
        }
        steered += 1;
        let label = format!("{id} inpaint + controlnet");
        let txt2img = compile_ok(&id, &manifest, &ui_values(&manifest));
        let values = with_inpaint(
            with_controlnet(ui_values(&manifest), ControlType::Depth, Some(0.8)),
            1.0,
            true,
            None,
        );
        let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
        for class in ["ImageCrop", "CropMask"] {
            assert!(nodes_of_class(&graph, class).is_empty(), "{label}: {class}");
        }
        let whole = InpaintPlan::new(START_SIZE, None, Some(KITTEN), true).unwrap();
        let working = whole.working_size(job_size(&txt2img));
        let control = nodes_of_class(&graph, "LoadImage")
            .into_iter()
            .find(|id| graph[*id]["inputs"]["image"] == CONTROL_IMAGE)
            .expect("the control image is loaded");
        let scale = one_fed_by(&label, &graph, "ImageScale", "image", (control, 0));
        assert_eq!(graph[scale]["inputs"]["width"], working.0, "{label}");
        assert_eq!(graph[scale]["inputs"]["height"], working.1, "{label}");
        let composite = txt2img_decode(&txt2img);
        assert_eq!(
            class_of(&graph, composite),
            "ImageCompositeMasked",
            "{label}"
        );
        assert_eq!(graph[composite]["inputs"]["x"], 0, "{label}");
    }
    assert!(steered > 0, "no shipped Blueprint takes a ControlNet");
}

#[test]
fn an_inpaint_needs_its_start_image_size_and_something_painted() {
    let manifest = load("sdxl-base");
    let mut values = with_inpaint(ui_values(&manifest), 1.0, true, None);
    values
        .get_mut("img2img")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("imageSize");
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("not loaded into ComfyUI"), "{err}");

    // A mask with nothing painted on it repaints nothing.
    let values = with_painted_inpaint(ui_values(&manifest), 1.0, None, None);
    let mut values = values;
    let request = values.get_mut("img2img").unwrap();
    request["maskPath"] = json!("C:/uploads/upload_mask.png");
    request["maskImage"] = json!(MASK_IMAGE);
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("Nothing is painted"), "{err}");
    // With an outpaint it still grows the canvas.
    values.get_mut("img2img").unwrap()["outpaint"] = test_outpaint();
    let graph = compile_ok("blank mask + outpaint", &manifest, &values);
    assert!(nodes_of_class(&graph, "ImageCrop").is_empty());
    assert_eq!(nodes_of_class(&graph, "ImageCompositeMasked").len(), 1);
}

/// The inpaint shapes every family must compile: a mask, an outpaint (mirrored, and with a
/// plain edge fill), and both.
fn inpaint_cases() -> [(&'static str, bool, Option<Value>); 4] {
    let mut plain = test_outpaint();
    plain["edgeFill"] = json!("plain");
    [
        ("mask", true, None),
        ("outpaint", false, Some(test_outpaint())),
        ("plain outpaint", false, Some(plain)),
        ("mask + outpaint", true, Some(test_outpaint())),
    ]
}

#[test]
fn every_shipped_blueprint_compiles_an_inpaint_graph() {
    let mut families = HashSet::new();
    for id in varying_ids() {
        let manifest = load(&id);
        let arch = RecipeArch::parse(&manifest.arch).expect("shipped arch");
        // Every family has an inpaint path; drop this when one doesn't.
        assert!(arch_profile(arch).inpaint, "{id}: {arch} has no inpaint");
        families.insert(arch);
        let txt2img = compile_ok(&id, &manifest, &ui_values(&manifest));
        for (name, mask, outpaint) in inpaint_cases() {
            for denoise in [0.5, 1.0] {
                let label = format!("{id} inpaint {name} {denoise}");
                let values = with_inpaint(ui_values(&manifest), denoise, mask, outpaint.clone());
                let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
                assert_inpaint(
                    &label,
                    &graph,
                    &txt2img,
                    &txt2img,
                    denoise,
                    mask,
                    outpaint.as_ref(),
                );
            }
        }
    }
    assert_eq!(
        families.len(),
        RecipeArch::ALL.len(),
        "a shipped Blueprint for every family inpaints"
    );
}

#[test]
fn every_shipped_blueprint_inpaints_with_loras_and_each_upscaler() {
    for id in varying_ids() {
        let manifest = load(&id);
        let txt2img = compile_ok(&id, &manifest, &ui_values(&manifest));
        for (name, upscale) in upscale_options() {
            let label = format!("{id} inpaint + {name}");
            let mut values = with_inpaint(ui_values(&manifest), 1.0, true, Some(test_outpaint()));
            if manifest.capabilities.loras {
                values = with_loras(values);
            }
            values.insert("upscale".into(), upscale);
            let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
            assert_inpaint(
                &label,
                &graph,
                &txt2img,
                &txt2img,
                1.0,
                true,
                Some(&test_outpaint()),
            );
            if manifest.capabilities.loras {
                assert_lora_chain(&label, &graph);
            }
        }
    }
}

#[test]
fn an_inpaint_needs_its_mask_staged_and_an_inpaint_blueprint_needs_one() {
    let mut manifest = load("sdxl-base");
    let mut values = with_inpaint(ui_values(&manifest), 1.0, true, None);
    // The Studio's request: the start image staged, the mask not yet.
    values
        .get_mut("img2img")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("maskImage");
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("inpaint mask was not loaded"), "{err}");
    let values = with_inpaint(
        ui_values(&manifest),
        1.0,
        false,
        Some(json!({ "left": 4096 })),
    );
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("at most 2048 pixels"), "{err}");

    // An inpaint Blueprint compiles like any other once it has a mask or an outpaint, and
    // refuses a plain Vary or nothing at all.
    manifest.flow_type = "inpaint".into();
    let txt2img = compile_ok("sdxl-base", &load("sdxl-base"), &ui_values(&manifest));
    for (name, mask, outpaint) in inpaint_cases() {
        let label = format!("inpaint Blueprint {name}");
        let values = with_inpaint(ui_values(&manifest), 1.0, mask, outpaint.clone());
        let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
        assert_inpaint(
            &label,
            &graph,
            &txt2img,
            &txt2img,
            1.0,
            mask,
            outpaint.as_ref(),
        );
    }
    let err = compile(&manifest, &with_img2img(ui_values(&manifest), 0.5)).unwrap_err();
    assert!(err.contains("repaints part of an image"), "{err}");
    let err = compile(&manifest, &ui_values(&manifest)).unwrap_err();
    assert!(err.contains("starts from an image"), "{err}");

    // Its images still refine: the refine works on the image, not the start image or mask.
    let (_, usdu) = &upscale_options()[1];
    let mut upscale = usdu.clone();
    upscale["sourceImage"] = json!("in.png");
    let mut values = with_inpaint(ui_values(&manifest), 1.0, true, Some(test_outpaint()));
    values.insert("upscale".into(), upscale);
    let graph = compile_upscale(Some(&manifest), &values).unwrap();
    assert_valid_graph("inpaint Blueprint refine", &graph);
    for class in [
        "InpaintModelConditioning",
        "LoadImageMask",
        "ImagePadForOutpaint",
        "PadImageNode",
    ] {
        assert!(
            nodes_of_class(&graph, class).is_empty(),
            "refine has {class}"
        );
    }
}

/// The control image's copy in ComfyUI's input folder, as a run names it.
const CONTROL_IMAGE: &str = "oga_control_map.png";
/// The ControlNet model file the tests pick.
const CONTROL_MODEL: &str = "union.safetensors";

/// `values` with a ControlNet request the run has staged.
fn with_controlnet(
    mut values: HashMap<String, Value>,
    control_type: ControlType,
    strength: Option<f64>,
) -> HashMap<String, Value> {
    let mut request = json!({
        "path": "C:/gallery/map.png",
        "controlType": control_type,
        "model": CONTROL_MODEL,
        "image": CONTROL_IMAGE
    });
    if let Some(s) = strength {
        request["strength"] = json!(s);
    }
    values.insert("controlnet".into(), request);
    values
}

/// The model `sampler` reads, under the `ZImageFunControlnet` a Fun ControlNet patches it
/// with last, if any.
fn model_under_control_patch<'a>(graph: &'a Value, sampler: &str) -> Option<(&'a str, usize)> {
    let model = link_of(graph, sampler, "model")?;
    if class_of(graph, model.0) == "ZImageFunControlnet" {
        link_of(graph, model.0, "model")
    } else {
        Some(model)
    }
}

/// The way `manifest`'s arch runs a ControlNet; `None` when it takes none.
fn controlnet_method(manifest: &ManifestFile) -> Option<ControlNetMethod> {
    let arch = RecipeArch::parse(&manifest.arch).expect("shipped arch");
    arch_profile(arch).controlnet.map(|c| c.method)
}

/// Whether `manifest`'s arch takes a ControlNet.
fn takes_controlnet(manifest: &ManifestFile) -> bool {
    controlnet_method(manifest).is_some()
}

/// The node that reads the control image the arch's way: its one `ControlNetApplyAdvanced`
/// or `ZImageFunControlnet`.
fn control_apply<'a>(label: &str, graph: &'a Value) -> &'a str {
    let applies: Vec<&str> = ["ControlNetApplyAdvanced", "ZImageFunControlnet"]
        .into_iter()
        .flat_map(|class| nodes_of_class(graph, class))
        .collect();
    assert_eq!(applies.len(), 1, "{label}: want one ControlNet apply node");
    applies[0]
}

/// Check `graph` (`plain` compiled the same without a control image) steers its sampler
/// with the control image: loaded, scaled and centre-cropped to the job's size (edges traced
/// for Canny), then read the arch's way. `ControlNetApplyAdvanced` reads the ControlNet
/// model, takes the conditioning the sampler read in `plain` and feeds both of the sampler's
/// inputs; `ZImageFunControlnet` reads the Fun ControlNet and patches the model the sampler
/// read in `plain`, leaving its conditioning as it was.
fn assert_controlnet(
    label: &str,
    method: ControlNetMethod,
    graph: &Value,
    plain: &Value,
    control_type: ControlType,
    strength: f64,
) {
    let loads: Vec<&str> = nodes_of_class(graph, "LoadImage")
        .into_iter()
        .filter(|id| graph[*id]["inputs"]["image"] == CONTROL_IMAGE)
        .collect();
    assert_eq!(
        loads.len(),
        1,
        "{label}: want one LoadImage of the control image"
    );
    let scale: Vec<&str> = nodes_of_class(graph, "ImageScale")
        .into_iter()
        .filter(|id| link_of(graph, id, "image") == Some((loads[0], 0)))
        .collect();
    assert_eq!(scale.len(), 1, "{label}: want the control image scaled");
    let scale = scale[0];
    let latent: Vec<&str> = EMPTY_LATENT_CLASSES
        .iter()
        .flat_map(|class| nodes_of_class(plain, class))
        .collect();
    for side in ["width", "height"] {
        assert_eq!(
            graph[scale]["inputs"][side], plain[latent[0]]["inputs"][side],
            "{label}: the control image is scaled to the job's {side}"
        );
    }
    assert_eq!(graph[scale]["inputs"]["crop"], "center", "{label}");

    let canny = nodes_of_class(graph, "Canny");
    let control_image = if control_type == ControlType::Canny {
        assert_eq!(canny.len(), 1, "{label}: Canny traces the edges");
        assert_eq!(
            link_of(graph, canny[0], "image"),
            Some((scale, 0)),
            "{label}"
        );
        canny[0]
    } else {
        assert!(
            canny.is_empty(),
            "{label}: a {control_type:?} map is used as it is"
        );
        scale
    };

    let samplers = nodes_of_class(graph, "KSampler");
    assert_eq!(samplers.len(), 1, "{label}: want one KSampler");
    let sampler = samplers[0];
    let decode = nodes_of_class(graph, "VAEDecode")[0];
    if method == ControlNetMethod::FunModelPatch {
        assert!(
            nodes_of_class(graph, "ControlNetLoader").is_empty(),
            "{label}: a Fun ControlNet is a model patch"
        );
        let apply = control_apply(label, graph);
        let loader = link_of(graph, apply, "model_patch").unwrap().0;
        assert_eq!(class_of(graph, loader), "ModelPatchLoader", "{label}");
        assert_eq!(graph[loader]["inputs"]["name"], CONTROL_MODEL, "{label}");
        assert_eq!(
            link_of(graph, apply, "image"),
            Some((control_image, 0)),
            "{label}"
        );
        assert_eq!(graph[apply]["inputs"]["strength"], strength, "{label}");
        assert_eq!(graph[apply]["inputs"]["start_percent"], 0.0, "{label}");
        assert_eq!(graph[apply]["inputs"]["end_percent"], 1.0, "{label}");
        assert_eq!(
            link_of(graph, apply, "vae"),
            link_of(graph, decode, "vae"),
            "{label}: the ControlNet encodes with the decode's VAE"
        );
        let plain_sampler = nodes_of_class(plain, "KSampler")[0];
        assert_eq!(
            link_of(graph, apply, "model"),
            link_of(plain, plain_sampler, "model"),
            "{label}: the Fun ControlNet patches the model the sampler read"
        );
        assert_eq!(
            link_of(graph, sampler, "model"),
            Some((apply, 0)),
            "{label}"
        );
        for input in ["positive", "negative"] {
            assert_eq!(
                link_of(graph, sampler, input),
                link_of(plain, plain_sampler, input),
                "{label}: the {input} conditioning is the plain one"
            );
        }
        return;
    }

    let loaders = nodes_of_class(graph, "ControlNetLoader");
    assert_eq!(loaders.len(), 1, "{label}: want one ControlNetLoader");
    assert_eq!(
        graph[loaders[0]]["inputs"]["control_net_name"], CONTROL_MODEL,
        "{label}"
    );
    let applies = nodes_of_class(graph, "ControlNetApplyAdvanced");
    assert_eq!(
        applies.len(),
        1,
        "{label}: want one ControlNetApplyAdvanced"
    );
    let apply = applies[0];
    assert_eq!(
        link_of(graph, apply, "control_net"),
        Some((loaders[0], 0)),
        "{label}"
    );
    assert_eq!(
        link_of(graph, apply, "image"),
        Some((control_image, 0)),
        "{label}"
    );
    assert_eq!(graph[apply]["inputs"]["strength"], strength, "{label}");
    assert_eq!(graph[apply]["inputs"]["start_percent"], 0.0, "{label}");
    assert_eq!(graph[apply]["inputs"]["end_percent"], 1.0, "{label}");
    assert_eq!(
        link_of(graph, apply, "vae"),
        link_of(graph, decode, "vae"),
        "{label}: the ControlNet gets the decode's VAE"
    );

    for (input, slot) in [("positive", 0), ("negative", 1)] {
        assert_eq!(
            link_of(graph, apply, input),
            link_of(plain, sampler, input),
            "{label}: the ControlNet takes the sampler's own {input}"
        );
        assert_eq!(
            link_of(graph, sampler, input),
            Some((apply, slot)),
            "{label}: the sampler reads the steered {input}"
        );
    }
}

#[test]
fn every_shipped_blueprint_that_takes_a_controlnet_compiles_one() {
    let mut steered = 0;
    let mut patched = 0;
    for id in varying_ids() {
        let manifest = load(&id);
        let Some(method) = controlnet_method(&manifest) else {
            continue;
        };
        steered += 1;
        if method == ControlNetMethod::FunModelPatch {
            patched += 1;
        }
        let plain = compile_ok(&id, &manifest, &ui_values(&manifest));
        for control_type in ControlType::ALL {
            for strength in [None, Some(0.35), Some(1.5)] {
                let label = format!("{id} controlnet {control_type:?} {strength:?}");
                let values = with_controlnet(ui_values(&manifest), *control_type, strength);
                let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
                assert_controlnet(
                    &label,
                    method,
                    &graph,
                    &plain,
                    *control_type,
                    strength.unwrap_or(CONTROLNET_STRENGTH_DEFAULT),
                );
            }
        }
    }
    // SD 1.5, SDXL, Pony, Illustrious, SD 3.5, Flux, Qwen Image and Z-Image each have at
    // least one.
    assert!(
        steered >= 8,
        "only {steered} Blueprints in the corpus take a ControlNet"
    );
    // Z-Image Turbo and Base patch the model with a Fun ControlNet.
    assert!(
        patched >= 2,
        "only {patched} Blueprints in the corpus take a Fun ControlNet"
    );
}

#[test]
fn a_controlnet_works_with_a_vary_loras_and_each_upscaler() {
    for id in varying_ids() {
        let manifest = load(&id);
        let Some(method) = controlnet_method(&manifest) else {
            continue;
        };
        let plain = compile_ok(&id, &manifest, &ui_values(&manifest));
        let plain_sampler = nodes_of_class(&plain, "KSampler")[0];
        for (name, upscale) in upscale_options() {
            let label = format!("{id} controlnet + img2img + {name}");
            let mut values = with_controlnet(ui_values(&manifest), ControlType::Depth, Some(0.9));
            values = with_img2img(values, 0.5);
            if manifest.capabilities.loras {
                values = with_loras(values);
            }
            values.insert("upscale".into(), upscale);
            let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
            assert_controlnet(&label, method, &graph, &plain, ControlType::Depth, 0.9);
            // The start image is encoded at the size the control image was scaled to.
            assert_img2img(&label, &graph, &plain, 0.5);
            if manifest.capabilities.loras {
                assert_lora_chain(&label, &graph);
            }
            // Ultimate SD Upscale refines tiles with the plain conditioning and model: the
            // control image matches the whole image, not a tile.
            for usdu in nodes_of_class(&graph, "UltimateSDUpscale") {
                for input in ["positive", "negative"] {
                    assert_eq!(
                        link_of(&graph, usdu, input),
                        link_of(&plain, plain_sampler, input),
                        "{label}: USDU {input}"
                    );
                }
                let model = link_of(&graph, usdu, "model").unwrap().0;
                assert_ne!(
                    class_of(&graph, model),
                    "ZImageFunControlnet",
                    "{label}: USDU model"
                );
            }
        }
    }
}

#[test]
fn an_inpaint_takes_the_controlnet_conditioning() {
    for id in varying_ids() {
        let manifest = load(&id);
        let Some(method) = controlnet_method(&manifest) else {
            continue;
        };
        let txt2img = compile_ok(&id, &manifest, &ui_values(&manifest));
        let steered = with_controlnet(ui_values(&manifest), ControlType::Canny, Some(0.7));
        let plain = compile_ok(&id, &manifest, &steered);
        for (name, mask, outpaint) in inpaint_cases() {
            let label = format!("{id} controlnet + inpaint {name}");
            let values = with_inpaint(steered.clone(), 1.0, mask, outpaint.clone());
            let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
            // The ControlNet steers the conditioning the inpaint then masks.
            assert_inpaint(
                &label,
                &graph,
                &txt2img,
                &plain,
                1.0,
                mask,
                outpaint.as_ref(),
            );
            let apply = control_apply(&label, &graph);
            let imc = nodes_of_class(&graph, "InpaintModelConditioning")[0];
            match method {
                ControlNetMethod::ApplyAdvanced => {
                    for (input, slot) in [("positive", 0), ("negative", 1)] {
                        assert_eq!(link_of(&graph, imc, input), Some((apply, slot)), "{label}");
                    }
                }
                // A Fun ControlNet patches the model the inpaint samples with, after the
                // DifferentialDiffusion it reads; the inpaint masks the plain conditioning.
                ControlNetMethod::FunModelPatch => {
                    let sampler = nodes_of_class(&graph, "KSampler")[0];
                    assert_eq!(
                        link_of(&graph, sampler, "model"),
                        Some((apply, 0)),
                        "{label}"
                    );
                    let wrapped = link_of(&graph, apply, "model").unwrap().0;
                    assert_eq!(
                        class_of(&graph, wrapped),
                        "DifferentialDiffusion",
                        "{label}"
                    );
                    let positive = link_of(&graph, imc, "positive").unwrap().0;
                    assert_eq!(class_of(&graph, positive), "CLIPTextEncode", "{label}");
                }
            }
        }
    }
}

/// The preprocessor node class each map type is made with, from a photo.
fn preprocessor_class(control_type: ControlType) -> Option<&'static str> {
    match control_type {
        ControlType::Depth => Some("DepthAnythingV2Preprocessor"),
        ControlType::Pose => Some("OpenposePreprocessor"),
        ControlType::Lineart => Some("LineArtPreprocessor"),
        ControlType::Canny | ControlType::Tile => None,
    }
}

#[test]
fn a_photo_is_preprocessed_into_the_map_its_type_reads() {
    for id in varying_ids() {
        let manifest = load(&id);
        let Some(method) = controlnet_method(&manifest) else {
            continue;
        };
        for control_type in ControlType::ALL {
            let label = format!("{id} preprocess {control_type:?}");
            let mut values = with_controlnet(ui_values(&manifest), *control_type, Some(0.9));
            values.get_mut("controlnet").unwrap()["preprocess"] = json!(true);
            let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
            let apply = control_apply(&label, &graph);
            let scale = nodes_of_class(&graph, "ImageScale")
                .into_iter()
                .find(|s| class_of(&graph, link_of(&graph, s, "image").unwrap().0) == "LoadImage")
                .expect("the control image is scaled");
            let pins = crate::pins::managed_pin_ids_for_workflow(&graph);
            match preprocessor_class(*control_type) {
                Some(class) => {
                    let made = nodes_of_class(&graph, class);
                    assert_eq!(made.len(), 1, "{label}: want one {class}");
                    // The map is made from the scaled, cropped picture and read by the
                    // ControlNet in its place.
                    assert_eq!(
                        link_of(&graph, made[0], "image"),
                        Some((scale, 0)),
                        "{label}"
                    );
                    assert_eq!(
                        link_of(&graph, apply, "image"),
                        Some((made[0], 0)),
                        "{label}"
                    );
                    // The run installs the preprocessors on first use.
                    assert_eq!(pins, [crate::pins::CONTROLNET_AUX_NODE_ID], "{label}");
                }
                None => {
                    // Edges are traced by core Canny and tile reads the picture: nothing
                    // to install.
                    assert!(pins.is_empty(), "{label}: {pins:?}");
                    let plain = compile_ok(&id, &manifest, &ui_values(&manifest));
                    assert_controlnet(&label, method, &graph, &plain, *control_type, 0.9);
                }
            }
        }
    }
}

#[test]
fn a_catalog_union_controlnet_is_told_what_it_reads() {
    let union_model = "xinsir-controlnet-union-sdxl-promax.safetensors";
    assert!(crate::control_models::is_union_controlnet(union_model));
    for id in ["sdxl-base", "animagine-xl-4", "pony-v6", "mine-illustrious"] {
        let manifest = load(id);
        for (control_type, want) in [
            (ControlType::Canny, "canny/lineart/anime_lineart/mlsd"),
            (ControlType::Depth, "depth"),
            (ControlType::Pose, "openpose"),
            (ControlType::Lineart, "canny/lineart/anime_lineart/mlsd"),
            (ControlType::Tile, "tile"),
        ] {
            let label = format!("{id} union {control_type:?}");
            let mut values = with_controlnet(ui_values(&manifest), control_type, None);
            values.get_mut("controlnet").unwrap()["model"] = json!(union_model);
            values.get_mut("controlnet").unwrap()["preprocess"] = json!(true);
            let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
            let loader = nodes_of_class(&graph, "ControlNetLoader")[0];
            let set = nodes_of_class(&graph, "SetUnionControlNetType");
            assert_eq!(set.len(), 1, "{label}");
            assert_eq!(
                link_of(&graph, set[0], "control_net"),
                Some((loader, 0)),
                "{label}"
            );
            assert_eq!(graph[set[0]]["inputs"]["type"], want, "{label}");
            let apply = nodes_of_class(&graph, "ControlNetApplyAdvanced")[0];
            assert_eq!(
                link_of(&graph, apply, "control_net"),
                Some((set[0], 0)),
                "{label}"
            );
            // xinsir's union model was trained on thicker pose sticks.
            for pose in nodes_of_class(&graph, "OpenposePreprocessor") {
                assert_eq!(graph[pose]["inputs"]["scale_stick_for_xinsr_cn"], "enable");
            }
        }
        // Any other file is left in its own mode.
        let values = with_controlnet(ui_values(&manifest), ControlType::Depth, None);
        let graph = compile_ok(id, &manifest, &values);
        assert!(
            nodes_of_class(&graph, "SetUnionControlNetType").is_empty(),
            "{id}"
        );
    }
}

/// The style reference picture's copy in ComfyUI's input folder, as a run names it.
const STYLE_IMAGE: &str = "oga_style_look.png";

/// `values` with a style reference the run has staged, run the arch's first way.
fn with_style(values: HashMap<String, Value>, strength: Option<f64>) -> HashMap<String, Value> {
    with_style_method(values, strength, None)
}

/// `values` with a style reference the run has staged, run `method`'s way (`None`: the
/// arch's first).
fn with_style_method(
    mut values: HashMap<String, Value>,
    strength: Option<f64>,
    method: Option<StyleReference>,
) -> HashMap<String, Value> {
    let mut request = json!({ "path": "C:/gallery/look.png", "image": STYLE_IMAGE });
    if let Some(s) = strength {
        request["strength"] = json!(s);
    }
    if let Some(m) = method {
        request["method"] = json!(m);
    }
    values.insert("styleReference".into(), request);
    values
}

/// The ways `manifest`'s arch takes a style reference, the default first.
fn styles_of(manifest: &ManifestFile) -> &'static [StyleReference] {
    arch_profile(RecipeArch::parse(&manifest.arch).expect("shipped arch")).style_references
}

/// `style`'s catalog file in the models folder `folder`.
fn style_file(style: StyleReference, folder: &str) -> crate::control_models::ModelFile {
    *crate::control_models::style_files(style)
        .iter()
        .find(|f| f.folder == folder)
        .unwrap_or_else(|| panic!("{style:?} has no file in {folder}"))
}

/// The node that reads `from`'s output 0 on `sampler`'s `input` path: the sampler itself, or
/// the inpaint's `InpaintModelConditioning` it reads through.
fn reads_on_path<'a>(graph: &'a Value, sampler: &'a str, input: &str) -> (&'a str, usize) {
    let (first, slot) = link_of(graph, sampler, input).unwrap();
    if class_of(graph, first) == "InpaintModelConditioning" {
        link_of(graph, first, input).unwrap()
    } else {
        (first, slot)
    }
}

/// Check `graph` (`plain` compiled the same without a style reference) carries the picture's
/// look into its one `KSampler`, `style`'s way: an IP-Adapter on the model it read in
/// `plain`, Flux Redux on the positive conditioning it read there, USO's LoRA and
/// `USOStyleReference` on the model, or Krea 2's LoRA on the model with the prompt re-encoded
/// with the picture.
fn assert_style(label: &str, graph: &Value, plain: &Value, style: StyleReference, strength: f64) {
    let loads: Vec<&str> = nodes_of_class(graph, "LoadImage")
        .into_iter()
        .filter(|id| graph[*id]["inputs"]["image"] == STYLE_IMAGE)
        .collect();
    assert_eq!(loads.len(), 1, "{label}: want one LoadImage of the picture");
    let vision = nodes_of_class(graph, "CLIPVisionLoader");
    if style == StyleReference::Krea2StyleLora {
        assert!(
            vision.is_empty(),
            "{label}: Krea 2 reads it with its text encoder"
        );
    } else {
        let encoder = style_file(style, crate::control_models::CLIP_VISION_MODELS_DIR);
        assert_eq!(vision.len(), 1, "{label}");
        assert_eq!(
            graph[vision[0]]["inputs"]["clip_name"], encoder.filename,
            "{label}"
        );
    }
    let sampler = nodes_of_class(graph, "KSampler")[0];
    let plain_sampler = nodes_of_class(plain, "KSampler")[0];
    // The nodes the style needs (the upscale tail's are its own).
    let pins: Vec<&str> = crate::pins::managed_pin_ids_for_workflow(graph)
        .into_iter()
        .filter(|id| *id != "usdu")
        .collect();
    match style {
        StyleReference::IpAdapterSd15 | StyleReference::IpAdapterSdxl => {
            let ipa = nodes_of_class(graph, "IPAdapterAdvanced");
            assert_eq!(ipa.len(), 1, "{label}");
            let ipa = ipa[0];
            assert_eq!(
                link_of(graph, ipa, "model"),
                link_of(plain, plain_sampler, "model"),
                "{label}: the IP-Adapter patches the model the sampler read"
            );
            assert_eq!(link_of(graph, sampler, "model"), Some((ipa, 0)), "{label}");
            assert_eq!(link_of(graph, ipa, "image"), Some((loads[0], 0)), "{label}");
            assert_eq!(
                link_of(graph, ipa, "clip_vision"),
                Some((vision[0], 0)),
                "{label}"
            );
            let loader = link_of(graph, ipa, "ipadapter").unwrap().0;
            assert_eq!(class_of(graph, loader), "IPAdapterModelLoader", "{label}");
            assert_eq!(
                graph[loader]["inputs"]["ipadapter_file"],
                style_file(style, crate::control_models::IPADAPTER_MODELS_DIR).filename,
                "{label}"
            );
            assert_eq!(graph[ipa]["inputs"]["weight"], strength, "{label}");
            let weight_type = if style == StyleReference::IpAdapterSdxl {
                "style transfer"
            } else {
                "linear"
            };
            assert_eq!(graph[ipa]["inputs"]["weight_type"], weight_type, "{label}");
            // The conditioning is the plain one.
            assert_eq!(
                link_of(graph, sampler, "positive"),
                link_of(plain, plain_sampler, "positive"),
                "{label}"
            );
            assert_eq!(pins, [crate::pins::IPADAPTER_NODE_ID], "{label}");
        }
        StyleReference::FluxRedux => {
            let apply = nodes_of_class(graph, "StyleModelApply");
            assert_eq!(apply.len(), 1, "{label}");
            let apply = apply[0];
            assert_eq!(
                link_of(graph, apply, "conditioning"),
                link_of(plain, plain_sampler, "positive"),
                "{label}: Redux adds to the conditioning the sampler read"
            );
            assert_eq!(
                link_of(graph, sampler, "positive"),
                Some((apply, 0)),
                "{label}"
            );
            let encode = link_of(graph, apply, "clip_vision_output").unwrap().0;
            assert_eq!(class_of(graph, encode), "CLIPVisionEncode", "{label}");
            assert_eq!(
                link_of(graph, encode, "image"),
                Some((loads[0], 0)),
                "{label}"
            );
            assert_eq!(
                link_of(graph, encode, "clip_vision"),
                Some((vision[0], 0)),
                "{label}"
            );
            let loader = link_of(graph, apply, "style_model").unwrap().0;
            assert_eq!(
                graph[loader]["inputs"]["style_model_name"],
                style_file(style, crate::control_models::STYLE_MODELS_DIR).filename,
                "{label}"
            );
            assert_eq!(graph[apply]["inputs"]["strength"], strength, "{label}");
            assert_eq!(
                graph[apply]["inputs"]["strength_type"], "multiply",
                "{label}"
            );
            assert_eq!(
                link_of(graph, sampler, "model"),
                link_of(plain, plain_sampler, "model"),
                "{label}"
            );
            // Core nodes only.
            assert!(pins.is_empty(), "{label}: {pins:?}");
        }
        StyleReference::FluxUso => {
            let apply = nodes_of_class(graph, "USOStyleReference");
            assert_eq!(apply.len(), 1, "{label}");
            let apply = apply[0];
            assert_eq!(
                link_of(graph, sampler, "model"),
                Some((apply, 0)),
                "{label}"
            );
            let lora = assert_style_lora(label, graph, plain, style, strength);
            assert_eq!(link_of(graph, apply, "model"), Some((lora, 0)), "{label}");
            let patch = link_of(graph, apply, "model_patch").unwrap().0;
            assert_eq!(class_of(graph, patch), "ModelPatchLoader", "{label}");
            assert_eq!(
                graph[patch]["inputs"]["name"],
                style_file(style, crate::recipe::MODEL_PATCHES_DIR).filename,
                "{label}"
            );
            let encode = link_of(graph, apply, "clip_vision_output").unwrap().0;
            assert_eq!(class_of(graph, encode), "CLIPVisionEncode", "{label}");
            assert_eq!(
                link_of(graph, encode, "image"),
                Some((loads[0], 0)),
                "{label}"
            );
            assert_eq!(
                link_of(graph, encode, "clip_vision"),
                Some((vision[0], 0)),
                "{label}"
            );
            assert_eq!(graph[encode]["inputs"]["crop"], "center", "{label}");
            // The conditioning is the plain one.
            for input in ["positive", "negative"] {
                assert_eq!(
                    link_of(graph, sampler, input),
                    link_of(plain, plain_sampler, input),
                    "{label}: {input}"
                );
            }
            assert!(pins.is_empty(), "{label}: {pins:?}");
        }
        StyleReference::Krea2StyleLora => {
            let lora = assert_style_lora(label, graph, plain, style, strength);
            assert_eq!(link_of(graph, sampler, "model"), Some((lora, 0)), "{label}");
            // The prompt the sampler read, re-encoded with the picture as a reference.
            let plain_encode = reads_on_path(plain, plain_sampler, "positive").0;
            assert_eq!(class_of(plain, plain_encode), "CLIPTextEncode", "{label}");
            let methods = nodes_of_class(graph, "FluxKontextMultiReferenceLatentMethod");
            assert_eq!(methods.len(), 1, "{label}");
            let method = methods[0];
            assert_eq!(
                reads_on_path(graph, sampler, "positive"),
                (method, 0),
                "{label}: the sampler reads the reference prompt"
            );
            assert_eq!(
                graph[method]["inputs"]["reference_latents_method"], "index_timestep_zero",
                "{label}"
            );
            let encode = link_of(graph, method, "conditioning").unwrap().0;
            assert_eq!(
                class_of(graph, encode),
                "TextEncodeQwenImageEditPlus",
                "{label}"
            );
            assert_eq!(
                graph[encode]["inputs"]["prompt"], plain[plain_encode]["inputs"]["text"],
                "{label}"
            );
            assert_eq!(
                link_of(graph, encode, "clip"),
                link_of(plain, plain_encode, "clip"),
                "{label}: the prompt's own (LoRA'd) text encoder"
            );
            assert_eq!(
                link_of(graph, encode, "image1"),
                Some((loads[0], 0)),
                "{label}"
            );
            let decode = nodes_of_class(graph, "VAEDecode")[0];
            assert_eq!(
                link_of(graph, encode, "vae"),
                link_of(graph, decode, "vae"),
                "{label}"
            );
            // The zeroed negative zeroes the reference prompt, as the template's does.
            let zero = reads_on_path(graph, sampler, "negative").0;
            assert_eq!(class_of(graph, zero), "ConditioningZeroOut", "{label}");
            assert_eq!(
                link_of(graph, zero, "conditioning"),
                Some((method, 0)),
                "{label}"
            );
            assert!(pins.is_empty(), "{label}: {pins:?}");
        }
    }
}

/// Check `graph` has one `LoraLoaderModelOnly` of `style`'s LoRA at `strength`, on the
/// model its `KSampler` read in `plain`; returns its id.
fn assert_style_lora<'a>(
    label: &str,
    graph: &'a Value,
    plain: &Value,
    style: StyleReference,
    strength: f64,
) -> &'a str {
    let lora = style_file(style, crate::control_models::LORAS_DIR);
    let loaders: Vec<&str> = nodes_of_class(graph, "LoraLoaderModelOnly")
        .into_iter()
        .filter(|id| graph[*id]["inputs"]["lora_name"] == lora.filename)
        .collect();
    assert_eq!(loaders.len(), 1, "{label}: want one {}", lora.filename);
    let loader = loaders[0];
    assert_eq!(
        graph[loader]["inputs"]["strength_model"], strength,
        "{label}"
    );
    let plain_sampler = nodes_of_class(plain, "KSampler")[0];
    assert_eq!(
        link_of(graph, loader, "model"),
        link_of(plain, plain_sampler, "model"),
        "{label}: the style LoRA goes on the model the sampler read"
    );
    loader
}

#[test]
fn every_shipped_blueprint_that_takes_a_style_reference_compiles_one() {
    let mut styled = 0;
    let mut seen = HashSet::new();
    for id in corpus_ids() {
        let manifest = load(&id);
        let styles = styles_of(&manifest);
        if styles.is_empty() {
            let err = compile(&manifest, &with_style(ui_values(&manifest), None)).unwrap_err();
            assert!(
                err.contains("style reference doesn't work with"),
                "{id}: {err}"
            );
            continue;
        }
        styled += 1;
        let plain = compile_ok(&id, &manifest, &ui_values(&manifest));
        // A request that picks none gets the arch's first.
        let picks = std::iter::once((None, styles[0])).chain(styles.iter().map(|s| (Some(*s), *s)));
        for (method, style) in picks {
            seen.insert(style);
            for strength in [None, Some(0.05), Some(1.5)] {
                let label = format!("{id} style {method:?} {strength:?}");
                let graph = compile_ok(
                    &label,
                    &manifest,
                    &with_style_method(ui_values(&manifest), strength, method),
                );
                assert_style(
                    &label,
                    &graph,
                    &plain,
                    style,
                    strength.unwrap_or(super::style_reference::STYLE_STRENGTH_DEFAULT),
                );
            }
        }
        // One another arch runs is refused.
        let other = if styles.contains(&StyleReference::IpAdapterSdxl) {
            StyleReference::FluxUso
        } else {
            StyleReference::IpAdapterSdxl
        };
        let err = compile(
            &manifest,
            &with_style_method(ui_values(&manifest), None, Some(other)),
        )
        .unwrap_err();
        assert!(err.contains("as a style reference"), "{id}: {err}");
    }
    // SD 1.5, SDXL, Pony, Illustrious, Flux.1 Dev and Schnell, Krea 2 Turbo and RAW.
    assert!(
        styled >= 8,
        "only {styled} Blueprints in the corpus take a style reference"
    );
    // Every way some Blueprint in the corpus runs.
    assert_eq!(seen.len(), 5, "{seen:?}");
}

#[test]
fn a_style_reference_works_with_a_controlnet_loras_a_vary_and_each_upscaler() {
    for id in corpus_ids() {
        let manifest = load(&id);
        for style in styles_of(&manifest).iter().copied() {
            check_style_with_the_rest(&id, &manifest, style);
        }
    }
}

/// Check `style` on `manifest` with a ControlNet (when its arch takes one), LoRAs, a Vary
/// and each upscaler, and with an inpaint.
fn check_style_with_the_rest(id: &str, manifest: &ManifestFile, style: StyleReference) {
    let steered = takes_controlnet(manifest);
    let with_style = |values, strength| with_style_method(values, strength, Some(style));
    {
        // What the sampler reads before the style goes on: the ControlNet, LoRAs and Vary.
        let base = |upscale: Option<Value>| {
            let mut values = ui_values(manifest);
            if steered {
                values = with_controlnet(values, ControlType::Pose, Some(0.9));
            }
            values = with_img2img(values, 0.5);
            if manifest.capabilities.loras {
                values = with_loras(values);
            }
            if let Some(upscale) = upscale {
                values.insert("upscale".into(), upscale);
            }
            values
        };
        for (name, upscale) in upscale_options() {
            let label = format!("{id} {style:?} + controlnet + img2img + {name}");
            let plain =
                without_restore_tail(&compile_ok(&label, manifest, &base(Some(upscale.clone()))));
            let graph = without_restore_tail(&compile_ok(
                &label,
                manifest,
                &with_style(base(Some(upscale)), Some(0.8)),
            ));
            assert_style(&label, &graph, &plain, style, 0.8);
            if manifest.capabilities.loras {
                assert_lora_chain(&label, &graph);
            }
            if steered {
                control_apply(&label, &graph);
            }
            // Ultimate SD Upscale refines tiles with the plain model and conditioning.
            for usdu in nodes_of_class(&graph, "UltimateSDUpscale") {
                let plain_usdu = nodes_of_class(&plain, "UltimateSDUpscale")[0];
                for input in ["model", "positive", "negative"] {
                    assert_eq!(
                        link_of(&graph, usdu, input),
                        link_of(&plain, plain_usdu, input),
                        "{label}: USDU {input}"
                    );
                }
            }
        }
        // An inpaint takes it too.
        for (name, mask, outpaint) in inpaint_cases() {
            let label = format!("{id} {style:?} + inpaint {name}");
            let plain = compile_ok(
                &label,
                manifest,
                &with_inpaint(ui_values(manifest), 1.0, mask, outpaint.clone()),
            );
            let values = with_style(with_inpaint(ui_values(manifest), 1.0, mask, outpaint), None);
            let graph = without_restore_tail(&compile_ok(&label, manifest, &values));
            assert_style(
                &label,
                &graph,
                &plain,
                style,
                super::style_reference::STYLE_STRENGTH_DEFAULT,
            );
        }
    }
}

#[test]
fn a_style_reference_must_be_staged_and_an_upscale_drops_it() {
    let manifest = load("sdxl-base");
    let mut values = ui_values(&manifest);
    values.insert(
        "styleReference".into(),
        json!({ "path": "C:/gallery/look.png" }),
    );
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("not loaded into ComfyUI"), "{err}");
    values.insert("styleReference".into(), Value::Null);
    compile_ok("cleared style", &manifest, &values);

    // A refine of an image made with a style reference refines it as it is.
    let mut values = with_style(ui_values(&manifest), Some(0.7));
    values.insert(
        "upscale".into(),
        json!({
            "modelId": "realesrgan-x2plus", "filename": "RealESRGAN_x2plus.pth", "scale": 2,
            "usdu": true, "sourceImage": "oga_upscale_in.png"
        }),
    );
    let graph = compile_upscale(Some(&manifest), &values).unwrap();
    assert_valid_graph("upscale with style", &graph);
    for class in ["IPAdapterAdvanced", "CLIPVisionLoader", "StyleModelApply"] {
        assert!(nodes_of_class(&graph, class).is_empty(), "{class}");
    }
    // Krea 2's and USO's too.
    for (id, method) in [
        ("krea2-turbo", StyleReference::Krea2StyleLora),
        ("flux-dev", StyleReference::FluxUso),
    ] {
        let manifest = load(id);
        let mut values = with_style_method(ui_values(&manifest), Some(0.7), Some(method));
        values.insert(
            "upscale".into(),
            json!({
                "modelId": "realesrgan-x2plus", "filename": "RealESRGAN_x2plus.pth", "scale": 2,
                "usdu": true, "sourceImage": "oga_upscale_in.png"
            }),
        );
        let graph = compile_upscale(Some(&manifest), &values).unwrap();
        assert_valid_graph(&format!("{id} upscale with style"), &graph);
        for class in [
            "USOStyleReference",
            "TextEncodeQwenImageEditPlus",
            "FluxKontextMultiReferenceLatentMethod",
            "LoraLoaderModelOnly",
        ] {
            assert!(nodes_of_class(&graph, class).is_empty(), "{id}: {class}");
        }
    }
}

#[test]
fn a_controlnet_is_refused_where_it_has_no_code_path_or_is_not_staged() {
    let mut refused = 0;
    for id in varying_ids() {
        let manifest = load(&id);
        if takes_controlnet(&manifest) {
            continue;
        }
        refused += 1;
        let values = with_controlnet(ui_values(&manifest), ControlType::Canny, None);
        let err = compile(&manifest, &values).unwrap_err();
        assert!(err.contains("ControlNet doesn't work with"), "{id}: {err}");
    }
    assert!(
        refused > 0,
        "every shipped arch takes a ControlNet: drop this half"
    );

    let manifest = load("sdxl-base");
    let mut values = ui_values(&manifest);
    // The Studio's request, not yet staged by the run.
    values.insert(
        "controlnet".into(),
        json!({ "path": "C:/gallery/map.png", "controlType": "depth", "model": CONTROL_MODEL }),
    );
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("not loaded into ComfyUI"), "{err}");
    values.insert(
        "controlnet".into(),
        json!({ "path": "a.png", "controlType": "depth", "model": CONTROL_MODEL, "strength": 9 }),
    );
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("ControlNet strength must be between"), "{err}");
    // A cleared control image (null) is none.
    values.insert("controlnet".into(), Value::Null);
    compile_ok("cleared controlnet", &manifest, &values);
}

#[test]
fn a_missing_model_role_is_an_error_on_every_arch() {
    for id in corpus_ids() {
        let roles: Vec<String> = load(&id).models.iter().map(|m| m.role.clone()).collect();
        let checkpoint_arch = matches!(
            RecipeArch::parse(&load(&id).arch),
            Some(RecipeArch::Sdxl | RecipeArch::Sd15 | RecipeArch::Pony | RecipeArch::Illustrious)
        );
        for role in roles {
            // Dropping the entry and blanking its role must both fail: no folder guessing.
            for blank_only in [false, true] {
                let mut manifest = load(&id);
                if blank_only {
                    manifest
                        .models
                        .iter_mut()
                        .filter(|m| m.role == role)
                        .for_each(|m| m.role.clear());
                } else {
                    manifest.models.retain(|m| m.role != role);
                }
                let result = compile(&manifest, &ui_values(&manifest));
                if checkpoint_arch && role == "vae" {
                    // A separate VAE is optional: the checkpoint's own VAE decodes.
                    let graph = result.unwrap_or_else(|e| panic!("{id} without vae: {e}"));
                    assert_valid_graph(&id, &graph);
                    let decode = nodes_of_class(&graph, "VAEDecode")[0];
                    assert_eq!(link_of(&graph, decode, "vae"), Some(("1", 2)), "{id}");
                    continue;
                }
                let err = result.expect_err(&format!("{id} without role '{role}' compiled"));
                assert!(
                    err.contains("missing model with role") && err.contains(&format!("'{role}'")),
                    "{id} without '{role}': {err}"
                );
            }
        }
    }
}

#[test]
fn one_text_encoder_is_never_wired_into_every_slot() {
    // SD 3.5 with clip_g's role misspelled: the old folder fallback picked the first
    // `text_encoders` file (clip_l) for every TripleCLIP slot.
    let mut manifest = load("mine-sd35-large");
    for m in manifest.models.iter_mut().filter(|m| m.role == "clip_g") {
        m.role = "clipg".into();
    }
    let err = compile(&manifest, &ui_values(&manifest)).unwrap_err();
    assert!(err.contains("'clip_g'"), "{err}");
}

#[test]
fn rejects_unsupported_flows_and_arches() {
    let cases = [
        (
            "flowType",
            json!("outpaint"),
            "unsupported flowType 'outpaint'",
        ),
        // An img2img, inpaint or edit Blueprint with nothing to start from.
        ("flowType", json!("img2img"), "starts from an image"),
        ("flowType", json!("inpaint"), "starts from an image"),
        (
            "flowType",
            json!("edit"),
            "edits a picture. Pick one to edit first",
        ),
        ("arch", json!(""), "blueprint missing arch"),
        ("arch", json!("dalle"), "unsupported arch 'dalle'"),
    ];
    for (field, value, want) in cases {
        let mut raw: Value = serde_json::from_str(
            &fs::read_to_string(blueprints_root().join("sdxl-base/manifest.json")).unwrap(),
        )
        .unwrap();
        raw[field] = value;
        let manifest: ManifestFile = serde_json::from_value(raw).unwrap();
        let err = compile(&manifest, &default_values(&manifest)).unwrap_err();
        assert!(err.contains(want), "{field}: {err}");
    }
}

/// `values` with an edit the run has staged: edit `START_IMAGE` (of `START_SIZE`) as the
/// prompt says.
fn with_edit(mut values: HashMap<String, Value>) -> HashMap<String, Value> {
    values.insert(
        "img2img".into(),
        json!({
            "path": "C:/gallery/start.png",
            "edit": true,
            "image": START_IMAGE,
            "imageSize": { "width": START_SIZE.0, "height": START_SIZE.1 }
        }),
    );
    values
}

#[test]
fn a_flux2_edit_compiles_to_the_official_template_graph() {
    // Comfy-Org/workflow_templates `templates/image_flux2.json` (e0f5574): LoadImage ->
    // ImageScaleToTotalPixels (lanczos, 1 megapixel, resolution steps 1) -> VAEEncode ->
    // ReferenceLatent on FluxGuidance's conditioning -> BasicGuider, and GetImageSize of the
    // scaled picture sizes EmptyFlux2LatentImage and Flux2Scheduler. Everything else is the
    // text-to-image graph: a new image sampled from noise, not a partial denoise.
    let manifest = load("flux2-dev");
    let txt2img = compile_ok("flux2-dev", &manifest, &ui_values(&manifest));
    let graph = compile_ok(
        "flux2-dev edit",
        &manifest,
        &with_edit(ui_values(&manifest)),
    );

    let mut want = txt2img.clone();
    want["600"] = json!({ "class_type": "LoadImage", "inputs": { "image": START_IMAGE } });
    want["601"] = json!({
        "class_type": "ImageScaleToTotalPixels",
        "inputs": {
            "upscale_method": "lanczos",
            "megapixels": 1.0,
            "resolution_steps": 1,
            "image": ["600", 0]
        }
    });
    want["602"] = json!({ "class_type": "GetImageSize", "inputs": { "image": ["601", 0] } });
    want["603"] = json!({
        "class_type": "VAEEncode",
        "inputs": { "pixels": ["601", 0], "vae": ["3", 0] }
    });
    want["604"] = json!({
        "class_type": "ReferenceLatent",
        "inputs": { "conditioning": ["5", 0], "latent": ["603", 0] }
    });
    want["8"]["inputs"]["conditioning"] = json!(["604", 0]);
    for sized in ["6", "10"] {
        want[sized]["inputs"]["width"] = json!(["602", 0]);
        want[sized]["inputs"]["height"] = json!(["602", 1]);
    }
    assert_eq!(graph, want);

    // The template's sampling: the shipped Blueprint already matches it.
    assert_eq!(class_of(&graph, "5"), "FluxGuidance");
    assert_eq!(graph["5"]["inputs"]["guidance"].as_f64(), Some(4.0));
    assert_eq!(class_of(&graph, "8"), "BasicGuider");
    assert_eq!(graph["9"]["inputs"]["sampler_name"], "euler");
    assert_eq!(graph["10"]["inputs"]["steps"].as_i64(), Some(20));
    assert_eq!(link_of(&graph, "11", "latent_image"), Some(("6", 0)));
    assert_eq!(class_of(&graph, "6"), "EmptyFlux2LatentImage");
    for class in ["ImageScale", "SplitSigmasDenoise", "SetLatentNoiseMask"] {
        assert!(nodes_of_class(&graph, class).is_empty(), "{class}");
    }
}

#[test]
fn a_flux2_edit_works_with_loras_and_each_upscaler() {
    let manifest = load("flux2-dev");
    for (name, upscale) in upscale_options() {
        let label = format!("flux2-dev edit + {name}");
        let mut values = with_loras(with_edit(ui_values(&manifest)));
        values.insert("upscale".into(), upscale);
        let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
        let tip = assert_lora_chain(&label, &graph);

        // The sampler's guider reads the picture, with the LoRA'd model.
        let (guider, _) = link_of(&graph, "11", "guider").expect("sampler guider");
        let (reference, _) = link_of(&graph, guider, "conditioning").expect("conditioning");
        assert_eq!(class_of(&graph, reference), "ReferenceLatent", "{label}");
        assert_eq!(link_of(&graph, reference, "conditioning"), Some(("5", 0)));
        assert_eq!(link_of(&graph, guider, "model"), Some((tip.as_str(), 0)));
        assert_eq!(
            nodes_of_class(&graph, "ReferenceLatent").len(),
            1,
            "{label}"
        );

        // Ultimate SD Upscale refines each tile with the plain conditioning, never steered
        // toward the whole picture; its own schedule keeps the tile size.
        for usdu in nodes_of_class(&graph, "UltimateSDUpscaleGuider") {
            let (tiles, _) = link_of(&graph, usdu, "guider").expect("usdu guider");
            assert_ne!(tiles, guider, "{label}");
            assert_eq!(link_of(&graph, tiles, "conditioning"), Some(("5", 0)));
            assert_eq!(link_of(&graph, tiles, "model"), Some((tip.as_str(), 0)));
            let (split, _) = link_of(&graph, usdu, "sigmas").expect("usdu sigmas");
            let (scheduler, _) = link_of(&graph, split, "sigmas").expect("tile schedule");
            assert!(graph[scheduler]["inputs"]["width"].is_number(), "{label}");
        }
    }
}

#[test]
fn flux2_klein_samples_like_the_official_distilled_template() {
    // Comfy-Org/workflow_templates `templates/image_flux2_klein_text_to_image.json`, the
    // "FLUX.2 Klein 4B Distilled" subgraph: CLIPLoader qwen_3_4b type flux2, the prompt
    // and its ConditioningZeroOut into CFGGuider 1, KSamplerSelect euler, Flux2Scheduler 4
    // steps at 1024 x 1024, EmptyFlux2LatentImage. No FluxGuidance: klein has no guidance
    // input, so the Studio shows neither Guidance nor CFG.
    let manifest = load("flux2-klein-4b");
    let controls: Vec<String> = synthetic_controls(&manifest)
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert!(!controls.contains(&"guidance".to_string()), "{controls:?}");
    assert!(!controls.contains(&"cfg".to_string()), "{controls:?}");
    assert!(
        !manifest.capabilities.loras,
        "Flux.2 Dev LoRAs don't fit klein"
    );

    let graph = compile_ok("flux2-klein-4b", &manifest, &ui_values(&manifest));
    assert!(nodes_of_class(&graph, "FluxGuidance").is_empty());
    assert!(nodes_of_class(&graph, "BasicGuider").is_empty());
    assert_eq!(graph["2"]["inputs"]["clip_name"], "qwen_3_4b.safetensors");
    assert_eq!(graph["2"]["inputs"]["type"], "flux2");
    let guider = nodes_of_class(&graph, "CFGGuider");
    assert_eq!(guider, ["8"]);
    assert_eq!(graph["8"]["inputs"]["cfg"].as_f64(), Some(1.0));
    assert_eq!(link_of(&graph, "8", "model"), Some(("1", 0)));
    assert_eq!(link_of(&graph, "8", "positive"), Some(("4", 0)));
    assert_eq!(graph["4"]["inputs"]["text"], PROMPT);
    let (negative, _) = link_of(&graph, "8", "negative").unwrap();
    assert_eq!(class_of(&graph, negative), "ConditioningZeroOut");
    assert_eq!(link_of(&graph, negative, "conditioning"), Some(("4", 0)));
    assert_eq!(link_of(&graph, "11", "guider"), Some(("8", 0)));
    assert_eq!(graph["9"]["inputs"]["sampler_name"], "euler");
    assert_eq!(class_of(&graph, "10"), "Flux2Scheduler");
    assert_eq!(graph["10"]["inputs"]["steps"].as_i64(), Some(4));
    assert_eq!(class_of(&graph, "6"), "EmptyFlux2LatentImage");
    for sized in ["6", "10"] {
        assert_eq!(graph[sized]["inputs"]["width"].as_i64(), Some(1024));
        assert_eq!(graph[sized]["inputs"]["height"].as_i64(), Some(1024));
    }
}

#[test]
fn a_flux2_klein_edit_compiles_to_the_official_template_graph() {
    // `templates/image_flux2_klein_image_edit_4b_distilled.json`: the picture scaled to a
    // megapixel, VAE-encoded and added with ReferenceLatent to the prompt the CFGGuider
    // (CFG 1) reads, GetImageSize of it sizing the latent and the schedule. It is the
    // Flux.2 edit branch: only the guider differs from Flux.2 Dev's.
    let manifest = load("flux2-klein-4b");
    let txt2img = compile_ok("flux2-klein-4b", &manifest, &ui_values(&manifest));
    let graph = compile_ok(
        "flux2-klein-4b edit",
        &manifest,
        &with_edit(ui_values(&manifest)),
    );

    let mut want = txt2img.clone();
    want["600"] = json!({ "class_type": "LoadImage", "inputs": { "image": START_IMAGE } });
    want["601"] = json!({
        "class_type": "ImageScaleToTotalPixels",
        "inputs": {
            "upscale_method": "lanczos",
            "megapixels": 1.0,
            "resolution_steps": 1,
            "image": ["600", 0]
        }
    });
    want["602"] = json!({ "class_type": "GetImageSize", "inputs": { "image": ["601", 0] } });
    want["603"] = json!({
        "class_type": "VAEEncode",
        "inputs": { "pixels": ["601", 0], "vae": ["3", 0] }
    });
    want["604"] = json!({
        "class_type": "ReferenceLatent",
        "inputs": { "conditioning": ["4", 0], "latent": ["603", 0] }
    });
    want["8"]["inputs"]["positive"] = json!(["604", 0]);
    for sized in ["6", "10"] {
        want[sized]["inputs"]["width"] = json!(["602", 0]);
        want[sized]["inputs"]["height"] = json!(["602", 1]);
    }
    assert_eq!(graph, want);

    // CFG 1 never samples the negative, so it stays the plain zeroed prompt.
    assert_eq!(class_of(&graph, "8"), "CFGGuider");
    assert_eq!(graph["8"]["inputs"]["cfg"].as_f64(), Some(1.0));
    assert_eq!(link_of(&graph, "8", "negative"), Some(("5", 0)));
    assert_eq!(graph["10"]["inputs"]["steps"].as_i64(), Some(4));
    assert!(nodes_of_class(&graph, "FluxGuidance").is_empty());
}

#[test]
fn a_flux2_klein_edit_works_with_each_upscaler() {
    let manifest = load("flux2-klein-4b");
    for (name, upscale) in upscale_options() {
        let label = format!("flux2-klein-4b edit + {name}");
        let mut values = with_edit(ui_values(&manifest));
        values.insert("upscale".into(), upscale);
        let graph = compile_ok(&label, &manifest, &values);

        let (guider, _) = link_of(&graph, "11", "guider").expect("sampler guider");
        assert_eq!(class_of(&graph, guider), "CFGGuider", "{label}");
        let (reference, _) = link_of(&graph, guider, "positive").expect("positive");
        assert_eq!(class_of(&graph, reference), "ReferenceLatent", "{label}");
        assert_eq!(link_of(&graph, reference, "conditioning"), Some(("4", 0)));
        assert_eq!(link_of(&graph, guider, "negative"), Some(("5", 0)));

        // Ultimate SD Upscale refines each tile with the plain prompt.
        for usdu in nodes_of_class(&graph, "UltimateSDUpscaleGuider") {
            let (tiles, _) = link_of(&graph, usdu, "guider").expect("usdu guider");
            assert_ne!(tiles, guider, "{label}");
            assert_eq!(class_of(&graph, tiles), "CFGGuider", "{label}");
            assert_eq!(link_of(&graph, tiles, "positive"), Some(("4", 0)));
        }
    }
}

#[test]
fn flux2_klein_shares_z_images_text_encoder_and_ideogram_4s_vae() {
    // One file on disk each: installing klein next to Z-Image and Ideogram 4 downloads
    // only its own diffusion model.
    let klein = load("flux2-klein-4b");
    let file = |id: &str, role: &str| {
        let manifest = load(id);
        let model = manifest
            .models
            .iter()
            .find(|m| m.role == role)
            .unwrap_or_else(|| panic!("{id} has no {role}"));
        (
            model.path.clone(),
            model.filename.clone(),
            model.url.clone(),
            model.sha256.clone(),
        )
    };
    assert_eq!(
        file("flux2-klein-4b", "clip"),
        file("z-image-turbo", "text_encoder")
    );
    assert_eq!(file("flux2-klein-4b", "vae"), file("ideogram4", "vae"));
    // The standard encoder, not one of Z-Image's smaller alternatives.
    assert_eq!(file("flux2-klein-4b", "clip").1, "qwen_3_4b.safetensors");
    let unet = klein.models.iter().find(|m| m.role == "unet").unwrap();
    assert!(
        unet.url
            .starts_with("https://huggingface.co/black-forest-labs/FLUX.2-klein-4b-fp8/"),
        "{}",
        unet.url
    );
    // Apache-2.0 and not gated: no license to accept on Hugging Face.
    assert!(klein.models.iter().all(|m| m.acceptance.is_none()));
}

#[test]
fn flux3_samples_like_the_official_distilled_template() {
    // Comfy-Org/workflow_templates `templates/image_flux3_klein_distilled_t2i.json`, the
    // "Text to Image (FLUX 3 Image Klein SD)" subgraph: UNETLoader, CLIPLoader type flux3,
    // VAELoader, the prompt into KSampler 16 steps, CFG 1, euler / simple, from
    // EmptyFlux2LatentImage 1024 x 1024. Its prompt upsampler (TextGenerateV2) is left off:
    // the prompt goes in as written, and Prompt Tools does that job.
    let manifest = load("flux3-image-klein");
    let graph = compile_ok("flux3-image-klein", &manifest, &ui_values(&manifest));
    assert_eq!(class_of(&graph, "1"), "UNETLoader");
    assert_eq!(
        graph["1"]["inputs"]["unet_name"],
        "flux3-image-klein-bf16.safetensors"
    );
    assert_eq!(graph["1"]["inputs"]["weight_dtype"], "default");
    assert_eq!(class_of(&graph, "2"), "CLIPLoader");
    assert_eq!(
        graph["2"]["inputs"]["clip_name"],
        "qwen3vl_4b_flux3_bf16.safetensors"
    );
    assert_eq!(graph["2"]["inputs"]["type"], "flux3");
    assert_eq!(graph["3"]["inputs"]["vae_name"], "flux3-vae.safetensors");
    assert_eq!(graph["4"]["inputs"]["text"], PROMPT);
    assert_eq!(class_of(&graph, "6"), "EmptyFlux2LatentImage");
    assert_eq!(graph["6"]["inputs"]["width"].as_i64(), Some(1024));
    assert_eq!(graph["6"]["inputs"]["height"].as_i64(), Some(1024));
    let ks = nodes_of_class(&graph, "KSampler");
    assert_eq!(ks, ["7"]);
    let inputs = &graph["7"]["inputs"];
    assert_eq!(inputs["steps"].as_i64(), Some(16));
    assert_eq!(inputs["cfg"].as_f64(), Some(1.0));
    assert_eq!(inputs["sampler_name"], "euler");
    assert_eq!(inputs["scheduler"], "simple");
    assert_eq!(link_of(&graph, "7", "model"), Some(("1", 0)));
    assert_eq!(link_of(&graph, "7", "positive"), Some(("4", 0)));
    assert_eq!(link_of(&graph, "7", "latent_image"), Some(("6", 0)));
    // CFG 1 never samples the negative: the zeroed prompt, as on the other distilled models.
    assert_eq!(class_of(&graph, "5"), "ConditioningZeroOut");
    for class in [
        "TextGenerateV2",
        "FluxGuidance",
        "ModelSamplingFlux",
        "CFGGuider",
    ] {
        assert!(nodes_of_class(&graph, class).is_empty(), "{class}");
    }

    // A Base-style Blueprint (CFG 3.5, negative allowed) encodes the negative text.
    let mut base = load("flux3-image-klein");
    base.capabilities.negative = true;
    base.defaults.insert("cfg".into(), json!(3.5));
    base.defaults.insert("steps".into(), json!(50));
    let mut values = ui_values(&base);
    values.insert("negative".into(), json!(NEGATIVE));
    let graph = compile_ok("flux3 base", &base, &values);
    assert_eq!(class_of(&graph, "5"), "CLIPTextEncode");
    assert_eq!(graph["5"]["inputs"]["text"], NEGATIVE);
    assert_eq!(graph["7"]["inputs"]["cfg"].as_f64(), Some(3.5));
}

#[test]
fn a_flux3_edit_compiles_to_the_official_template_graph() {
    // `templates/image_flux3_klein_distilled_image_edit.json`: LoadImage ->
    // ReferenceMultiLatent ("resize", 1 megapixel, the VAE) on the prompt and its zeroed
    // copy -> KSampler (16 steps, CFG 1, euler / simple), which starts from the node's
    // `empty_latent` (the picture's latent times zero): the template's EmptyFlux2LatentImage
    // is wired to nothing, so ours is dropped.
    let manifest = load("flux3-image-klein");
    let txt2img = compile_ok("flux3-image-klein", &manifest, &ui_values(&manifest));
    let graph = compile_ok(
        "flux3-image-klein edit",
        &manifest,
        &with_edit(ui_values(&manifest)),
    );

    let mut want = txt2img.clone();
    want.as_object_mut().unwrap().remove("6");
    want["600"] = json!({ "class_type": "LoadImage", "inputs": { "image": START_IMAGE } });
    want["601"] = json!({
        "class_type": "ReferenceMultiLatent",
        "inputs": {
            "positive": ["4", 0],
            "negative": ["5", 0],
            "vae": ["3", 0],
            "resolution": "resize",
            "resolution.megapixels": 1.0,
            "images.image0": ["600", 0]
        }
    });
    want["7"]["inputs"]["positive"] = json!(["601", 0]);
    want["7"]["inputs"]["negative"] = json!(["601", 1]);
    want["7"]["inputs"]["latent_image"] = json!(["601", 2]);
    assert_eq!(graph, want);
    assert_eq!(graph["7"]["inputs"]["steps"].as_i64(), Some(16));
    assert_eq!(graph["7"]["inputs"]["cfg"].as_f64(), Some(1.0));
    assert_eq!(class_of(&graph, "5"), "ConditioningZeroOut");

    // The finished image is the 800 x 600 picture scaled to a megapixel (1182 x 887), on the
    // 16-pixel grid.
    assert_eq!(
        super::edit_output_size(&manifest, &with_edit(ui_values(&manifest))),
        Some((1168, 880))
    );
}

#[test]
fn a_flux3_edit_works_with_loras_and_each_upscaler() {
    let manifest = load("flux3-image-klein");
    for (name, upscale) in upscale_options() {
        let label = format!("flux3-image-klein edit + {name}");
        let mut values = with_loras(with_edit(ui_values(&manifest)));
        values.insert("upscale".into(), upscale);
        let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
        let tip = assert_lora_chain(&label, &graph);

        // The sampler reads the picture, with the LoRA'd model and CLIP.
        let (reference, _) = link_of(&graph, "7", "positive").expect("positive");
        assert_eq!(
            class_of(&graph, reference),
            "ReferenceMultiLatent",
            "{label}"
        );
        assert_eq!(link_of(&graph, "7", "negative"), Some((reference, 1)));
        assert_eq!(link_of(&graph, "7", "latent_image"), Some((reference, 2)));
        assert_eq!(link_of(&graph, reference, "positive"), Some(("4", 0)));
        assert_eq!(link_of(&graph, "7", "model"), Some((tip.as_str(), 0)));
        assert_eq!(link_of(&graph, "4", "clip"), Some((tip.as_str(), 1)));
        assert!(nodes_of_class(&graph, "EmptyFlux2LatentImage").is_empty());

        // Ultimate SD Upscale refines each tile with the plain prompt, never steered toward
        // the whole picture.
        for usdu in nodes_of_class(&graph, "UltimateSDUpscale") {
            assert_eq!(link_of(&graph, usdu, "positive"), Some(("4", 0)), "{label}");
            assert_eq!(link_of(&graph, usdu, "negative"), Some(("5", 0)), "{label}");
        }
    }
}

/// `values` with two layout boxes: a car low on the left, then a dog on the right.
fn with_layout(mut values: HashMap<String, Value>) -> HashMap<String, Value> {
    values.insert(
        "layout".into(),
        json!({ "boxes": [
            { "x": 0.0, "y": 0.5, "width": 0.5, "height": 0.25, "label": "a red car" },
            { "x": 0.75, "y": 0.25, "width": 0.25, "height": 0.5, "label": " a dog " }
        ] }),
    );
    values
}

/// The `CreateBoundingBoxes` node [`with_layout`]'s boxes make on a `width` x `height`
/// canvas: pixel boxes, each label its description, as the template's canvas stores them.
fn layout_boxes_node(width: i64, height: i64) -> Value {
    json!({
        "class_type": "CreateBoundingBoxes",
        "inputs": {
            "width": width,
            "height": height,
            "editor_state": { "__value__": [
                {
                    "x": 0, "y": height / 2, "width": width / 2, "height": height / 4,
                    "metadata": { "type": "obj", "text": "", "desc": "a red car", "palette": [] }
                },
                {
                    "x": width * 3 / 4, "y": height / 4, "width": width / 4, "height": height / 2,
                    "metadata": { "type": "obj", "text": "", "desc": "a dog", "palette": [] }
                }
            ] },
            "last_incoming": { "__value__": [] }
        }
    })
}

#[test]
fn a_flux3_layout_compiles_to_the_official_template_wiring() {
    // `templates/image_flux3_klein_distilled_t2i.json` (and `_image_edit.json`):
    // CreateBoundingBoxes (the canvas at the image's size, its boxes in `editor_state`) ->
    // `elements` (output 2) -> Flux3LayoutPrompt `element`, the prompt in its `prompt`, and
    // its STRING into the prompt's CLIPTextEncode `text`; the zeroed negative zeroes that
    // encode.
    let manifest = load("flux3-image-klein");
    let txt2img = compile_ok("flux3-image-klein", &manifest, &ui_values(&manifest));
    let graph = compile_ok(
        "flux3-image-klein layout",
        &manifest,
        &with_layout(ui_values(&manifest)),
    );

    let mut want = txt2img.clone();
    let obj = want.as_object_mut().unwrap();
    obj.remove("4");
    obj.remove("5");
    want["700"] = layout_boxes_node(1024, 1024);
    want["701"] = json!({
        "class_type": "Flux3LayoutPrompt",
        "inputs": { "prompt": PROMPT, "element": ["700", 2] }
    });
    want["702"] = json!({
        "class_type": "CLIPTextEncode",
        "inputs": { "text": ["701", 0], "clip": ["2", 0] }
    });
    want["703"] = json!({
        "class_type": "ConditioningZeroOut",
        "inputs": { "conditioning": ["702", 0] }
    });
    want["7"]["inputs"]["positive"] = json!(["702", 0]);
    want["7"]["inputs"]["negative"] = json!(["703", 0]);
    assert_eq!(graph, want);

    // The canvas is the image's size: a 1344 x 768 job draws its boxes on 1344 x 768.
    let mut values = with_layout(ui_values(&manifest));
    values.insert("width".into(), json!(1344));
    values.insert("height".into(), json!(768));
    let graph = compile_ok("flux3 layout 1344x768", &manifest, &values);
    assert_eq!(graph["700"], layout_boxes_node(1344, 768));

    // No boxes, or a cleared layout, is the plain graph.
    for cleared in [json!(null), json!({ "boxes": [] })] {
        let mut values = ui_values(&manifest);
        values.insert("layout".into(), cleared);
        assert_eq!(compile_ok("flux3 no layout", &manifest, &values), txt2img);
    }

    // A Base-style Blueprint (CFG 3.5) keeps its encoded negative.
    let mut base = load("flux3-image-klein");
    base.capabilities.negative = true;
    base.defaults.insert("cfg".into(), json!(3.5));
    let mut values = with_layout(ui_values(&base));
    values.insert("negative".into(), json!(NEGATIVE));
    let graph = compile_ok("flux3 base layout", &base, &values);
    assert_eq!(link_of(&graph, "7", "positive"), Some(("702", 0)));
    assert_eq!(link_of(&graph, "7", "negative"), Some(("5", 0)));
    assert_eq!(graph["5"]["inputs"]["text"], NEGATIVE);
    assert!(nodes_of_class(&graph, "ConditioningZeroOut").is_empty());
}

#[test]
fn a_flux3_layout_edit_places_boxes_on_the_picture() {
    // The edit template draws its boxes over the picture (`background`, which only shows in
    // ComfyUI's canvas) at its size, and ReferenceMultiLatent reads the layout's encode.
    let manifest = load("flux3-image-klein");
    let values = with_layout(with_edit(ui_values(&manifest)));
    let graph = compile_ok("flux3 layout edit", &manifest, &values);
    // The finished image's size: the 800 x 600 picture at a megapixel.
    assert_eq!(graph["700"], layout_boxes_node(1168, 880));
    let (reference, _) = link_of(&graph, "7", "positive").expect("positive");
    assert_eq!(class_of(&graph, reference), "ReferenceMultiLatent");
    assert_eq!(link_of(&graph, reference, "positive"), Some(("702", 0)));
    assert_eq!(link_of(&graph, reference, "negative"), Some(("703", 0)));
    assert_eq!(link_of(&graph, "703", "conditioning"), Some(("702", 0)));
    assert_eq!(link_of(&graph, "702", "text"), Some(("701", 0)));
}

#[test]
fn a_flux3_layout_inpaint_samples_the_whole_picture() {
    // The boxes are drawn on the whole picture, so an inpaint never samples just the part
    // around its mask: FLUX 3 would place them in that crop instead.
    let dot = PixelBox {
        x: 400,
        y: 300,
        width: 10,
        height: 10,
    };
    assert!(expected_plan(Some(dot), None, false).crops());
    let manifest = load("flux3-image-klein");
    let values = with_painted_inpaint(ui_values(&manifest), 1.0, Some(dot), None);
    let plain = compile_ok("flux3 inpaint", &manifest, &values);
    assert_eq!(nodes_of_class(&plain, "ImageCrop").len(), 1);

    let graph = compile_ok("flux3 layout inpaint", &manifest, &with_layout(values));
    for class in ["ImageCrop", "CropMask"] {
        assert!(nodes_of_class(&graph, class).is_empty(), "{class}");
    }
    // The layout's encode still reaches the sampler, through the inpaint's conditioning.
    let (inpaint, _) = link_of(&graph, "7", "positive").expect("positive");
    assert_eq!(class_of(&graph, inpaint), "InpaintModelConditioning");
    let (encode, _) = link_of(&graph, inpaint, "positive").expect("positive");
    let (layout, _) = link_of(&graph, encode, "text").expect("text");
    assert_eq!(class_of(&graph, layout), "Flux3LayoutPrompt");
}

#[test]
fn a_flux3_layout_works_with_loras_and_each_upscaler() {
    let manifest = load("flux3-image-klein");
    for (name, upscale) in upscale_options() {
        let label = format!("flux3-image-klein layout + {name}");
        let mut values = with_loras(with_layout(ui_values(&manifest)));
        values.insert("upscale".into(), upscale);
        let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
        let tip = assert_lora_chain(&label, &graph);

        // The layout's encode reads the LoRA'd CLIP.
        let (encode, _) = link_of(&graph, "7", "positive").expect("positive");
        assert_eq!(class_of(&graph, encode), "CLIPTextEncode", "{label}");
        assert_eq!(link_of(&graph, encode, "clip"), Some((tip.as_str(), 1)));
        let (layout, _) = link_of(&graph, encode, "text").expect("text");
        assert_eq!(class_of(&graph, layout), "Flux3LayoutPrompt", "{label}");
        assert_eq!(graph[layout]["inputs"]["prompt"], PROMPT);

        // Ultimate SD Upscale refines each tile with the plain prompt: the boxes place
        // things in the whole picture, not in a tile.
        for usdu in nodes_of_class(&graph, "UltimateSDUpscale") {
            assert_eq!(link_of(&graph, usdu, "positive"), Some(("4", 0)), "{label}");
            assert_eq!(link_of(&graph, usdu, "negative"), Some(("5", 0)), "{label}");
            assert_eq!(link_of(&graph, "5", "conditioning"), Some(("4", 0)));
            assert_eq!(link_of(&graph, "4", "clip"), Some((tip.as_str(), 1)));
        }
    }
}

#[test]
fn a_layout_needs_an_arch_that_reads_one_and_an_upscale_drops_it() {
    // Only FLUX 3 reads a layout: anywhere else the job is refused when it is queued.
    for id in corpus_ids() {
        let manifest = load(&id);
        let values = with_layout(ui_values(&manifest));
        let arch = RecipeArch::parse(&manifest.arch).expect("arch");
        if arch_profile(arch).layout.is_some() {
            compile_ok(&id, &manifest, &values);
            continue;
        }
        let err = super::check_flow(&manifest, &values).unwrap_err();
        assert!(err.contains("Layout boxes don't work"), "{id}: {err}");
        assert_eq!(compile(&manifest, &values).unwrap_err(), err, "{id}");
    }

    // A broken layout is refused too.
    let manifest = load("flux3-image-klein");
    let mut values = ui_values(&manifest);
    values.insert(
        "layout".into(),
        json!({ "boxes": [{ "x": 0.9, "y": 0.0, "width": 0.5, "height": 0.5, "label": "car" }] }),
    );
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("past the edge"), "{err}");

    // A refine of an image made with a layout refines it as it is.
    let mut values = with_layout(ui_values(&manifest));
    values.insert(
        "upscale".into(),
        json!({
            "modelId": "realesrgan-x2plus", "filename": "RealESRGAN_x2plus.pth", "scale": 2,
            "usdu": true, "sourceImage": "oga_upscale_in.png"
        }),
    );
    let graph = compile_upscale(Some(&manifest), &values).unwrap();
    assert_valid_graph("upscale with layout", &graph);
    for class in ["CreateBoundingBoxes", "Flux3LayoutPrompt"] {
        assert!(nodes_of_class(&graph, class).is_empty(), "{class}");
    }
}

#[test]
fn qwen_image_edit_2511_is_comfy_orgs_fp8mixed_with_qwen_images_encoder_and_vae() {
    // T17: the one new file is Comfy-Org's fp8mixed model (20.53 GB), the one the official
    // template loads. Its text encoder and VAE are Qwen Image 2512's own files, byte for
    // byte, so with Qwen Image installed it downloads only its model.
    let manifest = load("qwen-image-edit-2511");
    assert_eq!(manifest.arch, "qwen-image");
    assert_eq!(manifest.flow_type, "edit");
    assert_eq!(manifest.minimum_vram_gb, Some(16));
    assert_eq!(
        manifest.license.as_ref().map(|l| l.name.as_str()),
        Some("Apache-2.0")
    );
    let unet = manifest.models.iter().find(|m| m.role == "unet").unwrap();
    assert_eq!(unet.filename, "qwen_image_edit_2511_fp8mixed.safetensors");
    assert_eq!(unet.path, "diffusion_models");
    assert!(
        unet.url
            .starts_with("https://huggingface.co/Comfy-Org/Qwen-Image-Edit/resolve/")
            && unet.url.ends_with(
                "/split_files/diffusion_models/qwen_image_edit_2511_fp8mixed.safetensors"
            ),
        "{}",
        unet.url
    );
    assert!(unet
        .sha256
        .as_deref()
        .unwrap_or_default()
        .starts_with("c9fdc158"));
    let full = load("qwen-image");
    for role in ["text_encoder", "vae"] {
        let mine = manifest.models.iter().find(|m| m.role == role).unwrap();
        let theirs = full.models.iter().find(|m| m.role == role).unwrap();
        assert_eq!(
            (&mine.path, &mine.filename, &mine.url, &mine.sha256),
            (&theirs.path, &theirs.filename, &theirs.url, &theirs.sha256),
            "{role}"
        );
    }
    assert_eq!(manifest.models.len(), 3);
}

#[test]
fn a_qwen_image_edit_compiles_to_the_official_template_graph() {
    // Comfy-Org/workflow_templates `templates/image_qwen_image_edit_2511.json` (e0f5574):
    // LoadImage -> FluxKontextImageScale; the prompt and the negative each through
    // TextEncodeQwenImageEditPlus (CLIP, VAE, the scaled picture as image1) ->
    // FluxKontextMultiReferenceLatentMethod "index_timestep_zero"; UNETLoader ->
    // ModelSamplingAuraFlow 3.1 -> CFGNorm 1 -> KSampler (40 steps, CFG 4, euler / simple,
    // denoise 1) from the scaled picture's VAEEncode. The rest is the text-to-image graph,
    // whose plain encodes and empty latent nothing reads any more.
    let manifest = load("qwen-image-edit-2511");
    let mut plain_manifest = load("qwen-image-edit-2511");
    plain_manifest.flow_type = "txt2img".into();
    let plain = compile_ok(
        "qwen-image-edit-2511 as txt2img",
        &plain_manifest,
        &default_values(&manifest),
    );
    let graph = compile_ok("qwen-image-edit-2511", &manifest, &ui_values(&manifest));

    let mut want = plain.clone();
    for dropped in ["4", "5", "6"] {
        want.as_object_mut().unwrap().remove(dropped);
    }
    want["600"] = json!({ "class_type": "LoadImage", "inputs": { "image": START_IMAGE } });
    want["601"] = json!({
        "class_type": "FluxKontextImageScale",
        "inputs": { "image": ["600", 0] }
    });
    for (encode, method, text) in [("602", "603", PROMPT), ("604", "605", NEGATIVE)] {
        want[encode] = json!({
            "class_type": "TextEncodeQwenImageEditPlus",
            "inputs": {
                "clip": ["2", 0],
                "prompt": text,
                "vae": ["3", 0],
                "image1": ["601", 0]
            }
        });
        want[method] = json!({
            "class_type": "FluxKontextMultiReferenceLatentMethod",
            "inputs": {
                "conditioning": [encode, 0],
                "reference_latents_method": "index_timestep_zero"
            }
        });
    }
    want["606"] = json!({
        "class_type": "VAEEncode",
        "inputs": { "pixels": ["601", 0], "vae": ["3", 0] }
    });
    want["607"] = json!({
        "class_type": "CFGNorm",
        "inputs": { "model": ["7", 0], "strength": 1.0 }
    });
    want["8"]["inputs"]["model"] = json!(["607", 0]);
    want["8"]["inputs"]["positive"] = json!(["603", 0]);
    want["8"]["inputs"]["negative"] = json!(["605", 0]);
    want["8"]["inputs"]["latent_image"] = json!(["606", 0]);
    assert_eq!(graph, want);

    // The template's settings come from the Blueprint.
    assert_eq!(
        graph["1"]["inputs"]["unet_name"],
        "qwen_image_edit_2511_fp8mixed.safetensors"
    );
    assert_eq!(graph["2"]["inputs"]["type"], "qwen_image");
    assert_eq!(graph["7"]["inputs"]["shift"].as_f64(), Some(3.1));
    let sampler = &graph["8"]["inputs"];
    assert_eq!(sampler["steps"].as_i64(), Some(40));
    assert_eq!(sampler["cfg"].as_f64(), Some(4.0));
    assert_eq!(sampler["sampler_name"], "euler");
    assert_eq!(sampler["scheduler"], "simple");
    assert_eq!(sampler["denoise"].as_f64(), Some(1.0));

    // The finished image is the 800 x 600 picture at its nearest Kontext size.
    assert_eq!(
        super::edit_output_size(&manifest, &ui_values(&manifest)),
        Some((1184, 880))
    );
}

#[test]
fn a_qwen_image_edit_runs_the_lightning_lora_and_each_upscaler() {
    // The Lightning LoRA pack's settings: 4 steps at CFG 1. At CFG 1 the negative does
    // nothing, so it is the zeroed edit prompt (the picture's reference kept).
    let manifest = load("qwen-image-edit-2511");
    for (name, upscale) in upscale_options() {
        let label = format!("qwen-image-edit-2511 lightning + {name}");
        let mut values = with_loras(ui_values(&manifest));
        values.insert("steps".into(), json!(4));
        values.insert("cfg".into(), json!(1));
        values.insert("upscale".into(), upscale);
        let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
        let tip = assert_lora_chain(&label, &graph);

        let (method, _) = link_of(&graph, "8", "positive").expect("positive");
        assert_eq!(
            class_of(&graph, method),
            "FluxKontextMultiReferenceLatentMethod",
            "{label}"
        );
        let (encode, _) = link_of(&graph, method, "conditioning").unwrap();
        assert_eq!(class_of(&graph, encode), "TextEncodeQwenImageEditPlus");
        // The LoRA'd CLIP reads the picture, and the LoRA'd model samples it under CFGNorm.
        assert_eq!(link_of(&graph, encode, "clip"), Some((tip.as_str(), 1)));
        let (zero, _) = link_of(&graph, "8", "negative").expect("negative");
        assert_eq!(class_of(&graph, zero), "ConditioningZeroOut", "{label}");
        assert_eq!(link_of(&graph, zero, "conditioning"), Some((method, 0)));
        assert_eq!(
            nodes_of_class(&graph, "TextEncodeQwenImageEditPlus").len(),
            1,
            "{label}"
        );
        let (norm, _) = link_of(&graph, "8", "model").expect("model");
        assert_eq!(class_of(&graph, norm), "CFGNorm", "{label}");
        assert_eq!(link_of(&graph, norm, "model"), Some(("7", 0)));
        assert_eq!(link_of(&graph, "7", "model"), Some((tip.as_str(), 0)));
        let (latent, _) = link_of(&graph, "8", "latent_image").unwrap();
        assert_eq!(class_of(&graph, latent), "VAEEncode", "{label}");
        assert!(nodes_of_class(&graph, "EmptySD3LatentImage").is_empty());
        assert_eq!(graph["8"]["inputs"]["steps"].as_i64(), Some(4));
        assert_eq!(graph["8"]["inputs"]["cfg"].as_f64(), Some(1.0));

        // Ultimate SD Upscale refines each tile with the plain prompt and model, never
        // steered toward the whole picture.
        for usdu in nodes_of_class(&graph, "UltimateSDUpscale") {
            assert_eq!(link_of(&graph, usdu, "positive"), Some(("4", 0)), "{label}");
            assert_eq!(link_of(&graph, usdu, "negative"), Some(("5", 0)), "{label}");
            assert_eq!(link_of(&graph, usdu, "model"), Some(("7", 0)), "{label}");
        }
    }
}

#[test]
fn flux3_saves_its_vae_under_its_own_name_next_to_flux2s() {
    // FLUX 3's repo names its VAE `vae/flux2-vae.safetensors`, but its bytes are not the
    // Flux.2 VAE Flux.2 [klein] and Ideogram 4 save under that name. Saved there too, each
    // download would overwrite the other's file and break that Blueprint.
    let flux3 = load("flux3-image-klein");
    let vae = flux3.models.iter().find(|m| m.role == "vae").unwrap();
    assert!(
        vae.url.ends_with("/vae/flux2-vae.safetensors"),
        "{}",
        vae.url
    );
    assert_eq!(vae.filename, "flux3-vae.safetensors");
    assert!(vae.sha256.as_deref().unwrap().starts_with("868fe7b3"));
    let flux2_vae = load("flux2-klein-4b")
        .models
        .into_iter()
        .find(|m| m.role == "vae")
        .unwrap();
    assert_eq!(
        (flux2_vae.path.as_str(), flux2_vae.filename.as_str()),
        ("vae", "flux2-vae.safetensors")
    );
    assert_ne!(flux2_vae.sha256, vae.sha256);

    // No other shipped Blueprint saves a file under any of FLUX 3's names (its int8 text
    // encoder is the one exception it may share: Krea 2's int8 copy is the same bytes).
    let dest = |m: &ModelEntry| format!("{}/{}", m.path, m.filename);
    let flux3_files: Vec<(String, Option<String>)> = flux3
        .models
        .iter()
        .flat_map(ModelEntry::every_file)
        .map(|m| (dest(&m), m.sha256.clone()))
        .collect();
    assert!(flux3_files
        .iter()
        .any(|(d, _)| d == "text_encoders/qwen3vl_4b_flux3_bf16.safetensors"));
    for id in shipped_ids()
        .into_iter()
        .filter(|id| id != "flux3-image-klein")
    {
        for model in load(&id).models.iter().flat_map(ModelEntry::every_file) {
            for (file, sha) in &flux3_files {
                if *file == dest(&model) {
                    assert_eq!(&model.sha256, sha, "{id} saves other bytes as {file}");
                }
            }
        }
    }
    // A FLUX 3 Blueprint made in the Creator saves the same files under the same names.
    for slot in arch_profile(RecipeArch::Flux3).slots {
        let Some(url) = slot.default_url else {
            continue;
        };
        let model = flux3.models.iter().find(|m| m.role == slot.role).unwrap();
        assert_eq!(url, model.url, "{}", slot.role);
        assert_eq!(slot.default_filename, Some(model.filename.as_str()));
    }
    // Every file comes from Black Forest Labs' gated repo, approved at once once accepted.
    for model in flux3.models.iter().flat_map(ModelEntry::every_file) {
        let gate = model.acceptance.as_ref().expect("license to accept");
        assert_eq!(
            gate.check_repo,
            "black-forest-labs/flux-3-image-klein-comfy"
        );
    }
}

#[test]
fn flux3_offers_int8_and_nvfp4_to_nvidia_and_keeps_bf16_elsewhere() {
    // AMD, Intel, the CPU and older cards: bf16 model and encoder, which run everywhere.
    let any = picked_files("flux3-image-klein", FileNeeds::Any);
    assert_eq!(picked(&any, "unet").0, "flux3-image-klein-bf16.safetensors");
    assert_eq!(
        picked(&any, "text_encoder").0,
        "qwen3vl_4b_flux3_bf16.safetensors"
    );
    // RTX 20 to 40-series: the int8 model (5.8 GB) and encoder (4.9 GB), the official
    // template's files, about 11 GB with the VAE.
    let rtx20 = picked_files("flux3-image-klein", FileNeeds::NvidiaRtx20);
    let (file, sha) = picked(&rtx20, "unet");
    assert_eq!(file, "flux3-image-klein-int8-convrot.safetensors");
    assert!(sha.starts_with("847d8933"), "{sha}");
    let (file, sha) = picked(&rtx20, "text_encoder");
    assert_eq!(file, "qwen3vl_4b_int8_convrot.safetensors");
    assert!(sha.starts_with("32de113c"), "{sha}");
    // RTX 50: nvfp4 for the model; there is no fp4 encoder, so the int8 one.
    let rtx50 = picked_files("flux3-image-klein", FileNeeds::NvidiaRtx50);
    assert_eq!(
        picked(&rtx50, "unet").0,
        "flux3-image-klein-nvfp4.safetensors"
    );
    assert_eq!(
        picked(&rtx50, "text_encoder").0,
        "qwen3vl_4b_int8_convrot.safetensors"
    );
    for files in [&any, &rtx20, &rtx50] {
        assert_eq!(picked(files, "vae").0, "flux3-vae.safetensors");
    }
}

#[test]
fn moss_image_samples_like_the_official_template() {
    // Comfy-Org/workflow_templates `templates/image_moss_image_t2i.json`, the "Text to Image
    // (MOSS-Image)" subgraph: UNETLoader (the SFT model), CLIPLoader type moss_image,
    // VAELoader (flux2-vae_small), UNET -> SkipLayerGuidanceDiTSimple (single layer "22",
    // 0 to 0.5) -> KSampler 25 steps, CFG 2.5, er_sde / simple, from EmptyFlux2LatentImage
    // 1024 x 1024, with the template's negative. Its prompt rewriter (TextGenerateV2) and
    // layout nodes are left off: the prompt goes in as written.
    let manifest = load("moss-image");
    let negative = synthetic_controls(&manifest)
        .into_iter()
        .find(|c| c.id == "negative")
        .and_then(|c| c.default)
        .expect("MOSS-Image shows the negative box");
    assert_eq!(
        negative,
        json!("nsfw, worst quality, bad anatomy, watermark, jpeg artifact")
    );
    let mut values = ui_values(&manifest);
    values.insert("negative".into(), negative.clone());
    let graph = compile_ok("moss-image", &manifest, &values);
    assert_eq!(
        graph["1"]["inputs"]["unet_name"],
        "moss_image_sft_bf16.safetensors"
    );
    assert_eq!(class_of(&graph, "2"), "CLIPLoader");
    assert_eq!(graph["2"]["inputs"]["type"], "moss_image");
    assert_eq!(
        graph["2"]["inputs"]["clip_name"],
        "qwen3.5_9b_bf16.safetensors"
    );
    assert_eq!(
        graph["3"]["inputs"]["vae_name"],
        "flux2-vae_small.safetensors"
    );
    assert_eq!(class_of(&graph, "6"), "EmptyFlux2LatentImage");
    assert_eq!(graph["6"]["inputs"]["width"].as_i64(), Some(1024));
    let slg = nodes_of_class(&graph, "SkipLayerGuidanceDiTSimple");
    assert_eq!(slg, ["7"]);
    let inputs = &graph["7"]["inputs"];
    assert_eq!(inputs["double_layers"], "");
    assert_eq!(inputs["single_layers"], "22");
    assert_eq!(inputs["start_percent"].as_f64(), Some(0.0));
    assert_eq!(inputs["end_percent"].as_f64(), Some(0.5));
    assert_eq!(link_of(&graph, "7", "model"), Some(("1", 0)));
    assert_eq!(nodes_of_class(&graph, "KSampler"), ["8"]);
    let inputs = &graph["8"]["inputs"];
    assert_eq!(inputs["steps"].as_i64(), Some(25));
    assert_eq!(inputs["cfg"].as_f64(), Some(2.5));
    assert_eq!(inputs["sampler_name"], "er_sde");
    assert_eq!(inputs["scheduler"], "simple");
    assert_eq!(link_of(&graph, "8", "model"), Some(("7", 0)));
    assert_eq!(link_of(&graph, "8", "negative"), Some(("5", 0)));
    assert_eq!(class_of(&graph, "5"), "CLIPTextEncode");
    assert_eq!(graph["5"]["inputs"]["text"], negative);
    assert!(nodes_of_class(&graph, "TextGenerateV2").is_empty());

    // LoRAs patch the model the skip-layer node reads, so its negative pass keeps them.
    let graph = compile_ok("moss-image", &manifest, &with_loras(ui_values(&manifest)));
    let tip = assert_lora_chain("moss-image", &graph);
    assert_eq!(link_of(&graph, "7", "model"), Some((tip.as_str(), 0)));
    assert_eq!(link_of(&graph, "5", "clip"), Some((tip.as_str(), 1)));
}

#[test]
fn moss_image_reuses_the_prompt_tools_9b_encoder_on_nvidia() {
    // RTX 20-series and newer pick the int8 encoder: the very file (folder, name, link and
    // hash) the Prompt Tools 9B downloads, so with Prompt Tools installed there is no
    // second 9.75 GB download, and Uninstall keeps it while either still needs it.
    let prompt_tools = crate::prompt_tools::PromptToolsModelId::Qwen9B;
    let manifest = load("moss-image");
    let te = manifest
        .models
        .iter()
        .find(|m| m.role == "text_encoder")
        .unwrap();
    let int8 = te
        .alternatives
        .iter()
        .find(|a| a.filename == prompt_tools.clip_name())
        .expect("MOSS-Image offers the Prompt Tools 9B file");
    assert_eq!(
        std::path::Path::new(&te.path).join(&int8.filename),
        prompt_tools.rel_path()
    );
    assert_eq!(int8.url, prompt_tools.url());
    assert_eq!(int8.sha256.as_deref(), Some(prompt_tools.sha256()));
    let rtx20 = picked_files("moss-image", FileNeeds::NvidiaRtx20);
    assert_eq!(picked(&rtx20, "text_encoder").0, prompt_tools.clip_name());
    assert_eq!(
        picked(&rtx20, "unet").0,
        "moss_image_sft_int8_convrot.safetensors"
    );
    // AMD, Intel, the CPU and older cards: bf16, which runs everywhere.
    let any = picked_files("moss-image", FileNeeds::Any);
    assert_eq!(
        picked(&any, "text_encoder").0,
        "qwen3.5_9b_bf16.safetensors"
    );
    assert_eq!(picked(&any, "unet").0, "moss_image_sft_bf16.safetensors");
}

#[test]
fn ernie_image_base_and_turbo_follow_their_templates_and_share_the_flux2_vae() {
    // `templates/image_ernie_image.json` and `image_ernie_image_turbo.json`: UNETLoader,
    // CLIPLoader (ministral-3-3b, type flux2), the Flux.2 VAE, EmptyFlux2LatentImage and
    // KSampler euler / simple. Base: 20 steps, CFG 4, an empty negative encoded. Turbo: 8
    // steps, CFG 1, the prompt zeroed out as its negative. The prompt enhancers are left off.
    for (id, steps, cfg, unet) in [
        ("ernie-image", 20, 4.0, "ernie-image.safetensors"),
        ("ernie-image-turbo", 8, 1.0, "ernie-image-turbo.safetensors"),
    ] {
        let manifest = load(id);
        assert_eq!(manifest.minimum_vram_gb, Some(24), "{id}");
        let graph = compile_ok(id, &manifest, &ui_values(&manifest));
        assert_eq!(graph["1"]["inputs"]["unet_name"], unet, "{id}");
        assert_eq!(graph["2"]["inputs"]["type"], "flux2", "{id}");
        assert_eq!(
            graph["2"]["inputs"]["clip_name"], "ministral-3-3b.safetensors",
            "{id}"
        );
        assert_eq!(graph["3"]["inputs"]["vae_name"], "flux2-vae.safetensors");
        assert_eq!(class_of(&graph, "6"), "EmptyFlux2LatentImage", "{id}");
        assert_eq!(nodes_of_class(&graph, "KSampler"), ["7"], "{id}");
        assert_eq!(graph["7"]["inputs"]["steps"].as_i64(), Some(steps), "{id}");
        assert_eq!(graph["7"]["inputs"]["cfg"].as_f64(), Some(cfg), "{id}");
        assert_eq!(link_of(&graph, "7", "model"), Some(("1", 0)), "{id}");
        assert!(nodes_of_class(&graph, "TextGenerateV2").is_empty(), "{id}");
    }
    let base = load("ernie-image");
    let mut values = ui_values(&base);
    values.insert("negative".into(), json!(""));
    let graph = compile_ok("ernie-image", &base, &values);
    assert_eq!(class_of(&graph, "5"), "CLIPTextEncode");
    assert_eq!(graph["5"]["inputs"]["text"], "");
    let turbo = load("ernie-image-turbo");
    let graph = compile_ok("ernie-image-turbo", &turbo, &ui_values(&turbo));
    assert_eq!(class_of(&graph, "5"), "ConditioningZeroOut");

    // The same VAE file as Flux.2 [klein] and Ideogram 4 (link and hash), and one text
    // encoder for both ERNIE Blueprints: each downloads only its own model.
    let file = |id: &str, role: &str| {
        let manifest = load(id);
        let model = manifest.models.iter().find(|m| m.role == role).unwrap();
        (
            model.path.clone(),
            model.filename.clone(),
            model.url.clone(),
            model.sha256.clone(),
        )
    };
    for id in ["ernie-image", "ernie-image-turbo"] {
        assert_eq!(file(id, "vae"), file("flux2-klein-4b", "vae"), "{id}");
        assert_eq!(file(id, "vae"), file("ideogram4", "vae"), "{id}");
    }
    assert_eq!(
        file("ernie-image", "text_encoder"),
        file("ernie-image-turbo", "text_encoder")
    );
}

#[test]
fn ideogram46_samples_like_the_official_template() {
    // Comfy-Org/workflow_templates `templates/image_ideogram_4_6_text_to_image.json` with its
    // Magic Prompt switched off (the prompt sent as written): UNETLoader (int8 convrot,
    // default dtype), CLIPLoader (qwen3vl_8b int8 convrot, type ideogram4), the Flux.2 VAE,
    // the prompt into a BasicGuider (no CFG), EmptyFlux2LatentImage, Ideogram4Scheduler 12
    // steps, mu 1.25, std 2.25, alpha 0.25, KSamplerSelect euler, SamplerCustomAdvanced.
    let manifest = load("ideogram4-6");
    let graph = compile_ok("ideogram4-6", &manifest, &ui_values(&manifest));
    assert_eq!(class_of(&graph, "1"), "UNETLoader");
    assert_eq!(
        graph["1"]["inputs"]["unet_name"],
        "ideogram_4.6_int8_convrot.safetensors"
    );
    assert_eq!(graph["1"]["inputs"]["weight_dtype"], "default");
    assert_eq!(class_of(&graph, "2"), "CLIPLoader");
    assert_eq!(
        graph["2"]["inputs"]["clip_name"],
        "qwen3vl_8b_int8_convrot.safetensors"
    );
    assert_eq!(graph["2"]["inputs"]["type"], "ideogram4");
    assert_eq!(graph["3"]["inputs"]["vae_name"], "flux2-vae.safetensors");
    assert_eq!(graph["4"]["inputs"]["text"], PROMPT);
    assert_eq!(nodes_of_class(&graph, "BasicGuider"), ["5"]);
    assert_eq!(link_of(&graph, "5", "model"), Some(("1", 0)));
    assert_eq!(link_of(&graph, "5", "conditioning"), Some(("4", 0)));
    // The template's 2 megapixels, square.
    assert_eq!(class_of(&graph, "6"), "EmptyFlux2LatentImage");
    assert_eq!(graph["6"]["inputs"]["width"].as_i64(), Some(1440));
    assert_eq!(graph["6"]["inputs"]["height"].as_i64(), Some(1440));
    assert_eq!(graph["8"]["inputs"]["sampler_name"], "euler");
    let sched = &graph["9"]["inputs"];
    assert_eq!(class_of(&graph, "9"), "Ideogram4Scheduler");
    assert_eq!(sched["steps"].as_i64(), Some(12));
    assert_eq!(
        (sched["width"].as_i64(), sched["height"].as_i64()),
        (Some(1440), Some(1440))
    );
    assert_eq!(sched["mu"].as_f64(), Some(1.25));
    assert_eq!(sched["std"].as_f64(), Some(2.25));
    assert_eq!(sched["alpha"].as_f64(), Some(0.25));
    assert_eq!(nodes_of_class(&graph, "SamplerCustomAdvanced"), ["10"]);
    assert_eq!(link_of(&graph, "10", "guider"), Some(("5", 0)));
    assert_eq!(link_of(&graph, "10", "sigmas"), Some(("9", 0)));
    assert_eq!(link_of(&graph, "10", "latent_image"), Some(("6", 0)));
    // One model and no CFG, unlike Ideogram 4; no Magic Prompt.
    for class in [
        "CFGGuider",
        "DualModelGuider",
        "CFGOverride",
        "ConditioningZeroOut",
        "Ideogram46MagicPrompt",
        "KSampler",
    ] {
        assert!(nodes_of_class(&graph, class).is_empty(), "{class}");
    }
    assert_eq!(nodes_of_class(&graph, "UNETLoader"), ["1"]);
    // Neither a CFG nor a Scheduler control: nothing in the graph would read them.
    let controls = synthetic_controls(&manifest);
    for id in ["cfg", "guidance", "scheduler", "negative"] {
        assert!(controls.iter().all(|c| c.id != id), "{id}");
    }

    // LoRAs patch the model the guider reads and the CLIP the prompt is encoded with.
    let graph = compile_ok("ideogram4-6", &manifest, &with_loras(ui_values(&manifest)));
    let tip = assert_lora_chain("ideogram4-6", &graph);
    assert_eq!(link_of(&graph, "5", "model"), Some((tip.as_str(), 0)));
    assert_eq!(link_of(&graph, "4", "clip"), Some((tip.as_str(), 1)));

    // Free for commercial use under US$1M a year; say pictures are AI-made where the law asks.
    let license = manifest.license.as_ref().unwrap();
    assert_eq!(
        serde_json::to_value(license.commercial_use).unwrap(),
        "revenueCap"
    );
    assert!(license.terms.contains("US$1M"), "{}", license.terms);
    assert!(license.terms.contains("made with AI"), "{}", license.terms);
    assert_eq!(manifest.minimum_vram_gb, Some(16));

    // The VAE is Ideogram 4's file, and the encoder the int8 one Qwen Image 2.1 picks on
    // NVIDIA (link and hash): with either installed, nothing downloads twice.
    let file = |id: &str, role: &str| {
        let manifest = load(id);
        let model = manifest.models.iter().find(|m| m.role == role).unwrap();
        (
            model.path.clone(),
            model.filename.clone(),
            model.url.clone(),
            model.sha256.clone(),
        )
    };
    assert_eq!(file("ideogram4-6", "vae"), file("ideogram4", "vae"));
    let rtx20 = picked_files("qwen-image-2-1", FileNeeds::NvidiaRtx20);
    let (_, filename, _, sha) = file("ideogram4-6", "text_encoder");
    assert_eq!(
        picked(&rtx20, "text_encoder"),
        (filename.as_str(), sha.as_deref().unwrap())
    );
}

#[test]
fn an_ideogram46_edit_compiles_to_the_official_template_graph() {
    // `templates/image_ideogram_4_6_image_edit.json` (Comfy-Org/workflow_templates 4c11a13)
    // with its Magic Prompt switched off (the instruction sent as written): LoadImage ->
    // ResizeImageMaskNode ("stretch to multiple" 32, lanczos) -> ReferenceMultiLatent ("keep
    // resolution", the VAE wired, no negative) on the prompt -> BasicGuider; the sampler
    // starts from its `empty_latent` and GetImageSize of the stretched picture sizes the
    // Ideogram4Scheduler; Ideogram46Snapback (15 / 8 / 60, shade match) between the decode
    // and the save, against the picture as loaded. The template ships its Resize node
    // bypassed, but its notes say to run every picture through it and the snapback only
    // scales back from the 32-pixel grid, so it is on here.
    let manifest = load("ideogram4-6");
    let txt2img = compile_ok("ideogram4-6", &manifest, &ui_values(&manifest));
    let graph = compile_ok(
        "ideogram4-6 edit",
        &manifest,
        &with_edit(ui_values(&manifest)),
    );

    let mut want = txt2img.clone();
    want.as_object_mut().unwrap().remove("6");
    want["600"] = json!({ "class_type": "LoadImage", "inputs": { "image": START_IMAGE } });
    want["601"] = json!({
        "class_type": "ResizeImageMaskNode",
        "inputs": {
            "input": ["600", 0],
            "resize_type": "stretch to multiple",
            "resize_type.multiple": 32,
            "scale_method": "lanczos"
        }
    });
    want["602"] = json!({
        "class_type": "ReferenceMultiLatent",
        "inputs": {
            "positive": ["4", 0],
            "vae": ["3", 0],
            "resolution": "keep resolution",
            "images.image0": ["601", 0]
        }
    });
    want["603"] = json!({ "class_type": "GetImageSize", "inputs": { "image": ["601", 0] } });
    want["604"] = txt2img["11"].clone();
    want["11"] = json!({
        "class_type": "Ideogram46Snapback",
        "inputs": {
            "image": ["604", 0],
            "reference": ["600", 0],
            "change_threshold": 15.0,
            "blur": 8.0,
            "feather": 60.0,
            "shade_match": true
        }
    });
    want["5"]["inputs"]["conditioning"] = json!(["602", 0]);
    want["10"]["inputs"]["latent_image"] = json!(["602", 2]);
    want["9"]["inputs"]["width"] = json!(["603", 0]);
    want["9"]["inputs"]["height"] = json!(["603", 1]);
    assert_eq!(graph, want);
    // Still one model and no CFG: 12 steps of the 4.6 schedule through the BasicGuider.
    assert_eq!(graph["9"]["inputs"]["steps"].as_i64(), Some(12));
    assert_eq!(graph["9"]["inputs"]["mu"].as_f64(), Some(1.25));
    assert_eq!(link_of(&graph, "604", "samples"), Some(("10", 0)));
    assert_eq!(link_of(&graph, "12", "images"), Some(("11", 0)));

    // The snapback scales the new image (800 x 576, the 32-pixel grid) back to the 800 x 600
    // picture: the finished image keeps the picture's own size.
    let values = with_edit(ui_values(&manifest));
    assert_eq!(
        super::edit_output_size(&manifest, &values),
        Some(START_SIZE)
    );
    // And it already put back what the edit didn't change, so Chat runs no second pass.
    assert!(super::edit_restores_untouched(&manifest, &values));
    assert!(!super::edit_restores_untouched(
        &manifest,
        &ui_values(&manifest)
    ));
    let flux3 = load("flux3-image-klein");
    assert!(!super::edit_restores_untouched(
        &flux3,
        &with_edit(ui_values(&flux3))
    ));
}

#[test]
fn an_ideogram46_edit_works_with_loras_and_each_upscaler() {
    let manifest = load("ideogram4-6");
    for (name, upscale) in upscale_options() {
        let label = format!("ideogram4-6 edit + {name}");
        let mut values = with_loras(with_edit(ui_values(&manifest)));
        values.insert("upscale".into(), upscale);
        let graph = without_restore_tail(&compile_ok(&label, &manifest, &values));
        let tip = assert_lora_chain(&label, &graph);

        // The sampler's guider reads the picture, with the LoRA'd model and CLIP.
        let (guider, _) = link_of(&graph, "10", "guider").expect("sampler guider");
        let (reference, _) = link_of(&graph, guider, "conditioning").expect("conditioning");
        assert_eq!(
            class_of(&graph, reference),
            "ReferenceMultiLatent",
            "{label}"
        );
        assert_eq!(link_of(&graph, reference, "positive"), Some(("4", 0)));
        assert_eq!(link_of(&graph, reference, "vae"), Some(("3", 0)));
        assert_eq!(link_of(&graph, "10", "latent_image"), Some((reference, 2)));
        assert_eq!(link_of(&graph, guider, "model"), Some((tip.as_str(), 0)));
        assert_eq!(link_of(&graph, "4", "clip"), Some((tip.as_str(), 1)));

        // Whatever comes after (the save, the upscaler) reads the snapped-back image: only
        // the snapback reads the decode.
        assert_eq!(class_of(&graph, "11"), "Ideogram46Snapback", "{label}");
        let decode = nodes_of_class(&graph, "VAEDecode")
            .into_iter()
            .find(|id| link_of(&graph, id, "samples") == Some(("10", 0)))
            .expect("the edit's decode");
        let readers: Vec<_> = links(&graph)
            .into_iter()
            .filter(|(_, _, from, _)| *from == decode)
            .map(|(to, input, _, _)| (to, input))
            .collect();
        assert_eq!(readers, [("11", "image")], "{label}");

        // Ultimate SD Upscale refines each tile with the plain prompt, never steered toward
        // the whole picture; its own schedule keeps the tile size.
        for usdu in nodes_of_class(&graph, "UltimateSDUpscaleGuider") {
            assert_eq!(link_of(&graph, usdu, "image"), Some(("11", 0)), "{label}");
            let (tiles, _) = link_of(&graph, usdu, "guider").expect("usdu guider");
            assert_ne!(tiles, guider, "{label}");
            assert_eq!(link_of(&graph, tiles, "conditioning"), Some(("4", 0)));
            let (split, _) = link_of(&graph, usdu, "sigmas").expect("usdu sigmas");
            let (scheduler, _) = link_of(&graph, split, "sigmas").expect("tile schedule");
            assert!(graph[scheduler]["inputs"]["width"].is_number(), "{label}");
        }
    }
}

#[test]
fn qwen_image_21_samples_like_the_official_template_and_says_research_only() {
    // `templates/image_qwen_image_2_1_t2i.json`, the "Text to Image (Qwen Image 2.1)"
    // subgraph: UNETLoader -> QwenImage21Cache (auto, default) -> KSampler 25 steps, CFG 1,
    // euler / simple; CLIPLoader (qwen3vl_8b, type qwen_image) -> TextEncodeQwenImage21 (the
    // prompt and an empty negative, resolution 1024) on the sampler's positive and negative;
    // EmptyLatentImage 1024 x 1024; its own VAE. The prompt rewriter (TextGenerateV2 with a
    // Qwen3.5 PE model, also non-commercial) is left off.
    let manifest = load("qwen-image-2-1");
    let graph = compile_ok("qwen-image-2-1", &manifest, &ui_values(&manifest));
    assert_eq!(
        graph["1"]["inputs"]["unet_name"],
        "qwen_image_2.1_bf16.safetensors"
    );
    assert_eq!(graph["2"]["inputs"]["type"], "qwen_image");
    assert_eq!(
        graph["2"]["inputs"]["clip_name"],
        "qwen3vl_8b_bf16.safetensors"
    );
    assert_eq!(
        graph["3"]["inputs"]["vae_name"],
        "qwen_image_2.1_vae_bf16.safetensors"
    );
    assert_eq!(class_of(&graph, "4"), "TextEncodeQwenImage21");
    assert_eq!(graph["4"]["inputs"]["prompt"], PROMPT);
    assert_eq!(graph["4"]["inputs"]["negative_prompt"], "");
    assert_eq!(graph["4"]["inputs"]["resolution"].as_i64(), Some(1024));
    assert_eq!(class_of(&graph, "5"), "EmptyLatentImage");
    assert_eq!(class_of(&graph, "6"), "QwenImage21Cache");
    assert_eq!(graph["6"]["inputs"]["device"], "auto");
    assert_eq!(graph["6"]["inputs"]["dtype"], "default");
    assert_eq!(link_of(&graph, "6", "model"), Some(("1", 0)));
    let inputs = &graph["7"]["inputs"];
    assert_eq!(inputs["steps"].as_i64(), Some(25));
    assert_eq!(inputs["cfg"].as_f64(), Some(1.0));
    assert_eq!(link_of(&graph, "7", "model"), Some(("6", 0)));
    assert_eq!(link_of(&graph, "7", "positive"), Some(("4", 0)));
    assert_eq!(link_of(&graph, "7", "negative"), Some(("4", 1)));
    assert_eq!(link_of(&graph, "7", "latent_image"), Some(("5", 0)));
    assert!(nodes_of_class(&graph, "TextGenerateV2").is_empty());

    // A Blueprint that allows a negative and samples above CFG 1 sends its text.
    let mut cfg4 = load("qwen-image-2-1");
    cfg4.capabilities.negative = true;
    cfg4.defaults.insert("cfg".into(), json!(4.0));
    let graph = compile_ok("qwen-image-2-1 cfg 4", &cfg4, &ui_values(&cfg4));
    assert_eq!(graph["4"]["inputs"]["negative_prompt"], NEGATIVE);

    // LoRAs patch the model the cache node reads and the CLIP the encoder reads.
    let graph = compile_ok(
        "qwen-image-2-1",
        &manifest,
        &with_loras(ui_values(&manifest)),
    );
    let tip = assert_lora_chain("qwen-image-2-1", &graph);
    assert_eq!(link_of(&graph, "6", "model"), Some((tip.as_str(), 0)));
    assert_eq!(link_of(&graph, "4", "clip"), Some((tip.as_str(), 1)));

    // Qwen Research License: non-commercial, and the name and description say so first.
    let license = manifest.license.as_ref().unwrap();
    assert_eq!(serde_json::to_value(license.commercial_use).unwrap(), "no");
    assert!(license.name.contains("Qwen Research License"));
    assert!(manifest.name.contains("research only"), "{}", manifest.name);
    assert!(manifest
        .description
        .starts_with("For research and non-commercial use only"));

    // RTX 20-series and newer: the template's int8 model and encoder; elsewhere bf16.
    let rtx20 = picked_files("qwen-image-2-1", FileNeeds::NvidiaRtx20);
    assert_eq!(
        picked(&rtx20, "unet").0,
        "qwen_image_2.1_int8_convrot.safetensors"
    );
    assert_eq!(
        picked(&rtx20, "text_encoder").0,
        "qwen3vl_8b_int8_convrot.safetensors"
    );
    let any = picked_files("qwen-image-2-1", FileNeeds::Any);
    assert_eq!(picked(&any, "unet").0, "qwen_image_2.1_bf16.safetensors");
}

/// `id` as a machine of `tier` with nothing installed uses it: (role, file, sha256) each.
fn picked_files(id: &str, tier: FileNeeds) -> Vec<(String, String, String)> {
    let mut manifest = load(id);
    choose_files(&mut manifest, tier, |_| false);
    manifest
        .models
        .iter()
        .map(|m| {
            (
                m.role.clone(),
                m.filename.clone(),
                m.sha256.clone().unwrap_or_default(),
            )
        })
        .collect()
}

/// The file `role` uses in `files`, and its sha256.
fn picked<'a>(files: &'a [(String, String, String)], role: &str) -> (&'a str, &'a str) {
    files
        .iter()
        .find(|(r, _, _)| r == role)
        .map(|(_, file, sha)| (file.as_str(), sha.as_str()))
        .unwrap_or_else(|| panic!("no {role}"))
}

#[test]
fn z_image_offers_int8_and_the_fp8_encoder_to_nvidia_and_keeps_bf16_elsewhere() {
    // AMD, Intel, the CPU, GTX 10-series cards and "smaller files" turned off: the standard
    // files, exactly as the manifest lists them.
    for id in ["z-image-turbo", "z-image-base"] {
        let standard: Vec<_> = load(id)
            .models
            .iter()
            .map(|m| {
                (
                    m.role.clone(),
                    m.filename.clone(),
                    m.sha256.clone().unwrap(),
                )
            })
            .collect();
        assert_eq!(picked_files(id, FileNeeds::Any), standard, "{id}");
        assert_eq!(
            picked(&standard, "text_encoder").0,
            "qwen_3_4b.safetensors",
            "{id}: the bf16 encoder Flux.2 klein shares stays the standard file"
        );
    }

    // RTX 20 to 40-series: int8 (6.2 GB, not 12.3 GB) and the fp8 encoder (5.6 GB, not 8 GB).
    let turbo = picked_files("z-image-turbo", FileNeeds::NvidiaRtx20);
    let (file, sha) = picked(&turbo, "unet");
    assert_eq!(file, "z_image_turbo_int8_convrot.safetensors");
    assert!(sha.starts_with("be517ebd"), "{sha}");
    let base = picked_files("z-image-base", FileNeeds::NvidiaRtx20);
    let (file, sha) = picked(&base, "unet");
    assert_eq!(file, "z_image_int8_convrot.safetensors");
    assert!(sha.starts_with("eb2b4706"), "{sha}");
    for files in [&turbo, &base] {
        assert_eq!(
            picked(files, "text_encoder").0,
            "qwen_3_4b_fp8_mixed.safetensors"
        );
        assert_eq!(picked(files, "vae").0, "ae.safetensors");
    }

    // RTX 50: nvfp4 where it exists (Turbo only) and the fp4 encoder.
    let turbo = picked_files("z-image-turbo", FileNeeds::NvidiaRtx50);
    assert_eq!(picked(&turbo, "unet").0, "z_image_turbo_nvfp4.safetensors");
    assert_eq!(
        picked(&turbo, "text_encoder").0,
        "qwen_3_4b_fp4_mixed.safetensors"
    );
    let base = picked_files("z-image-base", FileNeeds::NvidiaRtx50);
    assert_eq!(picked(&base, "unet").0, "z_image_int8_convrot.safetensors");
}

#[test]
fn flux2_dev_decodes_with_the_small_decoder_and_offers_the_fp4_encoder() {
    let vae = load("flux2-dev")
        .models
        .into_iter()
        .find(|m| m.role == "vae")
        .unwrap();
    // On every card: the official template's VAE, Apache-2.0 and ungated.
    assert_eq!(vae.filename, "full_encoder_small_decoder.safetensors");
    assert!(
        vae.url
            .starts_with("https://huggingface.co/black-forest-labs/FLUX.2-small-decoder/"),
        "{}",
        vae.url
    );
    assert!(vae.acceptance.is_none() && vae.alternatives.is_empty());
    assert_eq!(
        picked(&picked_files("flux2-dev", FileNeeds::Any), "clip").0,
        "mistral_3_small_flux2_fp8.safetensors"
    );
    assert_eq!(
        picked(&picked_files("flux2-dev", FileNeeds::NvidiaRtx20), "clip").0,
        "mistral_3_small_flux2_fp8.safetensors",
        "fp4 speed before RTX 50 is unverified"
    );
    assert_eq!(
        picked(&picked_files("flux2-dev", FileNeeds::NvidiaRtx50), "clip").0,
        "mistral_3_small_flux2_fp4_mixed.safetensors"
    );
}

#[test]
fn every_shipped_blueprint_compiles_with_the_files_each_card_picks() {
    for id in shipped_ids() {
        for tier in [
            FileNeeds::Any,
            FileNeeds::NvidiaRtx20,
            FileNeeds::NvidiaRtx50,
        ] {
            let mut manifest = load(&id);
            choose_files(&mut manifest, tier, |_| false);
            let graph = compile_ok(&id, &manifest, &ui_values(&manifest));
            let inputs = string_inputs(&graph);
            for model in manifest
                .models
                .iter()
                .filter(|m| !m.alternatives.is_empty())
            {
                assert!(
                    inputs.contains(model.filename.as_str()),
                    "{id} at {tier:?}: {} is not loaded",
                    model.filename
                );
            }
        }
    }
}

#[test]
fn every_shipped_alternative_names_its_cards_and_its_own_file() {
    for id in shipped_ids() {
        for model in load(&id).models {
            for alt in &model.alternatives {
                assert_ne!(alt.needs, FileNeeds::Any, "{id}: {}", alt.filename);
                assert_ne!(alt.filename, model.filename, "{id}");
            }
        }
    }
}

#[test]
fn an_edit_needs_an_arch_that_edits_and_a_staged_picture() {
    // Every other shipped arch refuses an edit, saying which models can't. So does a Qwen
    // Image Blueprint not made to edit: Qwen Image 2512 is no edit model.
    let mut edited = HashSet::new();
    for id in corpus_ids() {
        let manifest = load(&id);
        let profile = arch_profile(RecipeArch::parse(&manifest.arch).expect("shipped arch"));
        let values = with_edit(default_values(&manifest));
        let edits =
            profile.edit.is_some() && (!profile.edit_needs_edit_flow || edits_only(&manifest));
        if edits {
            compile_ok(&id, &manifest, &values);
            edited.insert(manifest.arch.clone());
            continue;
        }
        let err = compile(&manifest, &values).expect_err(&format!("{id} compiled an edit"));
        let why = if profile.edit.is_some() {
            "only one made to edit"
        } else {
            "Edit doesn't work with"
        };
        assert!(
            err.contains(why) && err.contains(profile.label),
            "{id}: {err}"
        );
        // Checked with the flow too, so a queued job fails at once.
        assert_eq!(super::check_flow(&manifest, &values).unwrap_err(), err);
    }
    // Each arch that edits has a Blueprint in the corpus that does.
    for arch in RecipeArch::ALL {
        if arch_profile(*arch).edit.is_some() {
            assert!(
                edited.contains(&arch.to_string()),
                "no Blueprint edits on {arch}"
            );
        }
    }

    let mut manifest = load("flux2-dev");
    // The Studio's request, not yet staged by the run.
    let mut values = ui_values(&manifest);
    values.insert(
        "img2img".into(),
        json!({ "path": "C:/gallery/start.png", "edit": true }),
    );
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("not loaded into ComfyUI"), "{err}");
    // An edit with a mask is refused, not quietly turned into an inpaint.
    values.insert(
        "img2img".into(),
        json!({ "path": "a.png", "edit": true, "maskPath": "C:/uploads/m.png" }),
    );
    let err = compile(&manifest, &values).unwrap_err();
    assert!(err.contains("can't use a mask or an outpaint"), "{err}");

    // An edit Blueprint needs a picture sent to edit; with one it compiles like any other.
    manifest.flow_type = "edit".into();
    let err = compile(&manifest, &default_values(&manifest)).unwrap_err();
    assert!(err.contains("Pick one to edit first"), "{err}");
    let err = compile(&manifest, &with_img2img(default_values(&manifest), 0.5)).unwrap_err();
    assert!(err.contains("Switch the picture to Edit"), "{err}");
    let graph = compile_ok(
        "edit Blueprint",
        &manifest,
        &with_edit(default_values(&manifest)),
    );
    assert_eq!(nodes_of_class(&graph, "ReferenceLatent").len(), 1);
}

#[test]
fn lora_stack_skips_entries_without_a_file() {
    let values = HashMap::from([(
        "loras".to_string(),
        json!([
            { "filename": "  " },
            { "strength": 0.5 },
            { "filename": 7 },
            { "filename": " keep.safetensors " }
        ]),
    )]);
    assert_eq!(
        lora_stack(&values),
        vec![("keep.safetensors".to_string(), 1.0)]
    );
    let not_a_list = HashMap::from([("loras".to_string(), json!("style.safetensors"))]);
    assert!(lora_stack(&not_a_list).is_empty());

    // A stack with nothing in it leaves the graph exactly as compiled.
    let manifest = load("flux-dev");
    let mut values = ui_values(&manifest);
    let plain = compile(&manifest, &values).unwrap();
    values.insert("loras".into(), json!([{ "filename": "" }]));
    assert_eq!(compile(&manifest, &values).unwrap(), plain);
}

#[test]
fn lora_rewire_reports_a_missing_consumer() {
    let stack = vec![("style.safetensors".to_string(), 1.0)];
    let base = json!({
        "1": { "class_type": "UNETLoader", "inputs": {} },
        "2": { "class_type": "CLIPLoader", "inputs": {} },
        "3": { "class_type": "CLIPTextEncode", "inputs": { "clip": ["2", 0] } },
        "4": { "class_type": "SaveImage" }
    });

    let mut graph = base.as_object().unwrap().clone();
    let err = apply_lora_stack(
        &mut graph,
        &stack,
        &LoraWiring {
            model_src: ("1", 0),
            clip_src: ("2", 0),
            model_consumers: &[("9", "model")],
            clip_consumers: &[],
        },
    )
    .unwrap_err();
    assert!(err.contains("missing node 9"), "{err}");

    let mut graph = base.as_object().unwrap().clone();
    let err = apply_lora_stack(
        &mut graph,
        &stack,
        &LoraWiring {
            model_src: ("1", 0),
            clip_src: ("2", 0),
            model_consumers: &[],
            clip_consumers: &[("4", "clip")],
        },
    )
    .unwrap_err();
    assert!(err.contains("node 4 missing inputs"), "{err}");
}

/// The defaults each shipped Blueprint opens with, against the official ComfyUI
/// workflow template (or, for Krea 2 RAW, the ComfyUI docs; for Qwen Image 2512 Fast, the
/// Lightning ComfyUI workflow).
#[test]
fn shipped_defaults_follow_the_official_templates() {
    // (id, sampler, scheduler, steps, cfg or guidance)
    let cases = [
        // image_z_image.json: KSampler 25 steps, CFG 4; its note asks for 30-50 steps.
        ("z-image-base", "res_multistep", "simple", 30, ("cfg", 4.0)),
        ("z-image-turbo", "res_multistep", "simple", 8, ("cfg", 1.0)),
        // image_flux2_text_to_image.json: Flux2Scheduler 20 steps, FluxGuidance 4.
        ("flux2-dev", "euler", "simple", 20, ("guidance", 4.0)),
        // image_flux2_klein_text_to_image.json, distilled: Flux2Scheduler 4 steps, CFGGuider 1.
        ("flux2-klein-4b", "euler", "simple", 4, ("cfg", 1.0)),
        // image_flux3_klein_distilled_t2i.json: KSampler 16 steps, CFG 1, euler / simple.
        ("flux3-image-klein", "euler", "simple", 16, ("cfg", 1.0)),
        // image_chroma_text_to_image.json: BasicScheduler beta 26 steps, CFGGuider 3.5.
        ("chroma", "euler", "beta", 26, ("cfg", 3.5)),
        // ComfyUI Krea 2 docs: RAW "needs 52 steps and cfg 3.5".
        ("krea2-raw", "euler", "simple", 52, ("cfg", 3.5)),
        ("krea2-turbo", "euler", "simple", 8, ("cfg", 1.0)),
        // image_ideogram4_t2i.json: Ideogram4Scheduler 20 steps, DualModelGuider 7.
        ("ideogram4", "euler", "simple", 20, ("cfg", 7.0)),
        // image_qwen_Image_2512.json: KSampler 50 steps, CFG 4, euler / simple.
        ("qwen-image", "euler", "simple", 50, ("cfg", 4.0)),
        // Qwen-Image-Lightning's workflows/qwen-image-4steps.json: KSampler 4 steps, CFG 1,
        // euler / simple.
        ("qwen-image-2512-fast", "euler", "simple", 4, ("cfg", 1.0)),
        // image_moss_image_t2i.json: KSampler 25 steps, CFG 2.5, er_sde / simple.
        ("moss-image", "er_sde", "simple", 25, ("cfg", 2.5)),
        // image_ernie_image.json: KSampler 20 steps, CFG 4 (the card says 50 steps).
        ("ernie-image", "euler", "simple", 20, ("cfg", 4.0)),
        // image_ernie_image_turbo.json: KSampler 8 steps, CFG 1.
        ("ernie-image-turbo", "euler", "simple", 8, ("cfg", 1.0)),
        // image_qwen_image_2_1_t2i.json: KSampler 25 steps, CFG 1, euler / simple.
        ("qwen-image-2-1", "euler", "simple", 25, ("cfg", 1.0)),
    ];
    for (id, sampler, scheduler, steps, (strength_key, strength)) in cases {
        let manifest = load(id);
        let values = ui_values(&manifest);
        let graph = compile_ok(id, &manifest, &values);
        assert_eq!(values["steps"], json!(steps), "{id}: steps");
        // The strength the graph samples with: KSampler or guider CFG, or FluxGuidance.
        let (class, input) = match strength_key {
            "guidance" => ("FluxGuidance", "guidance"),
            _ if !nodes_of_class(&graph, "KSampler").is_empty() => ("KSampler", "cfg"),
            _ if !nodes_of_class(&graph, "CFGGuider").is_empty() => ("CFGGuider", "cfg"),
            _ => ("DualModelGuider", "cfg"),
        };
        let node = nodes_of_class(&graph, class)[0];
        assert_eq!(
            graph[node]["inputs"][input].as_f64(),
            Some(strength),
            "{id}: {strength_key}"
        );
        let names = string_inputs(&graph);
        assert!(names.contains(sampler), "{id}: sampler {sampler}");
        if let Some(ks) = nodes_of_class(&graph, "KSampler").first() {
            assert_eq!(graph[ks]["inputs"]["scheduler"], scheduler, "{id}");
        }
    }
    // Ideogram 4's scheduler shape, as in the template.
    let graph = compile_ok(
        "ideogram4",
        &load("ideogram4"),
        &ui_values(&load("ideogram4")),
    );
    let sched = nodes_of_class(&graph, "Ideogram4Scheduler")[0];
    assert_eq!(graph[sched]["inputs"]["mu"].as_f64(), Some(0.0));
    assert_eq!(graph[sched]["inputs"]["std"], 1.75);
}

#[test]
fn z_image_base_encodes_the_negative_and_turbo_zeroes_it() {
    let base = load("z-image-base");
    assert!(
        synthetic_controls(&base).iter().any(|c| c.id == "negative"),
        "Z-Image Base shows the negative box"
    );
    let graph = compile_ok("z-image-base", &base, &ui_values(&base));
    let ks = nodes_of_class(&graph, "KSampler")[0];
    let (neg, _) = link_of(&graph, ks, "negative").unwrap();
    assert_eq!(class_of(&graph, neg), "CLIPTextEncode");
    assert_eq!(graph[neg]["inputs"]["text"], NEGATIVE);

    // An empty negative is still encoded (the template's empty prompt), never zeroed:
    // CFG 4 against a zeroed negative is not what the model was trained for.
    let mut values = ui_values(&base);
    values.insert("negative".into(), json!(""));
    let graph = compile_ok("z-image-base", &base, &values);
    assert_eq!(class_of(&graph, "5"), "CLIPTextEncode");
    assert_eq!(graph["5"]["inputs"]["text"], "");

    // With LoRAs the negative encoder reads the patched CLIP too.
    let graph = compile_ok("z-image-base", &base, &with_loras(ui_values(&base)));
    let tip = assert_lora_chain("z-image-base", &graph);
    assert_eq!(link_of(&graph, "5", "clip"), Some((tip.as_str(), 1)));

    let turbo = load("z-image-turbo");
    let graph = compile_ok("z-image-turbo", &turbo, &ui_values(&turbo));
    assert_eq!(class_of(&graph, "5"), "ConditioningZeroOut");
}

#[test]
fn flux_schnell_samples_at_its_own_shift_without_guidance() {
    // No Official Blueprint ships Schnell any more; a user-made one still works.
    let schnell = load("mine-flux-schnell");
    let controls: Vec<String> = synthetic_controls(&schnell)
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert!(!controls.contains(&"guidance".to_string()), "{controls:?}");
    assert!(!controls.contains(&"cfg".to_string()), "{controls:?}");

    for loras in [false, true] {
        let mut values = ui_values(&schnell);
        if loras {
            values = with_loras(values);
        }
        let graph = compile_ok("mine-flux-schnell", &schnell, &values);
        assert!(nodes_of_class(&graph, "FluxGuidance").is_empty());
        assert!(nodes_of_class(&graph, "ModelSamplingFlux").is_empty());
        let ks = nodes_of_class(&graph, "KSampler")[0];
        let (model, _) = link_of(&graph, ks, "model").unwrap();
        let want = if loras { "LoraLoader" } else { "UNETLoader" };
        assert_eq!(class_of(&graph, model), want);
        let (positive, _) = link_of(&graph, ks, "positive").unwrap();
        assert_eq!(class_of(&graph, positive), "CLIPTextEncode");
        assert_eq!(graph[ks]["inputs"]["cfg"], 1.0);
    }

    // Flux Dev keeps both, with its Guidance control.
    let dev = load("flux-dev");
    assert!(synthetic_controls(&dev).iter().any(|c| c.id == "guidance"));
    let graph = compile_ok("flux-dev", &dev, &ui_values(&dev));
    assert_eq!(nodes_of_class(&graph, "FluxGuidance").len(), 1);
    assert_eq!(nodes_of_class(&graph, "ModelSamplingFlux").len(), 1);
}
