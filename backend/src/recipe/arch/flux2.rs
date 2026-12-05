use crate::blueprints::ManifestFile;
use crate::recipe::profile::tuned_text;
use crate::recipe::ArchProfile;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::recipe::defaults::{guidance_default, guidance_val, size_val, steps_val};
use crate::recipe::lora::LoraWiring;
use crate::recipe::upscale_tail::{finish_recipe, GuiderWiring, RecipeWiring, UsduSampling};
use crate::recipe::values::{i64_val, model_by_role, model_by_roles, sampler_name, str_val};

/// Flux.2 txt2img: UNET + single CLIP (Mistral/Qwen, type=flux2) + VAE.
/// Uses EmptyFlux2LatentImage + Flux2Scheduler + SamplerCustomAdvanced (official Comfy path).
///
/// Flux.2 Dev steers with distilled guidance: FluxGuidance on the prompt into a
/// BasicGuider. Flux.2 [klein] (the profile's `flux2Variant: "klein"` variant) has no
/// guidance input, so it samples through a CFGGuider at CFG 1 against the zeroed prompt,
/// as the distilled subgraph of the official `image_flux2_klein_text_to_image` template
/// does. Node ids are the same either way, so LoRAs, the upscale tail and an edit wire in
/// alike.
pub(crate) fn compile_flux2(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
    profile: &ArchProfile,
) -> Result<Value, String> {
    let unet = model_by_role(&manifest.models, "unet")?;
    let clip = model_by_roles(&manifest.models, &["clip", "text_encoder"])?;
    let vae = model_by_role(&manifest.models, "vae")?;

    let prompt = str_val(values, "prompt", "");
    let (width, height) = size_val(manifest, values);
    let seed = i64_val(values, "seed", 0);
    let steps = steps_val(manifest, values);
    let guidance = guidance_val(manifest, values);
    let weight_dtype = tuned_text(manifest, "weightDtype", profile.tuning.weight_dtype)?;
    let clip_device = manifest
        .defaults
        .get("clipDevice")
        .and_then(|v| v.as_str())
        .unwrap_or("default");

    // Dev: FluxGuidance (5) on the prompt into a BasicGuider (8). Klein: the prompt
    // zeroed out (5) is the CFGGuider's (8) negative, which CFG 1 never samples.
    let (conditioning_node, guider_node) = match guidance_default(manifest) {
        Some(_) => (
            json!({
                "class_type": "FluxGuidance",
                "inputs": {
                    "guidance": guidance,
                    "conditioning": ["4", 0]
                }
            }),
            json!({
                "class_type": "BasicGuider",
                "inputs": {
                    "model": ["1", 0],
                    "conditioning": ["5", 0]
                }
            }),
        ),
        None => (
            json!({
                "class_type": "ConditioningZeroOut",
                "inputs": { "conditioning": ["4", 0] }
            }),
            json!({
                "class_type": "CFGGuider",
                "inputs": {
                    "cfg": 1.0,
                    "model": ["1", 0],
                    "positive": ["4", 0],
                    "negative": ["5", 0]
                }
            }),
        ),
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
                    "clip_name": clip.filename,
                    "type": "flux2",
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
            "5": conditioning_node,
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
            "8": guider_node,
            "9": {
                "class_type": "KSamplerSelect",
                "inputs": { "sampler_name": sampler_name(manifest, values) }
            },
            "10": {
                "class_type": "Flux2Scheduler",
                "inputs": {
                    "steps": steps,
                    "width": width,
                    "height": height
                }
            },
            "11": {
                "class_type": "SamplerCustomAdvanced",
                "inputs": {
                    "noise": ["7", 0],
                    "guider": ["8", 0],
                    "sampler": ["9", 0],
                    "sigmas": ["10", 0],
                    "latent_image": ["6", 0]
                }
            },
            "12": {
                "class_type": "VAEDecode",
                "inputs": {
                    "samples": ["11", 0],
                    "vae": ["3", 0]
                }
            },
            "13": {
                "class_type": "SaveImage",
                "inputs": {
                    "filename_prefix": manifest.id,
                    "images": ["12", 0]
                }
            }
        }),
        values,
        manifest,
        LoraWiring {
            model_src: ("1", 0),
            clip_src: ("2", 0),
            model_consumers: &[("8", "model")],
            clip_consumers: &[("4", "clip")],
        },
        RecipeWiring {
            vae: ("3", 0),
            latent_id: "6",
            sampler_id: "11",
            decode_id: "12",
            save_id: "13",
            sampling: UsduSampling::Guider(GuiderWiring {
                guider: ("8", 0),
                sampler: ("9", 0),
                scheduler_id: "10",
            }),
        },
    )
}
