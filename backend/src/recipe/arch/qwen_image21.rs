use crate::blueprints::ManifestFile;
use crate::recipe::profile::tuned_text;
use crate::recipe::ArchProfile;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::recipe::defaults::{cfg_val, size_val, steps_val};
use crate::recipe::lora::LoraWiring;
use crate::recipe::upscale_tail::{finish_recipe, RecipeWiring, UsduSampling};
use crate::recipe::values::{
    i64_val, model_by_role, model_by_roles, sampler_name, scheduler_name, str_val,
};

/// `TextEncodeQwenImage21`'s `resolution`: the size it scales reference pictures to. A
/// text-to-image graph sends none, so it only sets the node's (unused) latent output; the
/// template's 1024.
const TEXT_ENCODE_RESOLUTION: u32 = 1024;

/// Qwen-Image 2.1: UNET + `QwenImage21Cache` + CLIP (Qwen3-VL 8B, type `qwen_image`) +
/// `TextEncodeQwenImage21` + VAE (its own 64-channel one) + `EmptyLatentImage` + `KSampler`,
/// as Comfy-Org's `image_qwen_image_2_1_t2i` template does (with its prompt rewriter left
/// off: that model is under the same non-commercial license, and Prompt Tools does the job).
///
/// `TextEncodeQwenImage21` encodes the prompt and the negative in one node (outputs 0 and 1).
/// The template samples at CFG 1, which never reads the negative: the negative text is sent
/// only when the Blueprint allows one and CFG > 1, else an empty one, as the template does.
/// `QwenImage21Cache` sets where the model keeps its prompt cache (`auto`: spare VRAM, then
/// RAM) at full precision.
pub(crate) fn compile_qwen_image21(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
    profile: &ArchProfile,
) -> Result<Value, String> {
    let unet = model_by_role(&manifest.models, "unet")?;
    let te = model_by_roles(&manifest.models, &["text_encoder", "clip"])?;
    let vae = model_by_role(&manifest.models, "vae")?;

    let prompt = str_val(values, "prompt", "");
    let (width, height) = size_val(manifest, values);
    let seed = i64_val(values, "seed", 0);
    let steps = steps_val(manifest, values);
    let cfg = cfg_val(manifest, values);

    let clip_type = tuned_text(manifest, "clipType", profile.tuning.clip_type)?;
    let weight_dtype = tuned_text(manifest, "weightDtype", profile.tuning.weight_dtype)?;
    let cache_device = tuned_text(manifest, "cacheDevice", profile.tuning.cache_device)?;
    let cache_dtype = tuned_text(manifest, "cacheDtype", profile.tuning.cache_dtype)?;

    let negative = if manifest.capabilities.negative && cfg > 1.0 {
        str_val(values, "negative", "")
    } else {
        String::new()
    };

    finish_recipe(
        json!({
            "1": {
                "class_type": "UNETLoader",
                "inputs": {
                    "unet_name": unet.filename,
                    "weight_dtype": weight_dtype
                }
            },
            "2": {
                "class_type": "CLIPLoader",
                "inputs": {
                    "clip_name": te.filename,
                    "type": clip_type,
                    "device": "default"
                }
            },
            "3": {
                "class_type": "VAELoader",
                "inputs": { "vae_name": vae.filename }
            },
            "4": {
                "class_type": "TextEncodeQwenImage21",
                "inputs": {
                    "clip": ["2", 0],
                    "prompt": prompt,
                    "negative_prompt": negative,
                    "resolution": TEXT_ENCODE_RESOLUTION
                }
            },
            "5": {
                "class_type": "EmptyLatentImage",
                "inputs": {
                    "width": width,
                    "height": height,
                    "batch_size": 1
                }
            },
            "6": {
                "class_type": "QwenImage21Cache",
                "inputs": {
                    "model": ["1", 0],
                    "device": cache_device,
                    "dtype": cache_dtype
                }
            },
            "7": {
                "class_type": "KSampler",
                "inputs": {
                    "seed": seed,
                    "steps": steps,
                    "cfg": cfg,
                    "sampler_name": sampler_name(manifest, values),
                    "scheduler": scheduler_name(manifest, values),
                    "denoise": 1.0,
                    "model": ["6", 0],
                    "positive": ["4", 0],
                    "negative": ["4", 1],
                    "latent_image": ["5", 0]
                }
            },
            "8": {
                "class_type": "VAEDecode",
                "inputs": {
                    "samples": ["7", 0],
                    "vae": ["3", 0]
                }
            },
            "9": {
                "class_type": "SaveImage",
                "inputs": {
                    "filename_prefix": manifest.id,
                    "images": ["8", 0]
                }
            }
        }),
        values,
        manifest,
        LoraWiring {
            model_src: ("1", 0),
            clip_src: ("2", 0),
            model_consumers: &[("6", "model")],
            clip_consumers: &[("4", "clip")],
        },
        RecipeWiring {
            vae: ("3", 0),
            latent_id: "5",
            sampler_id: "7",
            decode_id: "8",
            save_id: "9",
            sampling: UsduSampling::KSampler {
                model_from: ("7", "model"),
                positive: ("4", 0),
                negative: ("4", 1),
            },
        },
    )
}
