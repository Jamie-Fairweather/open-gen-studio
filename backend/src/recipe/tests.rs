use crate::blueprints::ManifestFile;
use crate::recipe::upscale_tail::denoise_schedule_steps;
use crate::recipe::values::value_i64;
use crate::recipe::{compile, stamp_output_prefix};
use serde_json::{json, Value};
use std::collections::HashMap;

fn manifest_from(json: Value) -> ManifestFile {
    serde_json::from_value(json).expect("manifest")
}

#[test]
fn compiles_krea2_graph() {
    let m = manifest_from(json!({
        "id": "krea2-turbo",
        "name": "Krea 2 Turbo",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "krea2",
        "sampler": "euler",
        "scheduler": "simple",
        "capabilities": { "negative": false },
        "models": [
            { "filename": "krea2_turbo_fp8_scaled.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "qwen3vl_4b_fp8_scaled.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "qwen_image_vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("a cat"));
    values.insert("width".into(), json!(1024));
    values.insert("height".into(), json!(1024));
    values.insert("seed".into(), json!(42));
    values.insert("steps".into(), json!(8));
    values.insert("cfg".into(), json!(1));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["1"]["class_type"], "UNETLoader");
    assert_eq!(g["2"]["inputs"]["type"], "krea2");
    assert_eq!(g["6"]["class_type"], "EmptyLatentImage");
    assert_eq!(g["7"]["class_type"], "KSampler");
    assert_eq!(g["7"]["inputs"]["model"], json!(["1", 0]));
    assert_eq!(g["7"]["inputs"]["sampler_name"], "euler");
    assert_eq!(g["4"]["inputs"]["text"], "a cat");
}

#[test]
fn only_image_blueprints_compile() {
    let pack = |category: Value| {
        manifest_from(json!({
            "id": "krea2-turbo",
            "name": "Krea 2 Turbo",
            "category": category,
            "runtime": "comfyui",
            "arch": "krea2",
            "models": [
                { "filename": "krea2_turbo_fp8_scaled.safetensors", "path": "diffusion_models", "role": "unet" },
                { "filename": "qwen3vl_4b_fp8_scaled.safetensors", "path": "text_encoders", "role": "text_encoder" },
                { "filename": "qwen_image_vae.safetensors", "path": "vae", "role": "vae" }
            ]
        }))
    };
    let values = HashMap::from([("prompt".to_string(), json!("a cat"))]);
    for (category, label) in [("video", "Video"), ("Audio", "Audio")] {
        let err = compile(&pack(json!(category)), &values).unwrap_err();
        assert!(
            err.starts_with(&format!("{label} Blueprints can't generate yet")),
            "{err}"
        );
    }
    // A missing or unknown category reads as image, so a hand-edited pack still runs.
    for category in [json!("image"), json!("photo"), Value::Null] {
        let graph = compile(&pack(category.clone()), &values);
        assert!(graph.is_ok(), "{category}: {graph:?}");
    }
}

#[test]
fn compiles_z_image_graph() {
    let m = manifest_from(json!({
        "id": "z-image-turbo",
        "name": "Z-Image Turbo",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "z-image",
        "sampler": "res_multistep",
        "scheduler": "simple",
        "capabilities": { "negative": false },
        "models": [
            { "filename": "z_image_turbo_bf16.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "qwen_3_4b.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "ae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("a cat"));
    values.insert("width".into(), json!(1024));
    values.insert("height".into(), json!(1024));
    values.insert("seed".into(), json!(42));
    values.insert("steps".into(), json!(8));
    values.insert("cfg".into(), json!(1));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["1"]["class_type"], "UNETLoader");
    assert_eq!(g["8"]["class_type"], "KSampler");
    assert_eq!(g["4"]["inputs"]["text"], "a cat");
    assert_eq!(g["8"]["inputs"]["seed"], 42);
    assert_eq!(g["7"]["class_type"], "ModelSamplingAuraFlow");
}

#[test]
fn compiles_krea2_with_lora_stack() {
    let m = manifest_from(json!({
        "id": "krea2-turbo",
        "name": "Krea 2",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "krea2",
        "capabilities": { "loras": true },
        "models": [
            { "filename": "unet.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("test"));
    values.insert(
        "loras".into(),
        json!([{ "filename": "style.safetensors", "strength": 0.8 }]),
    );
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["100"]["class_type"], "LoraLoader");
    assert_eq!(g["100"]["inputs"]["lora_name"], "style.safetensors");
    assert_eq!(g["100"]["inputs"]["strength_model"], 0.8);
    assert_eq!(g["4"]["inputs"]["clip"], json!(["100", 1]));
    assert_eq!(g["7"]["inputs"]["model"], json!(["100", 0]));
}

#[test]
fn compiles_flux_graph() {
    let m = manifest_from(json!({
        "id": "flux-dev",
        "name": "Flux Dev",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "flux",
        "sampler": "euler",
        "scheduler": "simple",
        "capabilities": { "negative": false },
        "defaults": { "guidance": 3.5 },
        "models": [
            { "filename": "flux1-dev.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "t5xxl_fp16.safetensors", "path": "text_encoders", "role": "t5" },
            { "filename": "clip_l.safetensors", "path": "text_encoders", "role": "clip_l" },
            { "filename": "ae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("a fox"));
    values.insert("width".into(), json!(1024));
    values.insert("height".into(), json!(1024));
    values.insert("seed".into(), json!(7));
    values.insert("steps".into(), json!(20));
    values.insert("guidance".into(), json!(3.5));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["2"]["class_type"], "DualCLIPLoader");
    assert_eq!(g["5"]["class_type"], "FluxGuidance");
    assert_eq!(g["8"]["class_type"], "ModelSamplingFlux");
    assert_eq!(g["9"]["inputs"]["cfg"], 1.0);
    assert_eq!(g["5"]["inputs"]["guidance"], 3.5);
}

#[test]
fn compiles_flux2_graph() {
    let m = manifest_from(json!({
        "id": "flux2-dev",
        "name": "Flux.2 Dev",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "flux2",
        "sampler": "euler",
        "capabilities": { "negative": false },
        "defaults": { "guidance": 3.5 },
        "models": [
            { "filename": "flux2_dev_fp8mixed.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "mistral_3_small_flux2_bf16.safetensors", "path": "text_encoders", "role": "clip" },
            { "filename": "flux2-vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("a fox"));
    values.insert("width".into(), json!(1024));
    values.insert("height".into(), json!(1024));
    values.insert("seed".into(), json!(7));
    values.insert("steps".into(), json!(20));
    values.insert("guidance".into(), json!(4.0));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["2"]["class_type"], "CLIPLoader");
    assert_eq!(g["2"]["inputs"]["type"], "flux2");
    assert_eq!(g["5"]["class_type"], "FluxGuidance");
    assert_eq!(g["5"]["inputs"]["guidance"], 4.0);
    assert_eq!(g["6"]["class_type"], "EmptyFlux2LatentImage");
    assert_eq!(g["10"]["class_type"], "Flux2Scheduler");
    assert_eq!(g["11"]["class_type"], "SamplerCustomAdvanced");
    assert_eq!(g["7"]["inputs"]["noise_seed"], 7);
}

#[test]
fn compiles_sdxl_with_negative_when_cfg_high() {
    let m = manifest_from(json!({
        "id": "sdxl-test",
        "name": "SDXL",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "sdxl",
        "sampler": "euler",
        "scheduler": "normal",
        "capabilities": { "negative": true },
        "models": [
            { "filename": "sdxl.safetensors", "path": "checkpoints", "role": "checkpoint" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("portrait"));
    values.insert("negative".into(), json!("blurry"));
    values.insert("cfg".into(), json!(7));
    values.insert("steps".into(), json!(20));
    values.insert("width".into(), json!(1024));
    values.insert("height".into(), json!(1024));
    values.insert("seed".into(), json!(1));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["1"]["class_type"], "CheckpointLoaderSimple");
    assert_eq!(g["3"]["inputs"]["text"], "blurry");
}

#[test]
fn compiles_pony_with_clip_skip() {
    let m = manifest_from(json!({
        "id": "pony-test",
        "name": "Pony",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "pony",
        "sampler": "euler_ancestral",
        "scheduler": "karras",
        "capabilities": { "negative": true },
        "models": [
            { "filename": "pony.safetensors", "path": "checkpoints", "role": "checkpoint" },
            { "filename": "sdxl_vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert(
        "prompt".into(),
        json!("score_9, score_8_up, score_7_up, portrait"),
    );
    values.insert("negative".into(), json!("score_6, blurry"));
    values.insert("cfg".into(), json!(7));
    values.insert("steps".into(), json!(25));
    values.insert("width".into(), json!(1024));
    values.insert("height".into(), json!(1024));
    values.insert("seed".into(), json!(1));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["1"]["class_type"], "CheckpointLoaderSimple");
    assert_eq!(g["9"]["class_type"], "CLIPSetLastLayer");
    assert_eq!(g["9"]["inputs"]["stop_at_clip_layer"], -2);
    assert_eq!(g["9"]["inputs"]["clip"], json!(["1", 1]));
    assert_eq!(g["2"]["inputs"]["clip"], json!(["9", 0]));
    assert_eq!(g["3"]["inputs"]["clip"], json!(["9", 0]));
    assert_eq!(g["8"]["class_type"], "VAELoader");
    assert_eq!(g["6"]["inputs"]["vae"], json!(["8", 0]));
    assert_eq!(g["5"]["inputs"]["sampler_name"], "euler_ancestral");
    assert_eq!(g["5"]["inputs"]["scheduler"], "karras");
}

#[test]
fn compiles_illustrious_vpred_and_clip_skip() {
    let m = manifest_from(json!({
        "id": "illustrious-test",
        "name": "Illustrious",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "illustrious",
        "sampler": "euler",
        "scheduler": "normal",
        "capabilities": { "negative": true },
        "models": [
            { "filename": "noobai.safetensors", "path": "checkpoints", "role": "checkpoint" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("1girl"));
    values.insert("negative".into(), json!("blurry"));
    values.insert("cfg".into(), json!(5));
    values.insert("steps".into(), json!(28));
    values.insert("seed".into(), json!(1));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["9"]["class_type"], "CLIPSetLastLayer");
    assert_eq!(g["10"]["class_type"], "ModelSamplingDiscrete");
    assert_eq!(g["10"]["inputs"]["sampling"], "v_prediction");
    assert_eq!(g["10"]["inputs"]["zsnr"], true);
    assert_eq!(g["5"]["inputs"]["model"], json!(["10", 0]));
    assert_eq!(g["2"]["inputs"]["clip"], json!(["9", 0]));
}

#[test]
fn compiles_qwen_image_graph() {
    let m = manifest_from(json!({
        "id": "qwen-test",
        "name": "Qwen",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "qwen-image",
        "capabilities": { "negative": true },
        "defaults": { "clipType": "qwen_image", "auraShift": 3.1 },
        "models": [
            { "filename": "qwen.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("poster text"));
    values.insert("negative".into(), json!(""));
    values.insert("cfg".into(), json!(2.5));
    values.insert("steps".into(), json!(30));
    values.insert("seed".into(), json!(1));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["1"]["class_type"], "UNETLoader");
    assert_eq!(g["2"]["inputs"]["type"], "qwen_image");
    assert_eq!(g["6"]["class_type"], "EmptySD3LatentImage");
    assert_eq!(g["7"]["class_type"], "ModelSamplingAuraFlow");
    assert_eq!(g["5"]["class_type"], "CLIPTextEncode");
}

#[test]
fn compiles_sd35_graph() {
    let m = manifest_from(json!({
        "id": "sd35-test",
        "name": "SD35",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "sd3.5",
        "capabilities": { "negative": true },
        "defaults": { "sd3Shift": 3.0 },
        "models": [
            { "filename": "sd35.safetensors", "path": "checkpoints", "role": "checkpoint" },
            { "filename": "clip_l.safetensors", "path": "text_encoders", "role": "clip_l" },
            { "filename": "clip_g.safetensors", "path": "text_encoders", "role": "clip_g" },
            { "filename": "t5.safetensors", "path": "text_encoders", "role": "t5" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("landscape"));
    values.insert("negative".into(), json!("blurry"));
    values.insert("cfg".into(), json!(4.5));
    values.insert("steps".into(), json!(40));
    values.insert("seed".into(), json!(1));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["2"]["class_type"], "TripleCLIPLoader");
    assert_eq!(g["5"]["class_type"], "EmptySD3LatentImage");
    assert_eq!(g["6"]["class_type"], "ModelSamplingSD3");
    assert_eq!(g["7"]["inputs"]["model"], json!(["6", 0]));
}

#[test]
fn compiles_chroma_graph() {
    let m = manifest_from(json!({
        "id": "chroma-test",
        "name": "Chroma",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "chroma",
        "capabilities": { "negative": true },
        "defaults": { "clipType": "chroma", "auraShift": 1.0 },
        "models": [
            { "filename": "chroma.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "t5.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "ae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("portrait"));
    values.insert("negative".into(), json!("blurry"));
    values.insert("cfg".into(), json!(4));
    values.insert("steps".into(), json!(26));
    values.insert("seed".into(), json!(1));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["2"]["inputs"]["type"], "chroma");
    assert_eq!(g["6"]["class_type"], "EmptySD3LatentImage");
    assert_eq!(g["7"]["class_type"], "ModelSamplingAuraFlow");
    assert_eq!(g["5"]["class_type"], "CLIPTextEncode");
    // Both prompts go through T5TokenizerOptions(0, 0), as in the official template.
    assert_eq!(g["11"]["class_type"], "T5TokenizerOptions");
    assert_eq!(g["11"]["inputs"]["min_padding"], 0);
    assert_eq!(g["11"]["inputs"]["min_length"], 0);
    assert_eq!(g["11"]["inputs"]["clip"], json!(["2", 0]));
    assert_eq!(g["4"]["inputs"]["clip"], json!(["11", 0]));
    assert_eq!(g["5"]["inputs"]["clip"], json!(["11", 0]));
}

#[test]
fn compiles_krea2_with_sr_upscale() {
    let m = manifest_from(json!({
        "id": "krea2-turbo",
        "name": "Krea 2",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "krea2",
        "models": [
            { "filename": "unet.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("test"));
    values.insert(
        "upscale".into(),
        json!({
            "modelId": "4x-ultrasharp",
            "filename": "4x-UltraSharp.pth",
            "scale": 4,
            "usdu": false
        }),
    );
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["200"]["class_type"], "UpscaleModelLoader");
    assert_eq!(g["200"]["inputs"]["model_name"], "4x-UltraSharp.pth");
    assert_eq!(g["201"]["class_type"], "ImageUpscaleWithModel");
    assert_eq!(g["201"]["inputs"]["image"], json!(["8", 0]));
    assert_eq!(g["9"]["inputs"]["images"], json!(["201", 0]));
}

#[test]
fn an_upscale_with_a_target_ends_at_exactly_that_size() {
    // "2K then upscaled to 4K" (#472): made at 1920 x 1088, enlarged 2x or 4x, then scaled to
    // exactly 3840 x 2160, whichever upscaler runs.
    let m = krea2_manifest();
    for upscale in [
        json!({ "modelId": "realesrgan-x2plus", "filename": "x2.pth", "scale": 2, "kind": "sr" }),
        json!({ "modelId": "4x-nomos2-hq-dat2", "filename": "x4.pth", "scale": 4, "kind": "sr" }),
        json!({
            "modelId": "seedvr2-3b",
            "filename": "seedvr2_3b_int8_convrot.safetensors",
            "scale": 2,
            "kind": "seedvr2",
            "companionFilename": "seedvr2_ema_vae_fp16.safetensors"
        }),
    ] {
        let mut upscale = upscale;
        upscale["target"] = json!({ "width": 3840, "height": 2160 });
        let values = HashMap::from([
            ("prompt".to_string(), json!("a fox")),
            ("width".to_string(), json!(1920)),
            ("height".to_string(), json!(1088)),
            ("upscale".to_string(), upscale.clone()),
        ]);
        let g = compile(&m, &values).unwrap();
        let problems = crate::recipe::graph_check::graph_problems(&g);
        assert!(problems.is_empty(), "{upscale}: {problems:?}");
        let (scaled, scale) = only_node(&g, "ImageScale");
        assert_eq!(g["9"]["inputs"]["images"], json!([scaled, 0]), "{upscale}");
        assert_eq!(scale["inputs"]["width"], 3840, "{upscale}");
        assert_eq!(scale["inputs"]["height"], 2160, "{upscale}");
        assert_eq!(scale["inputs"]["upscale_method"], "lanczos");
        assert_eq!(scale["inputs"]["crop"], "center");
        // It reads what the upscaler made, not the decoded image.
        let from = scale["inputs"]["image"][0].as_str().unwrap();
        assert_ne!(from, "8", "{upscale}");
        let made_by = g[from]["class_type"].as_str().unwrap();
        assert!(
            ["ImageUpscaleWithModel", "SeedVR2PostProcessing"].contains(&made_by),
            "{upscale}: {made_by}"
        );
    }
    // Without a target, the upscaler's own size is the finished one.
    let values = HashMap::from([(
        "upscale".to_string(),
        json!({ "filename": "x4.pth", "scale": 4, "kind": "sr" }),
    )]);
    let g = compile(&m, &values).unwrap();
    assert!(!has_class(&g, "ImageScale"));
    let (upscaled, _) = only_node(&g, "ImageUpscaleWithModel");
    assert_eq!(g["9"]["inputs"]["images"], json!([upscaled, 0]));
}

#[test]
fn an_upscale_jobs_target_ends_its_graph_too() {
    let values = HashMap::from([(
        "upscale".to_string(),
        json!({
            "filename": "x4.pth",
            "scale": 4,
            "kind": "sr",
            "sourceImage": "in.png",
            "target": { "width": 2000, "height": 1000 }
        }),
    )]);
    let opts = crate::upscale::parse_upscale_opts(&values).unwrap();
    let g = crate::recipe::upscale_tail::compile_image_upscale(&values, &opts).unwrap();
    let problems = crate::recipe::graph_check::graph_problems(&g);
    assert!(problems.is_empty(), "{problems:?}");
    let (scaled, scale) = only_node(&g, "ImageScale");
    assert_eq!(g["2"]["inputs"]["images"], json!([scaled, 0]));
    assert_eq!(
        (&scale["inputs"]["width"], &scale["inputs"]["height"]),
        (&json!(2000), &json!(1000))
    );
}

#[test]
fn compiles_sdxl_with_usdu() {
    let m = manifest_from(json!({
        "id": "sdxl-test",
        "name": "SDXL",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "sdxl",
        "sampler": "euler",
        "scheduler": "normal",
        "capabilities": { "negative": true },
        "models": [
            { "filename": "sdxl.safetensors", "path": "checkpoints", "role": "checkpoint" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("portrait"));
    values.insert("cfg".into(), json!(7));
    values.insert("steps".into(), json!(20));
    values.insert("seed".into(), json!(1));
    values.insert(
        "upscale".into(),
        json!({
            "modelId": "realesrgan-x2plus",
            "filename": "RealESRGAN_x2plus.pth",
            "scale": 2,
            "usdu": true
        }),
    );
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["200"]["class_type"], "UpscaleModelLoader");
    assert_eq!(g["201"]["class_type"], "UltimateSDUpscale");
    assert_eq!(g["201"]["inputs"]["upscale_by"], 2.0);
    assert_eq!(g["201"]["inputs"]["denoise"], 0.25);
    assert_eq!(g["7"]["inputs"]["images"], json!(["201", 0]));
}

#[test]
fn usdu_defaults_to_2x_and_low_denoise_on_krea2() {
    let m = manifest_from(json!({
        "id": "krea2-turbo",
        "name": "Krea 2",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "krea2",
        "models": [
            { "filename": "unet.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("test"));
    values.insert("steps".into(), json!(8));
    values.insert(
        "upscale".into(),
        json!({
            "filename": "4x-UltraSharp.pth",
            "scale": 4,
            "usdu": true
        }),
    );
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["201"]["class_type"], "UltimateSDUpscale");
    assert_eq!(g["201"]["inputs"]["upscale_by"], 2.0);
    assert_eq!(g["201"]["inputs"]["denoise"], 0.15);
    assert_eq!(g["201"]["inputs"]["steps"], 8);
}

#[test]
fn usdu_honors_explicit_scale_steps_denoise() {
    let m = manifest_from(json!({
        "id": "krea2-turbo",
        "name": "Krea 2",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "krea2",
        "models": [
            { "filename": "unet.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("test"));
    values.insert(
        "upscale".into(),
        json!({
            "filename": "4x-UltraSharp.pth",
            "scale": 4,
            "usdu": true,
            "usduScale": 4,
            "usduSteps": 6,
            "usduDenoise": 0.35
        }),
    );
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["201"]["inputs"]["upscale_by"], 4.0);
    assert_eq!(g["201"]["inputs"]["steps"], 6);
    assert_eq!(g["201"]["inputs"]["denoise"], 0.35);
}

/// The Krea 2 manifest the upscale tail tests compile with.
fn krea2_manifest() -> ManifestFile {
    manifest_from(json!({
        "id": "krea2-turbo",
        "name": "Krea 2",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "krea2",
        "models": [
            { "filename": "unet.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }))
}

/// The key of the one node of `class` in `graph` (panics when there is none or several).
fn only_node<'a>(graph: &'a Value, class: &str) -> (&'a str, &'a Value) {
    let found: Vec<(&str, &Value)> = graph
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, n)| n["class_type"] == class)
        .map(|(k, n)| (k.as_str(), n))
        .collect();
    assert_eq!(found.len(), 1, "one {class} in {graph:#}");
    found[0]
}

/// Whether `graph` has any node of `class`.
fn has_class(graph: &Value, class: &str) -> bool {
    graph
        .as_object()
        .unwrap()
        .values()
        .any(|n| n["class_type"] == class)
}

#[test]
fn compiles_krea2_with_supir_on_core_nodes() {
    let m = krea2_manifest();
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("portrait"));
    values.insert("seed".into(), json!(4_745_625_442_457_469i64));
    values.insert(
        "upscale".into(),
        json!({
            "modelId": "supir-v0q",
            "filename": "SUPIR-v0Q_fp16.safetensors",
            "scale": 2,
            "kind": "supir",
            "usdu": false,
            "companionFilename": "RealVisXL_V5.0_fp16.safetensors"
        }),
    );
    let g = compile(&m, &values).unwrap();
    let problems = crate::recipe::graph_check::graph_problems(&g);
    assert!(problems.is_empty(), "{problems:?}");
    // Core nodes only: the old custom node's class is gone, and nothing needs a pin.
    assert!(!has_class(&g, "SUPIR_Upscale"));
    assert!(crate::pins::managed_pin_ids_for_workflow(&g).is_empty());

    let (patch, loader) = only_node(&g, "ModelPatchLoader");
    assert_eq!(loader["inputs"]["name"], "SUPIR-v0Q_fp16.safetensors");
    // RealVisXL V5.0 is a checkpoint of its own: the tail loads it beside Krea 2.
    let (ckpt, sdxl) = only_node(&g, "CheckpointLoaderSimple");
    assert_eq!(
        sdxl["inputs"]["ckpt_name"],
        "RealVisXL_V5.0_fp16.safetensors"
    );
    let (resize, resized) = only_node(&g, "ImageScaleBy");
    assert_eq!(
        resized["inputs"]["image"],
        json!(["8", 0]),
        "the decoded image"
    );
    assert_eq!(resized["inputs"]["scale_by"], 2.0);
    let (apply, supir) = only_node(&g, "SUPIRApply");
    assert_eq!(supir["inputs"]["model"], json!([ckpt, 0]));
    assert_eq!(supir["inputs"]["model_patch"], json!([patch, 0]));
    assert_eq!(supir["inputs"]["vae"], json!([ckpt, 2]));
    assert_eq!(supir["inputs"]["image"], json!([resize, 0]));
    assert_eq!(supir["inputs"]["restore_cfg"], 4.0);

    // The sampler that restores runs on the patched SDXL model (Krea 2's has its own).
    let restore = g
        .as_object()
        .unwrap()
        .values()
        .find(|n| n["class_type"] == "KSampler" && n["inputs"]["model"] == json!([apply, 0]))
        .expect("a sampler on the SUPIR model");
    // Core's KSampler takes any 64-bit seed: no wrapping any more.
    assert_eq!(restore["inputs"]["seed"], 4_745_625_442_457_469i64);
    // It draws at the resized image's size.
    let (size, _) = only_node(&g, "GetImageSize");
    assert_eq!(g[size]["inputs"]["image"], json!([resize, 0]));
    let latent = restore["inputs"]["latent_image"][0].as_str().unwrap();
    assert_eq!(g[latent]["inputs"]["width"], json!([size, 0]));
    assert_eq!(g[latent]["inputs"]["height"], json!([size, 1]));

    let (color, transfer) = only_node(&g, "ColorTransfer");
    assert_eq!(transfer["inputs"]["image_ref"], json!([resize, 0]));
    assert_eq!(g["9"]["inputs"]["images"], json!([color, 0]));
}

#[test]
fn compiles_krea2_with_seedvr2_like_the_official_template() {
    let m = krea2_manifest();
    let mut values = HashMap::new();
    values.insert("seed".into(), json!(7));
    values.insert(
        "upscale".into(),
        json!({
            "modelId": "seedvr2-3b",
            "filename": "seedvr2_3b_int8_convrot.safetensors",
            "scale": 2,
            "kind": "seedvr2",
            "usdu": false,
            "companionFilename": "seedvr2_ema_vae_fp16.safetensors"
        }),
    );
    let g = compile(&m, &values).unwrap();
    let problems = crate::recipe::graph_check::graph_problems(&g);
    assert!(problems.is_empty(), "{problems:?}");
    assert!(crate::pins::managed_pin_ids_for_workflow(&g).is_empty());

    let model = g
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, n)| n["inputs"]["unet_name"] == "seedvr2_3b_int8_convrot.safetensors")
        .map(|(k, _)| k.as_str())
        .expect("the SeedVR2 model's UNETLoader");
    let vae = g
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, n)| n["inputs"]["vae_name"] == "seedvr2_ema_vae_fp16.safetensors")
        .map(|(k, _)| k.as_str())
        .expect("SeedVR2's VAELoader");

    let (resize, resized) = only_node(&g, "ImageScaleBy");
    assert_eq!(
        resized["inputs"]["image"],
        json!(["8", 0]),
        "the decoded image"
    );
    assert_eq!(resized["inputs"]["upscale_method"], "lanczos");
    assert_eq!(resized["inputs"]["scale_by"], 2.0);
    let (pre, padded) = only_node(&g, "SeedVR2Preprocess");
    assert_eq!(padded["inputs"]["resized_images"], json!([resize, 0]));
    let encode = g
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, n)| n["class_type"] == "VAEEncode" && n["inputs"]["pixels"] == json!([pre, 0]))
        .map(|(k, n)| (k.as_str(), n))
        .expect("the padded image encoded");
    assert_eq!(encode.1["inputs"]["vae"], json!([vae, 0]));
    let (cond, conditioning) = only_node(&g, "SeedVR2Conditioning");
    assert_eq!(conditioning["inputs"]["model"], json!([model, 0]));
    assert_eq!(
        conditioning["inputs"]["vae_conditioning"],
        json!([encode.0, 0])
    );

    // One step from the encoded latent, as in the template.
    let (sampled, sampler) = g
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, n)| n["class_type"] == "KSampler" && n["inputs"]["model"] == json!([model, 0]))
        .expect("the SeedVR2 sampler");
    let inputs = &sampler["inputs"];
    assert_eq!(inputs["positive"], json!([cond, 0]));
    assert_eq!(inputs["negative"], json!([cond, 1]));
    assert_eq!(inputs["latent_image"], json!([encode.0, 0]));
    assert_eq!(
        (
            &inputs["steps"],
            &inputs["cfg"],
            &inputs["sampler_name"],
            &inputs["scheduler"],
            &inputs["denoise"],
            &inputs["seed"]
        ),
        (
            &json!(1),
            &json!(1.0),
            &json!("euler"),
            &json!("simple"),
            &json!(1.0),
            &json!(7)
        )
    );

    let (post, finished) = only_node(&g, "SeedVR2PostProcessing");
    let decode = finished["inputs"]["images"][0].as_str().unwrap();
    assert_eq!(g[decode]["class_type"], "VAEDecode");
    assert_eq!(g[decode]["inputs"]["samples"], json!([sampled, 0]));
    assert_eq!(g[decode]["inputs"]["vae"], json!([vae, 0]));
    assert_eq!(
        finished["inputs"]["original_resized_images"],
        json!([resize, 0])
    );
    assert_eq!(finished["inputs"]["color_correction_method"], "none");
    assert_eq!(g["9"]["inputs"]["images"], json!([post, 0]));
}

/// Low-sigma steps ComfyUI's `SplitSigmasDenoise` keeps from a `total`-step
/// schedule: `round(total * denoise)` (Python rounds half to even).
fn split_sigmas_low_steps(total: i64, denoise: f64) -> i64 {
    (total as f64 * denoise).round_ties_even() as i64
}

#[test]
fn compiles_flux2_usdu_refines_from_low_sigmas() {
    let m = manifest_from(json!({
        "id": "flux2-dev",
        "name": "Flux.2 Dev",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "flux2",
        "sampler": "euler",
        "models": [
            { "filename": "flux2.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "clip.safetensors", "path": "text_encoders", "role": "clip" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("fox"));
    values.insert("steps".into(), json!(20));
    values.insert("width".into(), json!(832));
    values.insert("height".into(), json!(1216));
    values.insert(
        "upscale".into(),
        json!({
            "filename": "4x-UltraSharp.pth",
            "scale": 4,
            "usdu": true,
            "usduSteps": 10,
            "usduDenoise": 0.3
        }),
    );
    let g = compile(&m, &values).unwrap();
    let usdu = &g["201"]["inputs"];
    assert_eq!(g["201"]["class_type"], "UltimateSDUpscaleGuider");
    assert_eq!(usdu["guider"], json!(["8", 0]));
    assert_eq!(usdu["sampler"], json!(["9", 0]));
    assert_eq!(usdu["upscale_by"], 2.0);
    assert_eq!(usdu["tile_width"], 1024);
    assert_eq!(usdu["tile_height"], 1024);
    assert_eq!(g["13"]["inputs"]["images"], json!(["201", 0]));

    // Never the base schedule (starts at sigma 1.0 = pure noise)...
    assert_ne!(usdu["sigmas"], json!(["10", 0]));
    // ...but the low half of a second, tile-sized schedule.
    assert_eq!(usdu["sigmas"], json!(["203", 1]));
    assert_eq!(g["203"]["class_type"], "SplitSigmasDenoise");
    assert_eq!(g["203"]["inputs"]["sigmas"], json!(["202", 0]));
    assert_eq!(g["203"]["inputs"]["denoise"], 0.3);
    assert_eq!(g["202"]["class_type"], "Flux2Scheduler");
    // int(10 / 0.3) = 33 → the low 30% is 10 steps, as on the KSampler path.
    assert_eq!(g["202"]["inputs"]["steps"], 33);
    assert_eq!(split_sigmas_low_steps(33, 0.3), 10);
    assert_eq!(g["202"]["inputs"]["width"], 1024);
    assert_eq!(g["202"]["inputs"]["height"], 1024);

    // Base image sampling is untouched.
    assert_eq!(g["10"]["inputs"]["steps"], 20);
    assert_eq!(g["10"]["inputs"]["width"], 832);
    assert_eq!(g["11"]["inputs"]["sigmas"], json!(["10", 0]));
}

#[test]
fn usdu_schedule_never_starts_at_pure_noise() {
    for steps in 1..=40 {
        for pct in 5..=75 {
            let denoise = f64::from(pct) / 100.0;
            let total = denoise_schedule_steps(steps, denoise);
            let low = split_sigmas_low_steps(total, denoise);
            assert!(low >= 1, "steps={steps} denoise={denoise}: no refine steps");
            // low == total would hand the guider sigma 1.0 (a full redraw).
            assert!(
                low < total,
                "steps={steps} denoise={denoise}: low half is the whole schedule"
            );
            let uncapped = (steps as f64 / denoise) <= 200.0;
            if denoise <= 0.25 && uncapped {
                assert_eq!(low, steps, "denoise={denoise}: steps drifted");
            }
        }
    }
}

#[test]
fn compiles_ideogram4_graph() {
    let m = manifest_from(json!({
        "id": "ideogram4",
        "name": "Ideogram 4",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "ideogram4",
        "sampler": "euler",
        "capabilities": { "negative": false },
        "defaults": {
            "mu": 0.0,
            "std": 1.75,
            "cfgOverride": 3.0,
            "cfgOverrideStart": 0.7,
            "cfgOverrideEnd": 1.0
        },
        "models": [
            { "filename": "ideogram4_fp8_scaled.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "ideogram4_unconditional_fp8_scaled.safetensors", "path": "diffusion_models", "role": "unet_uncond" },
            { "filename": "qwen3vl_8b_fp8_scaled.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "flux2-vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("a poster"));
    values.insert("width".into(), json!(1024));
    values.insert("height".into(), json!(1024));
    values.insert("seed".into(), json!(9));
    values.insert("steps".into(), json!(20));
    values.insert("cfg".into(), json!(7));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["1"]["class_type"], "UNETLoader");
    assert_eq!(
        g["2"]["inputs"]["unet_name"],
        "ideogram4_unconditional_fp8_scaled.safetensors"
    );
    assert_eq!(g["3"]["inputs"]["type"], "ideogram4");
    assert_eq!(g["5"]["class_type"], "CFGOverride");
    assert_eq!(g["8"]["class_type"], "DualModelGuider");
    assert_eq!(g["8"]["inputs"]["cfg"], 7.0);
    assert_eq!(g["8"]["inputs"]["model_negative"], json!(["2", 0]));
    assert_eq!(g["9"]["class_type"], "EmptyFlux2LatentImage");
    assert_eq!(g["12"]["class_type"], "Ideogram4Scheduler");
    assert_eq!(g["12"]["inputs"]["mu"], 0.0);
    assert_eq!(g["12"]["inputs"]["std"], 1.75);
    assert_eq!(g["13"]["class_type"], "SamplerCustomAdvanced");
    assert_eq!(g["10"]["inputs"]["noise_seed"], 9);
    assert_eq!(g["6"]["inputs"]["text"], "a poster");
}

#[test]
fn compiles_ideogram4_usdu_refines_from_low_sigmas() {
    let m = manifest_from(json!({
        "id": "ideogram4",
        "name": "Ideogram 4",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "ideogram4",
        "sampler": "euler",
        "defaults": { "mu": 0.5, "std": 1.5 },
        "models": [
            { "filename": "ideogram4.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "ideogram4_uncond.safetensors", "path": "diffusion_models", "role": "unet_uncond" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("fox"));
    values.insert(
        "upscale".into(),
        json!({
            "filename": "4x-UltraSharp.pth",
            "scale": 4,
            "usdu": true
        }),
    );
    let g = compile(&m, &values).unwrap();
    let usdu = &g["201"]["inputs"];
    assert_eq!(g["200"]["class_type"], "UpscaleModelLoader");
    assert_eq!(g["201"]["class_type"], "UltimateSDUpscaleGuider");
    assert_eq!(usdu["guider"], json!(["8", 0]));
    assert_eq!(usdu["sampler"], json!(["11", 0]));
    assert_eq!(usdu["tile_width"], 1024);
    assert_eq!(g["15"]["inputs"]["images"], json!(["201", 0]));

    // No UI knobs sent → arch defaults: 12 steps (recipe 20, capped) at denoise 0.2.
    assert_ne!(usdu["sigmas"], json!(["12", 0]));
    assert_eq!(usdu["sigmas"], json!(["203", 1]));
    assert_eq!(g["203"]["class_type"], "SplitSigmasDenoise");
    assert_eq!(g["203"]["inputs"]["sigmas"], json!(["202", 0]));
    assert_eq!(g["203"]["inputs"]["denoise"], 0.2);
    assert_eq!(g["202"]["class_type"], "Ideogram4Scheduler");
    assert_eq!(g["202"]["inputs"]["steps"], 60);
    assert_eq!(split_sigmas_low_steps(60, 0.2), 12);
    assert_eq!(g["202"]["inputs"]["width"], 1024);
    assert_eq!(g["202"]["inputs"]["height"], 1024);
    // Same schedule shape as the base image.
    assert_eq!(g["202"]["inputs"]["mu"], 0.5);
    assert_eq!(g["202"]["inputs"]["std"], 1.5);
    assert_eq!(g["12"]["inputs"]["steps"], 20);
}

#[test]
fn compiles_ideogram4_usdu_honours_ui_steps_and_denoise() {
    let m = manifest_from(json!({
        "id": "ideogram4",
        "name": "Ideogram 4",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "ideogram4",
        "models": [
            { "filename": "ideogram4.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "ideogram4_uncond.safetensors", "path": "diffusion_models", "role": "unet_uncond" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("fox"));
    values.insert(
        "upscale".into(),
        json!({
            "filename": "4x-UltraSharp.pth",
            "scale": 4,
            "usdu": true,
            "usduScale": 4,
            "usduSteps": 6,
            "usduDenoise": 0.4
        }),
    );
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["201"]["inputs"]["upscale_by"], 4.0);
    assert_eq!(g["203"]["inputs"]["denoise"], 0.4);
    assert_eq!(g["202"]["inputs"]["steps"], 15);
    assert_eq!(split_sigmas_low_steps(15, 0.4), 6);
}

#[test]
fn compiles_ideogram46_graph() {
    // A Creator-made Ideogram 4.6 Blueprint: no defaults of its own, so the profile's
    // tuning and the arch's stock settings fill everything in.
    let m = manifest_from(json!({
        "id": "ideogram46",
        "name": "Ideogram 4.6",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "ideogram4.6",
        "capabilities": { "negative": false, "loras": true },
        "models": [
            { "filename": "ideogram_4.6_int8_convrot.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "qwen3vl_8b_int8_convrot.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "flux2-vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("a poster that says \"OPEN\""));
    values.insert("seed".into(), json!(9));
    // A CFG left over from another Blueprint changes nothing: the graph has none.
    values.insert("cfg".into(), json!(7));
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["1"]["class_type"], "UNETLoader");
    assert_eq!(g["2"]["class_type"], "CLIPLoader");
    assert_eq!(g["2"]["inputs"]["type"], "ideogram4");
    assert_eq!(g["4"]["inputs"]["text"], "a poster that says \"OPEN\"");
    assert_eq!(g["5"]["class_type"], "BasicGuider");
    assert_eq!(g["5"]["inputs"]["model"], json!(["1", 0]));
    assert_eq!(g["5"]["inputs"]["conditioning"], json!(["4", 0]));
    assert_eq!(g["6"]["class_type"], "EmptyFlux2LatentImage");
    assert_eq!(
        (
            g["6"]["inputs"]["width"].as_i64(),
            g["6"]["inputs"]["height"].as_i64()
        ),
        (Some(1440), Some(1440))
    );
    assert_eq!(g["7"]["inputs"]["noise_seed"], 9);
    assert_eq!(g["8"]["inputs"]["sampler_name"], "euler");
    assert_eq!(g["9"]["class_type"], "Ideogram4Scheduler");
    assert_eq!(g["9"]["inputs"]["steps"], 12);
    assert_eq!(g["9"]["inputs"]["mu"], 1.25);
    assert_eq!(g["9"]["inputs"]["std"], 2.25);
    assert_eq!(g["9"]["inputs"]["alpha"], 0.25);
    assert_eq!(g["10"]["class_type"], "SamplerCustomAdvanced");
    assert_eq!(g["10"]["inputs"]["guider"], json!(["5", 0]));
    assert_eq!(g["12"]["inputs"]["images"], json!(["11", 0]));
    let has_cfg = g
        .as_object()
        .unwrap()
        .values()
        .any(|n| n["inputs"].get("cfg").is_some());
    assert!(!has_cfg, "{g}");
}

#[test]
fn compiles_ideogram46_usdu_refines_from_low_sigmas_on_its_own_schedule() {
    let m = manifest_from(json!({
        "id": "ideogram46",
        "name": "Ideogram 4.6",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "ideogram4.6",
        "models": [
            { "filename": "ideogram46.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("fox"));
    values.insert(
        "upscale".into(),
        json!({ "filename": "4x-UltraSharp.pth", "scale": 4, "usdu": true }),
    );
    let g = compile(&m, &values).unwrap();
    let usdu = &g["201"]["inputs"];
    assert_eq!(g["201"]["class_type"], "UltimateSDUpscaleGuider");
    assert_eq!(usdu["guider"], json!(["5", 0]));
    assert_eq!(usdu["sampler"], json!(["8", 0]));
    // Tiles at the arch's native 1440.
    assert_eq!(usdu["tile_width"], 1440);
    assert_eq!(g["12"]["inputs"]["images"], json!(["201", 0]));
    // Never the base schedule (it starts at pure noise): its low half, at 12 steps
    // (the recipe's 12) and denoise 0.2.
    assert_eq!(usdu["sigmas"], json!(["203", 1]));
    assert_eq!(g["203"]["class_type"], "SplitSigmasDenoise");
    assert_eq!(g["203"]["inputs"]["denoise"], 0.2);
    assert_eq!(g["202"]["class_type"], "Ideogram4Scheduler");
    assert_eq!(g["202"]["inputs"]["steps"], 60);
    assert_eq!(split_sigmas_low_steps(60, 0.2), 12);
    // The same 4.6 schedule shape as the base image.
    assert_eq!(g["202"]["inputs"]["mu"], 1.25);
    assert_eq!(g["202"]["inputs"]["std"], 2.25);
    assert_eq!(g["202"]["inputs"]["alpha"], 0.25);
    assert_eq!(g["9"]["inputs"]["steps"], 12);
}

#[test]
fn usdu_tiles_follow_native_resolution() {
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("portrait"));
    values.insert(
        "upscale".into(),
        json!({ "filename": "RealESRGAN_x2plus.pth", "scale": 2, "usdu": true }),
    );
    for (arch, tile) in [("sdxl", 1024), ("sd15", 512)] {
        let m = manifest_from(json!({
            "id": format!("{arch}-test"),
            "name": arch,
            "category": "image",
            "runtime": "comfyui",
            "flowType": "txt2img",
            "arch": arch,
            "capabilities": { "negative": true },
            "models": [
                { "filename": "ckpt.safetensors", "path": "checkpoints", "role": "checkpoint" }
            ]
        }));
        let g = compile(&m, &values).unwrap();
        assert_eq!(g["201"]["class_type"], "UltimateSDUpscale");
        assert_eq!(g["201"]["inputs"]["tile_width"], tile, "{arch}");
        assert_eq!(g["201"]["inputs"]["tile_height"], tile, "{arch}");
    }
}

#[test]
fn z_image_honours_weight_dtype() {
    let m = manifest_from(json!({
        "id": "z-image-turbo",
        "name": "Z-Image Turbo",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "z-image",
        "defaults": { "weightDtype": "fp8_e4m3fn" },
        "models": [
            { "filename": "z.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let g = compile(&m, &HashMap::new()).unwrap();
    assert_eq!(g["1"]["inputs"]["weight_dtype"], "fp8_e4m3fn");
}

#[test]
fn supir_prompt_suffix_without_prompt() {
    let m = krea2_manifest();
    let upscale = json!({
        "filename": "SUPIR-v0Q_fp16.safetensors",
        "scale": 2,
        "kind": "supir"
    });
    let mut values = HashMap::new();
    values.insert("upscale".into(), upscale);
    // The SUPIR prompts are the CLIP encodes on the SDXL checkpoint's CLIP.
    let supir_prompts = |g: &Value| -> Vec<String> {
        let (ckpt, sdxl) = only_node(g, "CheckpointLoaderSimple");
        // Without a resolved companion the tail still names SUPIR's checkpoint.
        assert_eq!(
            sdxl["inputs"]["ckpt_name"],
            crate::upscale::SUPIR_SDXL_FILENAME
        );
        g.as_object()
            .unwrap()
            .values()
            .filter(|n| {
                n["class_type"] == "CLIPTextEncode" && n["inputs"]["clip"] == json!([ckpt, 1])
            })
            .map(|n| n["inputs"]["text"].as_str().unwrap().to_string())
            .collect()
    };
    let g = compile(&m, &values).unwrap();
    assert_eq!(
        supir_prompts(&g),
        ["high quality, detailed", "bad quality, blurry, messy"]
    );

    values.insert("prompt".into(), json!("a cat"));
    let g = compile(&m, &values).unwrap();
    assert_eq!(
        supir_prompts(&g),
        [
            "a cat, high quality, detailed",
            "bad quality, blurry, messy"
        ]
    );
}

#[test]
fn every_job_gets_its_own_save_prefix() {
    let m = manifest_from(json!({
        "id": "krea2-turbo",
        "name": "Krea 2",
        "category": "image",
        "runtime": "comfyui",
        "flowType": "txt2img",
        "arch": "krea2",
        "models": [
            { "filename": "unet.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "te.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "vae.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let mut values = HashMap::new();
    values.insert("prompt".into(), json!("a cat"));
    values.insert("seed".into(), json!(42));

    // Same settings and a fixed seed: the compiled graphs are identical...
    let mut first = compile(&m, &values).unwrap();
    let mut second = compile(&m, &values).unwrap();
    assert_eq!(first, second);

    // ...until each is stamped with its job, so ComfyUI cannot answer the second from cache.
    stamp_output_prefix(&mut first, &m.id, "job-a");
    stamp_output_prefix(&mut second, &m.id, "job-b");
    assert_eq!(first["9"]["class_type"], "SaveImage");
    assert_eq!(first["9"]["inputs"]["filename_prefix"], "krea2-turbo_job-a");
    assert_eq!(
        second["9"]["inputs"]["filename_prefix"],
        "krea2-turbo_job-b"
    );
    assert_ne!(first, second);
    // Only the save node changes; the sampler can still come from the cache.
    assert_eq!(first["7"], second["7"]);
}

#[test]
fn stamping_leaves_wired_prefixes_and_other_nodes_alone() {
    let mut g = json!({
        "1": { "class_type": "KSampler", "inputs": { "seed": 1 } },
        "2": { "class_type": "SaveImage", "inputs": { "filename_prefix": "x" } },
        "3": { "class_type": "SaveImage", "inputs": { "filename_prefix": ["9", 0] } }
    });
    stamp_output_prefix(&mut g, "bp", "job");
    assert_eq!(g["2"]["inputs"]["filename_prefix"], "bp_job");
    assert_eq!(g["3"]["inputs"]["filename_prefix"], json!(["9", 0]));
    assert_eq!(g["1"]["inputs"], json!({ "seed": 1 }));
}

#[test]
fn compile_refuses_out_of_range_settings() {
    let m = manifest_from(json!({
        "id": "z-image-turbo",
        "name": "Z-Image Turbo",
        "category": "image",
        "runtime": "comfyui",
        "arch": "z-image",
        "defaults": { "steps": 8, "cfg": 1 },
        "models": [
            { "filename": "z.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "q.safetensors", "path": "text_encoders", "role": "text_encoder" },
            { "filename": "v.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let with = |key: &str, value: Value| {
        HashMap::from([
            ("prompt".to_string(), json!("a cat")),
            (key.to_string(), value),
        ])
    };
    assert!(compile(&m, &with("seed", json!(5))).is_ok());
    let err = compile(&m, &with("seed", json!(-5))).unwrap_err();
    assert!(err.starts_with("Seed must be between 0 and"), "{err}");
    // A u64 past i64::MAX used to wrap negative on its way to ComfyUI.
    let err = compile(&m, &with("seed", json!(u64::MAX))).unwrap_err();
    assert!(err.starts_with("Seed must be between 0 and"), "{err}");
    let err = compile(&m, &with("steps", json!(40))).unwrap_err();
    assert_eq!(err, "Steps must be between 1 and 16, not 40");
}

#[test]
fn the_studio_sampler_and_scheduler_pick_reaches_every_sampler() {
    let sdxl = manifest_from(json!({
        "id": "sdxl-test",
        "name": "SDXL",
        "category": "image",
        "runtime": "comfyui",
        "arch": "sdxl",
        "sampler": "euler",
        "scheduler": "normal",
        "capabilities": { "negative": true },
        "models": [
            { "filename": "sdxl.safetensors", "path": "checkpoints", "role": "checkpoint" }
        ]
    }));
    let mut values = HashMap::from([
        ("prompt".to_string(), json!("portrait")),
        ("sampler".to_string(), json!("dpmpp_2m")),
        ("scheduler".to_string(), json!("karras")),
        (
            "upscale".to_string(),
            json!({ "modelId": "x2", "filename": "x2.pth", "scale": 2, "usdu": true }),
        ),
    ]);
    let g = compile(&sdxl, &values).unwrap();
    // The base pass and the Ultimate SD Upscale refine both sample with the pick.
    for node in ["5", "201"] {
        assert_eq!(g[node]["inputs"]["sampler_name"], "dpmpp_2m", "{node}");
        assert_eq!(g[node]["inputs"]["scheduler"], "karras", "{node}");
    }

    // An empty pick (an older Studio, or a cleared one) keeps the Blueprint's own.
    values.insert("sampler".into(), json!(""));
    values.remove("scheduler");
    let g = compile(&sdxl, &values).unwrap();
    assert_eq!(g["5"]["inputs"]["sampler_name"], "euler");
    assert_eq!(g["5"]["inputs"]["scheduler"], "normal");

    values.insert("sampler".into(), json!("Euler A"));
    let err = compile(&sdxl, &values).unwrap_err();
    assert!(
        err.starts_with("Sampler must be a ComfyUI sampler name"),
        "{err}"
    );
}

#[test]
fn flux2_takes_the_sampler_pick_in_its_sampler_select() {
    let m = manifest_from(json!({
        "id": "flux2-dev",
        "name": "Flux.2 Dev",
        "category": "image",
        "runtime": "comfyui",
        "arch": "flux2",
        "sampler": "euler",
        "models": [
            { "filename": "f.safetensors", "path": "diffusion_models", "role": "unet" },
            { "filename": "m.safetensors", "path": "text_encoders", "role": "clip" },
            { "filename": "v.safetensors", "path": "vae", "role": "vae" }
        ]
    }));
    let values = HashMap::from([
        ("prompt".to_string(), json!("a fox")),
        ("sampler".to_string(), json!("dpmpp_2m")),
    ]);
    let g = compile(&m, &values).unwrap();
    assert_eq!(g["9"]["class_type"], "KSamplerSelect");
    assert_eq!(g["9"]["inputs"]["sampler_name"], "dpmpp_2m");
}

#[test]
fn whole_number_values_never_wrap() {
    assert_eq!(value_i64(&json!(u64::MAX)), None);
    assert_eq!(value_i64(&json!(i64::MAX as u64)), Some(i64::MAX));
    assert_eq!(value_i64(&json!(-3)), Some(-3));
    assert_eq!(value_i64(&json!(7.9)), Some(7));
    assert_eq!(value_i64(&json!(" 12 ")), Some(12));
}

#[test]
fn manifests_with_the_old_controlnet_and_upscale_flags_still_load() {
    // Those flags are not read: Refine works on every arch, and whether a Blueprint takes a
    // ControlNet is its arch's (`ArchProfile::controlnet`), never a flag a manifest can claim.
    // Older user Blueprints that still carry them must keep loading.
    let m = manifest_from(json!({
        "id": "old",
        "name": "Old",
        "category": "image",
        "runtime": "comfyui",
        "arch": "sdxl",
        "capabilities": { "negative": true, "loras": true, "controlnet": true, "upscale": true },
        "models": [{ "filename": "m.safetensors", "path": "checkpoints", "role": "checkpoint" }]
    }));
    assert!(m.capabilities.negative && m.capabilities.loras);
    assert_eq!(
        serde_json::to_value(&m.capabilities).unwrap(),
        json!({ "negative": true, "loras": true })
    );
}
