use crate::blueprints::ManifestFile;
use crate::recipe::profile::{tuned_number, tuned_text};
use crate::recipe::ArchProfile;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::recipe::defaults::{guidance_default, guidance_val, size_val, steps_val};
use crate::recipe::lora::LoraWiring;
use crate::recipe::upscale_tail::{finish_recipe, RecipeWiring, UsduSampling};
use crate::recipe::values::{
    i64_val, model_by_role, model_by_roles, sampler_name, scheduler_name, str_val,
};

/// Flux.1 txt2img: UNET + DualCLIP (t5 + clip_l) + VAE + FluxGuidance + ModelSamplingFlux.
/// KSampler CFG is fixed at 1; distilled guidance comes from FluxGuidance.
///
/// Flux Schnell (the profile's `fluxVariant: "schnell"` variant) has no guidance input and
/// samples at its own shift, so it gets neither node (as in the official Schnell template).
pub(crate) fn compile_flux(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
    profile: &ArchProfile,
) -> Result<Value, String> {
    let unet = model_by_role(&manifest.models, "unet")?;
    let t5 = model_by_roles(&manifest.models, &["t5", "text_encoder_t5"])?;
    let clip_l = model_by_roles(&manifest.models, &["clip_l", "text_encoder_clip"])?;
    let vae = model_by_role(&manifest.models, "vae")?;

    let prompt = str_val(values, "prompt", "");
    let (width, height) = size_val(manifest, values);
    let seed = i64_val(values, "seed", 0);
    let steps = steps_val(manifest, values);
    let guidance = guidance_val(manifest, values);
    let weight_dtype = tuned_text(manifest, "weightDtype", profile.tuning.weight_dtype)?;
    let max_shift = tuned_number(manifest, "maxShift", profile.tuning.max_shift)?;
    let base_shift = tuned_number(manifest, "baseShift", profile.tuning.base_shift)?;

    let schnell = guidance_default(manifest).is_none();
    // Schnell samples the loader's model with the raw prompt; Dev goes through
    // ModelSamplingFlux (8) and FluxGuidance (5).
    let (model_tip, positive) = if schnell {
        (("1", 0), ("4", 0))
    } else {
        (("8", 0), ("5", 0))
    };
    let model_consumer = if schnell {
        ("9", "model")
    } else {
        ("8", "model")
    };

    let mut graph = json!({
        "1": {
            "class_type": "UNETLoader",
            "inputs": {
                "unet_name": unet.filename,
                "weight_dtype": weight_dtype
            }
        },
        "2": {
            "class_type": "DualCLIPLoader",
            "inputs": {
                "clip_name1": t5.filename,
                "clip_name2": clip_l.filename,
                "type": "flux"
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
            "class_type": "FluxGuidance",
            "inputs": {
                "guidance": guidance,
                "conditioning": ["4", 0]
            }
        },
        "6": {
            "class_type": "ConditioningZeroOut",
            "inputs": { "conditioning": ["4", 0] }
        },
        "7": {
            "class_type": "EmptySD3LatentImage",
            "inputs": {
                "width": width,
                "height": height,
                "batch_size": 1
            }
        },
        "8": {
            "class_type": "ModelSamplingFlux",
            "inputs": {
                "max_shift": max_shift,
                "base_shift": base_shift,
                "width": width,
                "height": height,
                "model": ["1", 0]
            }
        },
        "9": {
            "class_type": "KSampler",
            "inputs": {
                "seed": seed,
                "steps": steps,
                "cfg": 1.0,
                "sampler_name": sampler_name(manifest, values),
                "scheduler": scheduler_name(manifest, values),
                "denoise": 1.0,
                "model": [model_tip.0, model_tip.1],
                "positive": [positive.0, positive.1],
                "negative": ["6", 0],
                "latent_image": ["7", 0]
            }
        },
        "10": {
            "class_type": "VAEDecode",
            "inputs": {
                "samples": ["9", 0],
                "vae": ["3", 0]
            }
        },
        "11": {
            "class_type": "SaveImage",
            "inputs": {
                "filename_prefix": manifest.id,
                "images": ["10", 0]
            }
        }
    });
    if schnell {
        if let Some(nodes) = graph.as_object_mut() {
            nodes.remove("5");
            nodes.remove("8");
        }
    }

    finish_recipe(
        graph,
        values,
        manifest,
        LoraWiring {
            model_src: ("1", 0),
            clip_src: ("2", 0),
            model_consumers: &[model_consumer],
            clip_consumers: &[("4", "clip")],
        },
        RecipeWiring {
            vae: ("3", 0),
            latent_id: "7",
            sampler_id: "9",
            decode_id: "10",
            save_id: "11",
            sampling: UsduSampling::KSampler {
                model_from: ("9", "model"),
                positive,
                negative: ("6", 0),
            },
        },
    )
}
