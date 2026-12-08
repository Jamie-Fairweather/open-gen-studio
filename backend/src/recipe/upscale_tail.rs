use crate::blueprints::ManifestFile;
use crate::upscale::{self, UpscaleCompileOpts, UpscaleTarget};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

use super::controlnet::{finish_with_control_patch, finish_with_controlnet};
use super::defaults::{cfg_val, manifest_arch_defaults};
use super::edit::finish_with_edit;
use super::graph::{link_from_input, next_node_id, retain_save_inputs};
use super::img2img::finish_with_img2img;
use super::inpaint::{finish_with_differential_diffusion, fit_job_to_inpaint};
use super::layout::finish_with_layout;
use super::lora::{finish_with_loras, LoraWiring};
use super::style_reference::finish_with_style_reference;
use super::values::{i64_val, sampler_name, scheduler_name, str_val};
use super::{arch_profile, RecipeArch};

/// Where the steps every arch compiler ends with (ControlNet, img2img, the LoRA stack, the
/// upscale tail) plug into its graph.
pub(crate) struct RecipeWiring {
    pub(crate) vae: (&'static str, u64),
    /// The empty latent the sampler starts from. Img2img encodes the start image in its
    /// place, at its `width` and `height`; ControlNet scales the control image to that size.
    /// An edit links its `width` and `height` to the edited picture's size.
    pub(crate) latent_id: &'static str,
    /// The node that samples the image: a `KSampler` (img2img sets its `denoise`) or a
    /// `SamplerCustomAdvanced` (img2img keeps the low-noise end of its sigmas). ControlNet
    /// rewires a `KSampler`'s `positive` and `negative`.
    pub(crate) sampler_id: &'static str,
    pub(crate) decode_id: &'static str,
    pub(crate) save_id: &'static str,
    /// How Ultimate SD Upscale samples each tile.
    pub(crate) sampling: UsduSampling,
}

/// The recipe's sampling style, which picks the Ultimate SD Upscale node.
pub(crate) enum UsduSampling {
    /// `KSampler` recipes → `UltimateSDUpscale` (model + conditioning + named scheduler).
    KSampler {
        /// Node + input that already holds the sampling MODEL (post-LoRA).
        model_from: (&'static str, &'static str),
        positive: (&'static str, u64),
        negative: (&'static str, u64),
    },
    /// Custom-sampling recipes (Flux.2, Ideogram 4) → `UltimateSDUpscaleGuider`.
    Guider(GuiderWiring),
}

/// Custom-sampling nodes the guider USDU path reuses.
pub(crate) struct GuiderWiring {
    pub(crate) guider: (&'static str, u64),
    pub(crate) sampler: (&'static str, u64),
    /// The base image's scheduler. Never wired into USDU directly: its schedule
    /// starts at pure noise. The tail clones it at upscale steps / tile size instead.
    pub(crate) scheduler_id: &'static str,
}

/// Enlarge when the UI does not send `usduScale` - prefer 2×.
const USDU_UPSCALE_BY_DEFAULT: f64 = 2.0;

/// Longest schedule a split scheduler may get. `Ideogram4Scheduler` caps `steps`
/// at 200 (`Flux2Scheduler` allows more).
const SPLIT_SCHEDULE_STEPS_MAX: i64 = 200;

/// Shortest schedule whose `SplitSigmasDenoise` low half (any denoise below 1) never
/// includes the first, pure-noise sigma.
const SPLIT_SCHEDULE_STEPS_MIN: i64 = 3;

/// Full schedule length for a custom-sampling (guider) path, so
/// `SplitSigmasDenoise(denoise)` keeps about `steps` low-sigma steps. Same maths as
/// KSampler's denoise (`int(steps / denoise)`), so Steps (the USDU Steps slider, or a
/// Vary's Steps) means the same on every model. At denoise 1 the split keeps the whole
/// schedule.
pub(crate) fn denoise_schedule_steps(steps: i64, denoise: f64) -> i64 {
    let full = (steps.max(1) as f64 / denoise) as i64;
    full.clamp(SPLIT_SCHEDULE_STEPS_MIN, SPLIT_SCHEDULE_STEPS_MAX)
}

/// Append shared SR / SeedVR2 / SUPIR / Ultimate SD Upscale after decode; rewire SaveImage.
///
/// When the resolved upscale names a source image (an Upscale job), that image is loaded in
/// the decode's place and every node that no longer feeds the save (the sampler, the empty
/// latent) is dropped, so the graph only refines the existing image.
pub(crate) fn finish_with_upscale(
    mut graph: Value,
    values: &HashMap<String, Value>,
    manifest: &ManifestFile,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    let Some(opts) = upscale::parse_upscale_opts(values) else {
        return Ok(graph);
    };

    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;

    if let Some(source) = &opts.source_image {
        // Same slot (IMAGE at output 0), so the tail wires up exactly as after a decode.
        obj.insert(wiring.decode_id.to_string(), load_image_node(source));
    }
    let image_link = json!([wiring.decode_id, 0]);
    let output_key = insert_tail(obj, values, &opts, image_link, Some((manifest, wiring)))?;
    wire_save(obj, wiring.save_id, &output_key)?;
    if opts.source_image.is_some() {
        retain_save_inputs(obj);
    }

    Ok(graph)
}

/// An Upscale job's graph without a Blueprint: `LoadImage` -> upscale model, SeedVR2 or
/// SUPIR -> `SaveImage`. Ultimate SD Upscale samples with a Blueprint's models, so it
/// can't run here.
pub(crate) fn compile_image_upscale(
    values: &HashMap<String, Value>,
    opts: &UpscaleCompileOpts,
) -> Result<Value, String> {
    let source = opts
        .source_image
        .as_deref()
        .ok_or_else(|| "no image to upscale".to_string())?;
    let mut graph = json!({
        "1": load_image_node(source),
        "2": {
            "class_type": "SaveImage",
            "inputs": { "filename_prefix": "upscale", "images": ["1", 0] }
        }
    });
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "upscale graph is not an object".to_string())?;
    let output_key = insert_tail(obj, values, opts, json!(["1", 0]), None)?;
    wire_save(obj, "2", &output_key)?;
    Ok(graph)
}

/// ComfyUI's `LoadImage` for `filename` in its `input` folder.
fn load_image_node(filename: &str) -> Value {
    json!({
        "class_type": "LoadImage",
        "inputs": { "image": filename }
    })
}

/// Insert the upscale nodes that read `image_link` and return the key of the node whose
/// output 0 is the finished image. `recipe` is the Blueprint and its wiring, which only
/// Ultimate SD Upscale needs.
///
/// With a target size ([`UpscaleCompileOpts::target`]), the upscaled image is then scaled
/// to exactly that size (#472): a 2× or 4× model enlarges past it, and core's `ImageScale`
/// brings it down with lanczos, which keeps the detail the model added.
fn insert_tail(
    obj: &mut Map<String, Value>,
    values: &HashMap<String, Value>,
    opts: &UpscaleCompileOpts,
    image_link: Value,
    recipe: Option<(&ManifestFile, &RecipeWiring)>,
) -> Result<String, String> {
    let upscaled = insert_upscaler(obj, values, opts, image_link, recipe)?;
    let Some(target) = opts.target else {
        return Ok(upscaled);
    };
    let key = next_node_id(obj, 200).to_string();
    obj.insert(
        key.clone(),
        scale_to_size_node(json!([upscaled, 0]), target),
    );
    Ok(key)
}

/// `ImageScale` taking `image_link` to exactly `target` with lanczos. A picture a little
/// off the target's shape (a base rounded to the Blueprint's grid, such as 1920 × 1088 for
/// 3840 × 2160) is centre-cropped to it, not stretched.
fn scale_to_size_node(image_link: Value, target: UpscaleTarget) -> Value {
    json!({
        "class_type": "ImageScale",
        "inputs": {
            "image": image_link,
            "upscale_method": "lanczos",
            "width": target.width,
            "height": target.height,
            "crop": "center"
        }
    })
}

/// Insert the upscaler itself (an upscale model, with or without Ultimate SD Upscale,
/// SeedVR2 or SUPIR) reading `image_link`; returns the key of the node whose output 0 is
/// the upscaled image.
fn insert_upscaler(
    obj: &mut Map<String, Value>,
    values: &HashMap<String, Value>,
    opts: &UpscaleCompileOpts,
    image_link: Value,
    recipe: Option<(&ManifestFile, &RecipeWiring)>,
) -> Result<String, String> {
    let first_id = next_node_id(obj, 200);
    match opts.kind {
        upscale::UpscaleKind::Supir => {
            return Ok(insert_supir(obj, first_id, values, opts, image_link))
        }
        upscale::UpscaleKind::Seedvr2 => {
            return Ok(insert_seedvr2(obj, first_id, values, opts, image_link))
        }
        upscale::UpscaleKind::Sr => {}
    }
    let loader_key = first_id.to_string();
    obj.insert(
        loader_key.clone(),
        json!({
            "class_type": "UpscaleModelLoader",
            "inputs": { "model_name": opts.filename }
        }),
    );
    let process_id = next_node_id(obj, first_id + 1);
    if opts.usdu {
        let (manifest, wiring) = recipe.ok_or_else(|| {
            "Ultimate SD Upscale needs the Blueprint that made the image".to_string()
        })?;
        return insert_usdu(
            obj,
            process_id,
            values,
            manifest,
            opts,
            wiring,
            image_link,
            &loader_key,
        );
    }
    let process_key = process_id.to_string();
    obj.insert(
        process_key.clone(),
        json!({
            "class_type": "ImageUpscaleWithModel",
            "inputs": {
                "upscale_model": [loader_key, 0],
                "image": image_link
            }
        }),
    );
    Ok(process_key)
}

/// Point the `SaveImage` at `save_id` at `output_key`'s image.
fn wire_save(obj: &mut Map<String, Value>, save_id: &str, output_key: &str) -> Result<(), String> {
    let save = obj
        .get_mut(save_id)
        .ok_or_else(|| format!("missing SaveImage node {save_id}"))?;
    let inputs = save
        .get_mut("inputs")
        .and_then(|v| v.as_object_mut())
        .ok_or_else(|| format!("SaveImage {save_id} missing inputs"))?;
    inputs.insert("images".into(), json!([output_key, 0]));
    Ok(())
}

/// Adds nodes to a graph at the first free ids from a starting id, in order.
struct NodeIds {
    next: u64,
}

impl NodeIds {
    /// Insert `node` at the next free id; returns its key.
    fn add(&mut self, obj: &mut Map<String, Value>, node: Value) -> String {
        let id = next_node_id(obj, self.next);
        self.next = id + 1;
        let key = id.to_string();
        obj.insert(key.clone(), node);
        key
    }
}

/// `ImageScaleBy` enlarging `image_link` `scale` times with lanczos, the resize both
/// restore models start from.
fn scale_by_node(image_link: Value, scale: u32) -> Value {
    json!({
        "class_type": "ImageScaleBy",
        "inputs": {
            "image": image_link,
            "upscale_method": "lanczos",
            "scale_by": f64::from(scale.max(1))
        }
    })
}

/// Insert SUPIR on ComfyUI's own nodes from `id` on; returns the key of the node whose
/// output 0 is the restored image.
///
/// The shape of ComfyUI's SUPIR template (`utility_image_upscale_supir`): the image is
/// resized, `ModelPatchLoader` loads the SUPIR weights from `model_patches`, `SUPIRApply`
/// patches the SDXL checkpoint with them and the resized image, a sampler draws the image
/// at that size from an empty latent, and `ColorTransfer` matches its colors to the
/// resized image. The template's 10 steps at CFG 1.5 suit its Lightning checkpoint; our
/// RealVisXL V5.0 is a full SDXL model, so it samples longer at a normal CFG.
fn insert_supir(
    obj: &mut Map<String, Value>,
    id: u64,
    values: &HashMap<String, Value>,
    opts: &UpscaleCompileOpts,
    image_link: Value,
) -> String {
    let mut ids = NodeIds { next: id };
    let sdxl = opts
        .companion_filename
        .clone()
        .unwrap_or_else(|| upscale::SUPIR_SDXL_FILENAME.to_string());
    let prompt = str_val(values, "prompt", "");
    let positive = if prompt.is_empty() {
        "high quality, detailed".into()
    } else {
        format!("{prompt}, high quality, detailed")
    };
    let checkpoint = ids.add(
        obj,
        json!({
            "class_type": "CheckpointLoaderSimple",
            "inputs": { "ckpt_name": sdxl }
        }),
    );
    let patch = ids.add(
        obj,
        json!({
            "class_type": "ModelPatchLoader",
            "inputs": { "name": opts.filename }
        }),
    );
    // A 2× pre-resize: SUPIR samples the whole image at once, so 4× is very VRAM-heavy.
    let resized = ids.add(obj, scale_by_node(image_link, opts.scale.clamp(1, 2)));
    let model = ids.add(
        obj,
        json!({
            "class_type": "SUPIRApply",
            "inputs": {
                "model": [checkpoint, 0],
                "model_patch": [patch, 0],
                "vae": [checkpoint, 2],
                "image": [resized, 0],
                // The template's values.
                "strength_start": 1.0,
                "strength_end": 0.9,
                "restore_cfg": 4.0,
                "restore_cfg_s_tmin": 0.05
            }
        }),
    );
    let encode = |text: String| {
        json!({
            "class_type": "CLIPTextEncode",
            "inputs": { "clip": [checkpoint, 1], "text": text }
        })
    };
    let positive = ids.add(obj, encode(positive));
    let negative = ids.add(obj, encode("bad quality, blurry, messy".into()));
    let size = ids.add(
        obj,
        json!({
            "class_type": "GetImageSize",
            "inputs": { "image": [resized, 0] }
        }),
    );
    let latent = ids.add(
        obj,
        json!({
            "class_type": "EmptyLatentImage",
            "inputs": { "width": [size, 0], "height": [size, 1], "batch_size": 1 }
        }),
    );
    let sampled = ids.add(
        obj,
        json!({
            "class_type": "KSampler",
            "inputs": {
                "model": [model, 0],
                "positive": [positive, 0],
                "negative": [negative, 0],
                "latent_image": [latent, 0],
                "seed": i64_val(values, "seed", 0),
                "steps": 20,
                "cfg": 4.0,
                "sampler_name": "dpmpp_2m_sde",
                "scheduler": "karras",
                "denoise": 1.0
            }
        }),
    );
    let decoded = ids.add(
        obj,
        json!({
            "class_type": "VAEDecode",
            "inputs": { "samples": [sampled, 0], "vae": [checkpoint, 2] }
        }),
    );
    ids.add(
        obj,
        json!({
            "class_type": "ColorTransfer",
            "inputs": {
                "image_target": [decoded, 0],
                "image_ref": [resized, 0],
                "method": "mkl_lab",
                "source_stats": "per_frame",
                "strength": 1.0
            }
        }),
    )
}

/// Insert SeedVR2 on ComfyUI's own nodes from `id` on; returns the key of the node whose
/// output 0 is the restored image.
///
/// ComfyUI's SeedVR2 image template (`utility_seedvr2_3b_int8_upscale_image`): the image is
/// resized, padded for the model (`SeedVR2Preprocess`) and encoded with SeedVR2's VAE; the
/// model restores it in one step (euler, simple, CFG 1, denoise 1) conditioned on that
/// latent (`SeedVR2Conditioning`); the result is decoded and cropped back to the resized
/// image (`SeedVR2PostProcessing`, no color correction, as in the template). The template's
/// `ResizeImageMaskNode` "scale by multiplier" (lanczos) is the plain `ImageScaleBy` here.
fn insert_seedvr2(
    obj: &mut Map<String, Value>,
    id: u64,
    values: &HashMap<String, Value>,
    opts: &UpscaleCompileOpts,
    image_link: Value,
) -> String {
    let mut ids = NodeIds { next: id };
    let vae_name = opts
        .companion_filename
        .clone()
        .unwrap_or_else(|| upscale::SEEDVR2_VAE_FILENAME.to_string());
    let model = ids.add(
        obj,
        json!({
            "class_type": "UNETLoader",
            "inputs": { "unet_name": opts.filename, "weight_dtype": "default" }
        }),
    );
    let vae = ids.add(
        obj,
        json!({
            "class_type": "VAELoader",
            "inputs": { "vae_name": vae_name }
        }),
    );
    let resized = ids.add(obj, scale_by_node(image_link, opts.scale));
    let padded = ids.add(
        obj,
        json!({
            "class_type": "SeedVR2Preprocess",
            "inputs": { "resized_images": [resized, 0] }
        }),
    );
    let latent = ids.add(
        obj,
        json!({
            "class_type": "VAEEncode",
            "inputs": { "pixels": [padded, 0], "vae": [vae, 0] }
        }),
    );
    let conditioning = ids.add(
        obj,
        json!({
            "class_type": "SeedVR2Conditioning",
            "inputs": { "model": [model, 0], "vae_conditioning": [latent, 0] }
        }),
    );
    let sampled = ids.add(
        obj,
        json!({
            "class_type": "KSampler",
            "inputs": {
                "model": [model, 0],
                "positive": [conditioning, 0],
                "negative": [conditioning, 1],
                "latent_image": [latent, 0],
                "seed": i64_val(values, "seed", 0),
                "steps": 1,
                "cfg": 1.0,
                "sampler_name": "euler",
                "scheduler": "simple",
                "denoise": 1.0
            }
        }),
    );
    let decoded = ids.add(
        obj,
        json!({
            "class_type": "VAEDecode",
            "inputs": { "samples": [sampled, 0], "vae": [vae, 0] }
        }),
    );
    ids.add(
        obj,
        json!({
            "class_type": "SeedVR2PostProcessing",
            "inputs": {
                "images": [decoded, 0],
                "original_resized_images": [resized, 0],
                "color_correction_method": "none"
            }
        }),
    )
}

/// Insert the Ultimate SD Upscale node at `id` (plus its sigma nodes on the
/// guider path); returns the USDU node key.
#[allow(clippy::too_many_arguments)]
fn insert_usdu(
    obj: &mut Map<String, Value>,
    id: u64,
    values: &HashMap<String, Value>,
    manifest: &ManifestFile,
    opts: &UpscaleCompileOpts,
    wiring: &RecipeWiring,
    image_link: Value,
    loader_key: &str,
) -> Result<String, String> {
    let key = id.to_string();
    let stock = manifest_arch_defaults(manifest);
    // Default: the stock refine steps / denoise, the same values the Studio's Refine menu
    // starts from (`RECIPE_ARCH_DEFAULTS` in the generated bindings).
    let steps = opts.usdu_steps.unwrap_or(i64::from(stock.usdu_steps));
    let denoise = opts.usdu_denoise.unwrap_or(stock.usdu_denoise);
    // The model's native resolution: smaller tiles sample off-distribution and seam.
    let tile = i64::from(stock.size);

    // Inputs both USDU nodes share.
    let mut inputs = json!({
        "image": image_link,
        "vae": [wiring.vae.0, wiring.vae.1],
        "upscale_by": opts.usdu_scale.map_or(USDU_UPSCALE_BY_DEFAULT, f64::from),
        "seed": i64_val(values, "seed", 0),
        "upscale_model": [loader_key, 0],
        "mode_type": "Linear",
        "tile_width": tile,
        "tile_height": tile,
        "mask_blur": 8,
        "tile_padding": 32,
        "seam_fix_mode": "None",
        "seam_fix_denoise": 0.0,
        "seam_fix_width": 64,
        "seam_fix_mask_blur": 8,
        "seam_fix_padding": 16,
        "force_uniform_tiles": true,
        "tiled_decode": false,
        "batch_size": 1
    });
    let fields = inputs
        .as_object_mut()
        .ok_or_else(|| "USDU inputs are not an object".to_string())?;

    let class_type = match &wiring.sampling {
        UsduSampling::KSampler {
            model_from,
            positive,
            negative,
        } => {
            let model = link_from_input(obj, model_from.0, model_from.1)?;
            // Guidance-distilled archs (Flux.1) bake guidance into conditioning;
            // real CFG must stay 1.
            let cfg = if stock.guidance.is_some() {
                1.0
            } else {
                cfg_val(manifest, values)
            };
            fields.insert("model".into(), json!([model.0, model.1]));
            fields.insert("positive".into(), json!([positive.0, positive.1]));
            fields.insert("negative".into(), json!([negative.0, negative.1]));
            fields.insert("steps".into(), json!(steps));
            fields.insert("cfg".into(), json!(cfg));
            fields.insert("sampler_name".into(), json!(sampler_name(manifest, values)));
            fields.insert("scheduler".into(), json!(scheduler_name(manifest, values)));
            fields.insert("denoise".into(), json!(denoise));
            "UltimateSDUpscale"
        }
        UsduSampling::Guider(g) => {
            // The guider node samples whatever sigmas it gets, as-is. Give it the
            // low-noise tail of a tile-sized schedule so each tile is refined,
            // not redrawn from pure noise.
            let mut scheduler = obj.get(g.scheduler_id).cloned().ok_or_else(|| {
                format!(
                    "missing scheduler node {} for upscale wiring",
                    g.scheduler_id
                )
            })?;
            let sched_inputs = scheduler
                .get_mut("inputs")
                .and_then(|v| v.as_object_mut())
                .ok_or_else(|| format!("scheduler {} missing inputs", g.scheduler_id))?;
            sched_inputs.insert(
                "steps".into(),
                json!(denoise_schedule_steps(steps, denoise)),
            );
            sched_inputs.insert("width".into(), json!(tile));
            sched_inputs.insert("height".into(), json!(tile));

            let sched_id = next_node_id(obj, id + 1);
            let split_id = next_node_id(obj, sched_id + 1);
            let sched_key = sched_id.to_string();
            let split_key = split_id.to_string();
            obj.insert(sched_key.clone(), scheduler);
            obj.insert(
                split_key.clone(),
                json!({
                    "class_type": "SplitSigmasDenoise",
                    "inputs": {
                        "sigmas": [sched_key, 0],
                        "denoise": denoise
                    }
                }),
            );

            fields.insert("guider".into(), json!([g.guider.0, g.guider.1]));
            fields.insert("sampler".into(), json!([g.sampler.0, g.sampler.1]));
            // Output 1 = low_sigmas.
            fields.insert("sigmas".into(), json!([split_key, 1]));
            "UltimateSDUpscaleGuider"
        }
    };

    obj.insert(
        key.clone(),
        json!({ "class_type": class_type, "inputs": inputs }),
    );
    Ok(key)
}

/// The steps every arch compiler ends with, in order: give an inpaint's empty latent the
/// size its region is sampled at, steer the sampler with the job's ControlNet image and
/// start from its img2img image (when it has them; ControlNet first, as img2img replaces the
/// empty latent it reads the size from), chain the LoRA stack after the loaders, add the
/// upscale tail, put `DifferentialDiffusion` on an inpaint's `KSampler` model (after the
/// LoRAs it wraps; the upscale tail keeps the plain model), patch the model with a Fun
/// ControlNet (Z-Image's way, for the same reasons), carry the job's style reference
/// into the sampler (after the LoRAs it patches, and after the upscale tail, which keeps the
/// plain model and conditioning), and last add an edit's picture to the sampler's
/// conditioning (after the upscale tail for the same reason).
pub(crate) fn finish_recipe(
    graph: Value,
    values: &HashMap<String, Value>,
    manifest: &ManifestFile,
    loras: LoraWiring<'_>,
    wiring: RecipeWiring,
) -> Result<Value, String> {
    let arch = RecipeArch::parse(&manifest.arch)
        .ok_or_else(|| format!("unsupported arch '{}'", manifest.arch))?;
    let profile = arch_profile(arch);
    let graph = fit_job_to_inpaint(graph, values, &wiring)?;
    let (graph, control_patch) = finish_with_controlnet(graph, values, &profile, &wiring)?;
    let graph = finish_with_img2img(graph, values, &wiring)?;
    let graph = finish_with_loras(graph, values, &loras)?;
    let graph = finish_with_upscale(graph, values, manifest, &wiring)?;
    let graph = finish_with_differential_diffusion(graph, values, &wiring)?;
    let graph = finish_with_control_patch(graph, control_patch, &wiring)?;
    let graph = finish_with_layout(graph, values, manifest, &profile, &wiring)?;
    let graph = finish_with_style_reference(graph, values, &profile, &wiring)?;
    finish_with_edit(graph, values, &manifest.flow_type, &profile, &wiring)
}
