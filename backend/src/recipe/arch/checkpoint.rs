use crate::blueprints::ManifestFile;
use crate::recipe::ArchProfile;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::recipe::defaults::{cfg_val, size_val, steps_val};
use crate::recipe::lora::LoraWiring;
use crate::recipe::upscale_tail::{finish_recipe, RecipeWiring, UsduSampling};
use crate::recipe::values::{i64_val, model_by_role, sampler_name, scheduler_name, str_val};

/// SD1.5 / SDXL / Pony / Illustrious checkpoint txt2img.
/// `profile.clip_skip` (Pony & Illustrious): CLIPSetLastLayer (−2).
/// `profile.v_prediction` (Illustrious): ModelSamplingDiscrete (v_prediction + zsnr) for
/// NoobAI-style v-pred packs.
/// `illustrious` always means v-pred (Creator labels it "Illustrious (v-pred)"); a regular
/// eps Illustrious checkpoint belongs under `sdxl`, or it samples washed out.
pub(crate) fn compile_checkpoint(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
    profile: &ArchProfile,
) -> Result<Value, String> {
    let ckpt = model_by_role(&manifest.models, "checkpoint")?;
    let prompt = str_val(values, "prompt", "");
    let negative = str_val(values, "negative", "");
    let (width, height) = size_val(manifest, values);
    let seed = i64_val(values, "seed", 0);
    let steps = steps_val(manifest, values);
    let cfg = cfg_val(manifest, values);

    let use_negative = manifest.capabilities.negative && cfg > 1.0;
    let negative_text = if use_negative {
        negative
    } else {
        String::new()
    };

    let clip_skip = profile.clip_skip;
    let v_pred = profile.v_prediction;

    let clip_link = if clip_skip {
        json!(["9", 0])
    } else {
        json!(["1", 1])
    };
    let model_link = if v_pred {
        json!(["10", 0])
    } else {
        json!(["1", 0])
    };

    let mut graph = json!({
        "1": {
            "class_type": "CheckpointLoaderSimple",
            "inputs": { "ckpt_name": ckpt.filename }
        },
        "2": {
            "class_type": "CLIPTextEncode",
            "inputs": {
                "text": prompt,
                "clip": clip_link.clone()
            }
        },
        "3": {
            "class_type": "CLIPTextEncode",
            "inputs": {
                "text": negative_text,
                "clip": clip_link
            }
        },
        "4": {
            "class_type": "EmptyLatentImage",
            "inputs": {
                "width": width,
                "height": height,
                "batch_size": 1
            }
        },
        "5": {
            "class_type": "KSampler",
            "inputs": {
                "seed": seed,
                "steps": steps,
                "cfg": cfg,
                "sampler_name": sampler_name(manifest, values),
                "scheduler": scheduler_name(manifest, values),
                "denoise": 1.0,
                "model": model_link,
                "positive": ["2", 0],
                "negative": ["3", 0],
                "latent_image": ["4", 0]
            }
        },
        "6": {
            "class_type": "VAEDecode",
            "inputs": {
                "samples": ["5", 0],
                "vae": ["1", 2]
            }
        },
        "7": {
            "class_type": "SaveImage",
            "inputs": {
                "filename_prefix": manifest.id,
                "images": ["6", 0]
            }
        }
    });

    let obj = graph.as_object_mut().unwrap();

    if clip_skip {
        obj.insert(
            "9".into(),
            json!({
                "class_type": "CLIPSetLastLayer",
                "inputs": {
                    "stop_at_clip_layer": -2,
                    "clip": ["1", 1]
                }
            }),
        );
    }

    if v_pred {
        obj.insert(
            "10".into(),
            json!({
                "class_type": "ModelSamplingDiscrete",
                "inputs": {
                    "sampling": "v_prediction",
                    "zsnr": true,
                    "model": ["1", 0]
                }
            }),
        );
    }

    // Optional: a `vae` model replaces the checkpoint's own VAE (output 2).
    let vae = model_by_role(&manifest.models, "vae").ok();
    if let Some(vae) = vae {
        obj.insert(
            "8".into(),
            json!({
                "class_type": "VAELoader",
                "inputs": { "vae_name": vae.filename }
            }),
        );
        obj.get_mut("6")
            .and_then(|n| n.get_mut("inputs"))
            .and_then(|i| i.as_object_mut())
            .map(|i| i.insert("vae".into(), json!(["8", 0])));
    }

    let vae_link: (&'static str, u64) = if vae.is_some() { ("8", 0) } else { ("1", 2) };

    let clip_consumers: &[(&str, &str)] = if clip_skip {
        &[("9", "clip")]
    } else {
        &[("2", "clip"), ("3", "clip")]
    };
    let model_consumers: &[(&str, &str)] = if v_pred {
        &[("10", "model")]
    } else {
        &[("5", "model")]
    };

    finish_recipe(
        graph,
        values,
        manifest,
        LoraWiring {
            model_src: ("1", 0),
            clip_src: ("1", 1),
            model_consumers,
            clip_consumers,
        },
        RecipeWiring {
            vae: vae_link,
            latent_id: "4",
            sampler_id: "5",
            decode_id: "6",
            save_id: "7",
            sampling: UsduSampling::KSampler {
                model_from: ("5", "model"),
                positive: ("2", 0),
                negative: ("3", 0),
            },
        },
    )
}
