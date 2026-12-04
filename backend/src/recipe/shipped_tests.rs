//! Every shipped Blueprint in `content/blueprints` compiles to a valid graph: as the UI
//! first opens it, with a LoRA stack, and with each upscaler. Plus the compiler's error
//! paths (missing model roles, bad manifests, broken LoRA wiring).

use super::graph_check::{assert_valid_graph, link_of, node_spec, nodes_of_class};
use super::lora::{apply_lora_stack, lora_stack};
use super::{compile, synthetic_controls, RecipeArch};
use crate::blueprints::{read_manifest, ManifestFile};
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

/// Load a shipped manifest with the same check the app uses.
fn load(id: &str) -> ManifestFile {
    read_manifest(&blueprints_root().join(id), id).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// What the Studio sends for a Blueprint it just opened: every control's default.
fn ui_values(manifest: &ManifestFile) -> HashMap<String, Value> {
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
fn ships_a_blueprint_for_every_arch() {
    let ids = shipped_ids();
    assert!(
        ids.len() >= 17,
        "only {} shipped Blueprints: {ids:?}",
        ids.len()
    );
    let shipped: HashSet<RecipeArch> = ids
        .iter()
        .map(|id| {
            let m = load(id);
            RecipeArch::parse(&m.arch).unwrap_or_else(|| panic!("{id}: unknown arch {}", m.arch))
        })
        .collect();
    for arch in RecipeArch::ALL {
        assert!(
            shipped.contains(arch),
            "no shipped Blueprint uses {arch}: the corpus tests below would not cover it"
        );
    }
}

#[test]
fn every_shipped_blueprint_compiles_to_a_valid_graph() {
    for id in shipped_ids() {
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
        // Ideogram 4's unconditional model is a separate network: LoRAs patch the
        // conditional model only.
        let uncond_model = *input == "model_negative";
        assert!(
            *to == first || uncond_model,
            "{id}: {to}.{input} reads {kind} from {from} ({source}), bypassing the LoRA stack"
        );
    }
    tip.to_string()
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
    for id in shipped_ids() {
        let manifest = load(&id);
        if !manifest.capabilities.loras {
            continue;
        }
        let graph = compile_ok(&id, &manifest, &with_loras(ui_values(&manifest)));
        assert_lora_chain(&id, &graph);
    }
}

fn upscale_options() -> [(&'static str, Value); 3] {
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
                "sdxlFilename": "sd_xl_base_1.0.safetensors"
            }),
        ),
    ]
}

#[test]
fn every_shipped_blueprint_compiles_with_each_upscaler_and_loras() {
    for id in shipped_ids() {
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
                let graph = compile_ok(&label, &manifest, &values);
                if loras {
                    assert_lora_chain(&label, &graph);
                }

                // Ultimate SD Upscale samples each tile with the base image's (post-LoRA)
                // model and conditioning, or its guider and sampler.
                if let Some(usdu) = nodes_of_class(&graph, "UltimateSDUpscale").first() {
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

#[test]
fn a_missing_model_role_is_an_error_on_every_arch() {
    for id in shipped_ids() {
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
    let mut manifest = load("sd35-large");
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
            json!("img2img"),
            "unsupported flowType 'img2img'",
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
        let err = compile(&manifest, &ui_values(&manifest)).unwrap_err();
        assert!(err.contains(want), "{field}: {err}");
    }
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
        ("1", 0),
        ("2", 0),
        &stack,
        &[("9", "model")],
        &[],
    )
    .unwrap_err();
    assert!(err.contains("missing node 9"), "{err}");

    let mut graph = base.as_object().unwrap().clone();
    let err = apply_lora_stack(
        &mut graph,
        ("1", 0),
        ("2", 0),
        &stack,
        &[],
        &[("4", "clip")],
    )
    .unwrap_err();
    assert!(err.contains("node 4 missing inputs"), "{err}");
}
