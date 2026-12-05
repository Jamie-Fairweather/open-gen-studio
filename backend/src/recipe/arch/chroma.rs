use crate::blueprints::ManifestFile;
use crate::recipe::profile::{tuned_number, tuned_text};
use crate::recipe::ArchProfile;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::recipe::defaults::{cfg_val, size_val, steps_val};
use crate::recipe::lora::LoraWiring;
use crate::recipe::upscale_tail::{finish_recipe, RecipeWiring, UsduSampling};
use crate::recipe::values::{
    i64_val, model_by_role, model_by_roles, sampler_name, scheduler_name, str_val,
};

/// `T5TokenizerOptions` padding of the official Chroma1-HD template (its note: "min_padding 1
/// is the official way. setting it to 0 works too").
const T5_MIN_PADDING: i64 = 0;
/// `T5TokenizerOptions` minimum token length of the official Chroma1-HD template.
const T5_MIN_LENGTH: i64 = 0;

/// Chroma (Flux-derived): UNET + CLIP(chroma/t5) + T5TokenizerOptions + Flux VAE +
/// EmptySD3Latent + AuraFlow. Uses real CFG + negative (unlike Flux.1 guidance path).
///
/// Follows the official `image_chroma_text_to_image` template (Chroma1-HD): both prompts
/// are tokenized with `T5TokenizerOptions(min_padding 0, min_length 0)`. The template samples
/// with `SamplerCustomAdvanced` + `CFGGuider` + `BasicScheduler`; a `KSampler` with the same
/// seed, sampler, scheduler, steps and CFG at denoise 1 computes the same thing and keeps the
/// img2img, inpaint, ControlNet and upscale paths every KSampler graph shares.
pub(crate) fn compile_chroma(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
    profile: &ArchProfile,
) -> Result<Value, String> {
    let unet = model_by_role(&manifest.models, "unet")?;
    let te = model_by_roles(&manifest.models, &["text_encoder", "t5", "clip"])?;
    let vae = model_by_role(&manifest.models, "vae")?;

    let prompt = str_val(values, "prompt", "");
    let negative = str_val(values, "negative", "");
    let (width, height) = size_val(manifest, values);
    let seed = i64_val(values, "seed", 0);
    let steps = steps_val(manifest, values);
    let cfg = cfg_val(manifest, values);

    let clip_type = tuned_text(manifest, "clipType", profile.tuning.clip_type)?;
    let weight_dtype = tuned_text(manifest, "weightDtype", profile.tuning.weight_dtype)?;
    let aura_shift = tuned_number(manifest, "auraShift", profile.tuning.aura_shift)?;

    let use_negative = manifest.capabilities.negative && cfg > 1.0;
    let negative_text = if use_negative {
        negative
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
            "11": {
                "class_type": "T5TokenizerOptions",
                "inputs": {
                    "min_padding": T5_MIN_PADDING,
                    "min_length": T5_MIN_LENGTH,
                    "clip": ["2", 0]
                }
            },
            "4": {
                "class_type": "CLIPTextEncode",
                "inputs": {
                    "text": prompt,
                    "clip": ["11", 0]
                }
            },
            "5": {
                "class_type": "CLIPTextEncode",
                "inputs": {
                    "text": negative_text,
                    "clip": ["11", 0]
                }
            },
            "6": {
                "class_type": "EmptySD3LatentImage",
                "inputs": {
                    "width": width,
                    "height": height,
                    "batch_size": 1
                }
            },
            "7": {
                "class_type": "ModelSamplingAuraFlow",
                "inputs": {
                    "shift": aura_shift,
                    "model": ["1", 0]
                }
            },
            "8": {
                "class_type": "KSampler",
                "inputs": {
                    "seed": seed,
                    "steps": steps,
                    "cfg": cfg,
                    "sampler_name": sampler_name(manifest, values),
                    "scheduler": scheduler_name(manifest, values),
                    "denoise": 1.0,
                    "model": ["7", 0],
                    "positive": ["4", 0],
                    "negative": ["5", 0],
                    "latent_image": ["6", 0]
                }
            },
            "9": {
                "class_type": "VAEDecode",
                "inputs": {
                    "samples": ["8", 0],
                    "vae": ["3", 0]
                }
            },
            "10": {
                "class_type": "SaveImage",
                "inputs": {
                    "filename_prefix": manifest.id,
                    "images": ["9", 0]
                }
            }
        }),
        values,
        manifest,
        LoraWiring {
            model_src: ("1", 0),
            clip_src: ("2", 0),
            model_consumers: &[("7", "model")],
            // LoRAs patch the CLIP before the tokenizer options copy it for both prompts.
            clip_consumers: &[("11", "clip")],
        },
        RecipeWiring {
            vae: ("3", 0),
            latent_id: "6",
            sampler_id: "8",
            decode_id: "9",
            save_id: "10",
            sampling: UsduSampling::KSampler {
                model_from: ("8", "model"),
                positive: ("4", 0),
                negative: ("5", 0),
            },
        },
    )
}
