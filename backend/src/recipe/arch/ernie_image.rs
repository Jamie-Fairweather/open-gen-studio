use crate::blueprints::ManifestFile;
use crate::recipe::profile::tuned_text;
use crate::recipe::ArchProfile;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::recipe::defaults::{cfg_val, size_val, steps_val};
use crate::recipe::lora::LoraWiring;
use crate::recipe::upscale_tail::{finish_recipe, RecipeWiring, UsduSampling};
use crate::recipe::values::{
    i64_val, model_by_role, model_by_roles, negative_conditioning, sampler_name, scheduler_name,
    str_val,
};

/// ERNIE-Image: UNET + CLIP (Ministral 3 3B, type `flux2`) + the Flux.2 VAE +
/// `EmptyFlux2LatentImage` + `KSampler`, as Comfy-Org's `image_ernie_image` and
/// `image_ernie_image_turbo` templates do (with their prompt enhancer left off: Prompt Tools
/// does that job).
///
/// Turbo samples at CFG 1 against the zeroed prompt, as its template does; the base model
/// (CFG > 1, `capabilities.negative`) encodes the negative text, as its template does with
/// an empty prompt.
pub(crate) fn compile_ernie_image(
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

    let (negative_node, negative_reads_clip) =
        negative_conditioning(manifest, values, cfg, ("2", 0), "4");
    let clip_consumers: &[(&str, &str)] = if negative_reads_clip {
        &[("4", "clip"), ("5", "clip")]
    } else {
        &[("4", "clip")]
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
                "class_type": "CLIPTextEncode",
                "inputs": {
                    "text": prompt,
                    "clip": ["2", 0]
                }
            },
            "5": negative_node,
            "6": {
                "class_type": "EmptyFlux2LatentImage",
                "inputs": {
                    "width": width,
                    "height": height,
                    "batch_size": 1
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
                    "model": ["1", 0],
                    "positive": ["4", 0],
                    "negative": ["5", 0],
                    "latent_image": ["6", 0]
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
            model_consumers: &[("7", "model")],
            clip_consumers,
        },
        RecipeWiring {
            vae: ("3", 0),
            latent_id: "6",
            sampler_id: "7",
            decode_id: "8",
            save_id: "9",
            sampling: UsduSampling::KSampler {
                model_from: ("7", "model"),
                positive: ("4", 0),
                negative: ("5", 0),
            },
        },
    )
}
