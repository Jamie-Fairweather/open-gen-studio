use crate::blueprints::ManifestFile;
use crate::recipe::profile::{tuned_number, tuned_text};
use crate::recipe::ArchProfile;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::recipe::defaults::{size_val, steps_val};
use crate::recipe::lora::LoraWiring;
use crate::recipe::upscale_tail::{finish_recipe, GuiderWiring, RecipeWiring, UsduSampling};
use crate::recipe::values::{i64_val, model_by_role, model_by_roles, sampler_name, str_val};

/// Ideogram 4.6 txt2img, as Comfy-Org's "Ideogram 4.6: Text to Image" template
/// (`image_ideogram_4_6_text_to_image`) samples it: one UNET + CLIP (`ideogram4`) + VAE +
/// `BasicGuider` + `EmptyFlux2LatentImage` + `Ideogram4Scheduler` (mu 1.25, std 2.25,
/// alpha 0.25) + `SamplerCustomAdvanced`, 12 steps of euler.
///
/// Unlike Ideogram 4 there is no unconditional model and no CFG: Ideogram's only preset
/// (`V4_6_TURBO_12`) takes one pass per step, so the prompt goes straight into a
/// `BasicGuider`. The template's Magic Prompt (`Ideogram46MagicPrompt` with a LoRA on the
/// text encoder) is left out: Prompt Tools' Enhance rewrites prompts, and Magic Prompt
/// would make the same seed give a different picture.
pub(crate) fn compile_ideogram46(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
    profile: &ArchProfile,
) -> Result<Value, String> {
    let unet = model_by_role(&manifest.models, "unet")?;
    let clip = model_by_roles(&manifest.models, &["text_encoder", "clip"])?;
    let vae = model_by_role(&manifest.models, "vae")?;

    let prompt = str_val(values, "prompt", "");
    let (width, height) = size_val(manifest, values);
    let seed = i64_val(values, "seed", 0);
    let steps = steps_val(manifest, values);
    let weight_dtype = tuned_text(manifest, "weightDtype", profile.tuning.weight_dtype)?;
    let clip_type = tuned_text(manifest, "clipType", profile.tuning.clip_type)?;
    let clip_device = manifest
        .defaults
        .get("clipDevice")
        .and_then(|v| v.as_str())
        .unwrap_or("default");
    let mu = tuned_number(manifest, "mu", profile.tuning.mu)?;
    let std = tuned_number(manifest, "std", profile.tuning.std)?;
    let alpha = tuned_number(manifest, "alpha", profile.tuning.alpha)?;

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
                    "clip_name": clip.filename,
                    "type": clip_type,
                    "device": clip_device
                }
            },
            "3": {
                "class_type": "VAELoader",
                "inputs": { "vae_name": vae.filename }
            },
            "4": {
                "class_type": "CLIPTextEncode",
                "inputs": {
                    "text": prompt,
                    "clip": ["2", 0]
                }
            },
            "5": {
                "class_type": "BasicGuider",
                "inputs": {
                    "model": ["1", 0],
                    "conditioning": ["4", 0]
                }
            },
            "6": {
                "class_type": "EmptyFlux2LatentImage",
                "inputs": {
                    "width": width,
                    "height": height,
                    "batch_size": 1
                }
            },
            "7": {
                "class_type": "RandomNoise",
                "inputs": { "noise_seed": seed }
            },
            "8": {
                "class_type": "KSamplerSelect",
                "inputs": { "sampler_name": sampler_name(manifest, values) }
            },
            "9": {
                "class_type": "Ideogram4Scheduler",
                "inputs": {
                    "steps": steps,
                    "width": width,
                    "height": height,
                    "mu": mu,
                    "std": std,
                    "alpha": alpha
                }
            },
            "10": {
                "class_type": "SamplerCustomAdvanced",
                "inputs": {
                    "noise": ["7", 0],
                    "guider": ["5", 0],
                    "sampler": ["8", 0],
                    "sigmas": ["9", 0],
                    "latent_image": ["6", 0]
                }
            },
            "11": {
                "class_type": "VAEDecode",
                "inputs": {
                    "samples": ["10", 0],
                    "vae": ["3", 0]
                }
            },
            "12": {
                "class_type": "SaveImage",
                "inputs": {
                    "filename_prefix": manifest.id,
                    "images": ["11", 0]
                }
            }
        }),
        values,
        manifest,
        LoraWiring {
            model_src: ("1", 0),
            clip_src: ("2", 0),
            model_consumers: &[("5", "model")],
            clip_consumers: &[("4", "clip")],
        },
        RecipeWiring {
            vae: ("3", 0),
            latent_id: "6",
            sampler_id: "10",
            decode_id: "11",
            save_id: "12",
            sampling: UsduSampling::Guider(GuiderWiring {
                guider: ("5", 0),
                sampler: ("8", 0),
                scheduler_id: "9",
            }),
        },
    )
}
