//! One row per recipe arch (model family): what the compiler, the LoRA matcher, Prompt
//! Tools and the Creator know about it. Stock generate settings sit beside it in
//! [`super::defaults::arch_defaults`]. `bun run ipc:types` writes every row to the
//! TypeScript bindings as `RECIPE_ARCH_PROFILES`, so the frontend never keeps a copy.

use crate::blueprints::ManifestFile;
use crate::prompt_tools::PromptTarget;
use crate::recipe::{
    ArchControlNet, ControlNetMethod, EditMethod, LayoutMethod, RecipeArch, StyleReference,
};
use serde::Serialize;
use serde_json::Value;
use specta::Type;

/// One model a Blueprint of this arch downloads, as the Creator shows it. The compiler
/// looks each one up by `role`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ArchModelSlot {
    /// Role the compiler finds the model by (`unet`, `checkpoint`, `vae`, …).
    pub role: &'static str,
    /// ComfyUI models folder the file goes in.
    pub path: &'static str,
    /// Name shown in the Creator.
    pub label: &'static str,
    /// Whether a Blueprint must have this model to compile.
    pub required: bool,
    /// Stock companion file the Creator prefills; `None` when the user picks it.
    pub default_url: Option<&'static str>,
    /// Filename the stock download is saved under, when it must not be the last part of
    /// `default_url` because another file already has that name (FLUX 3's VAE is called
    /// `flux2-vae.safetensors` upstream, but it is not Flux.2's). `None`: the URL's name.
    pub default_filename: Option<&'static str>,
}

/// What a Blueprint of this arch can do. The Creator writes these into new Blueprints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ArchCapabilities {
    /// The graph can take a text negative (used when CFG > 1).
    pub negative: bool,
    /// The graph can take a LoRA stack.
    pub loras: bool,
}

/// Arch-specific graph settings. Each field is the manifest `defaults` key of the same
/// name (`clipType`, `auraShift`, …): a Blueprint's own value wins, else the compiler
/// uses this one, and the Creator writes every set field into new Blueprints. `None`
/// means the arch's graph has no such setting.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ArchTuning {
    /// `CLIPLoader` type.
    pub clip_type: Option<&'static str>,
    /// `UNETLoader` weight dtype.
    pub weight_dtype: Option<&'static str>,
    /// `ModelSamplingAuraFlow` shift.
    pub aura_shift: Option<f64>,
    /// `ModelSamplingSD3` shift.
    pub sd3_shift: Option<f64>,
    /// `ModelSamplingFlux` max shift.
    pub max_shift: Option<f64>,
    /// `ModelSamplingFlux` base shift.
    pub base_shift: Option<f64>,
    /// Ideogram 4 scheduler `mu`.
    pub mu: Option<f64>,
    /// Ideogram 4 scheduler `std`.
    pub std: Option<f64>,
    /// Ideogram 4 scheduler `alpha`: how far the schedule shifts with the picture's size
    /// (Ideogram 4.6's 0.25; Ideogram 4 leaves it at the node's own 0.5).
    pub alpha: Option<f64>,
    /// Ideogram 4 `DualModelGuider` late-step CFG.
    pub cfg_override: Option<f64>,
    /// Where the late-step CFG starts (fraction of the schedule).
    pub cfg_override_start: Option<f64>,
    /// Where the late-step CFG ends (fraction of the schedule).
    pub cfg_override_end: Option<f64>,
    /// `SkipLayerGuidanceDiTSimple` layers left out of the negative pass (MOSS-Image's
    /// "22").
    pub skip_layers: Option<&'static str>,
    /// Where the skipped layers start (fraction of the schedule).
    pub skip_layers_start: Option<f64>,
    /// Where the skipped layers end (fraction of the schedule).
    pub skip_layers_end: Option<f64>,
    /// `QwenImage21Cache` device: where Qwen-Image 2.1 keeps its prompt cache.
    pub cache_device: Option<&'static str>,
    /// `QwenImage21Cache` dtype: the precision that cache is kept at.
    pub cache_dtype: Option<&'static str>,
}

/// No arch-specific settings.
const NO_TUNING: ArchTuning = ArchTuning {
    clip_type: None,
    weight_dtype: None,
    aura_shift: None,
    sd3_shift: None,
    max_shift: None,
    base_shift: None,
    mu: None,
    std: None,
    alpha: None,
    cfg_override: None,
    cfg_override_start: None,
    cfg_override_end: None,
    skip_layers: None,
    skip_layers_start: None,
    skip_layers_end: None,
    cache_device: None,
    cache_dtype: None,
};

/// A model of the same arch that samples differently, picked by one manifest
/// `defaults` entry (`{ "fluxVariant": "schnell" }`, `{ "flux2Variant": "klein" }`).
/// Everything not set here comes from its arch's profile and stock settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ArchVariant {
    /// Manifest `defaults` key that marks the variant.
    pub key: &'static str,
    /// Value of `key` that picks this variant.
    pub value: &'static str,
    /// Name shown in the Creator's Architecture picker.
    pub label: &'static str,
    /// Shown under the picker: when to pick this variant.
    pub hint: Option<&'static str>,
    /// Stock sampling steps, in place of the arch's.
    pub steps: u32,
    /// Whether the graph has the arch's distilled-guidance input. `false` drops it
    /// (and the shift node that goes with it), as Flux.1 Schnell's template does.
    pub guidance: bool,
    /// Models a Blueprint of this variant has, in place of the arch's, with the same
    /// roles; `None` keeps the arch's. Flux.2 [klein] reads the smaller Qwen 3 4B text
    /// encoder instead of Flux.2 Dev's Mistral.
    pub slots: Option<&'static [ArchModelSlot]>,
    /// What new Blueprints of this variant can do, in place of the arch's; `None` keeps
    /// the arch's. Flux.2 Dev's LoRAs don't fit Flux.2 [klein], so it takes none.
    pub capabilities: Option<ArchCapabilities>,
}

/// Everything the app knows about one recipe arch, apart from its stock settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ArchProfile {
    /// Display name ("Flux.1").
    pub label: &'static str,
    /// Shown under the Creator's Architecture picker: when to pick this arch.
    pub hint: Option<&'static str>,
    /// Shown above the Creator's model slots: what the default downloads need.
    pub models_hint: Option<&'static str>,
    /// Models a Blueprint of this arch has, in the order the Creator shows them.
    pub slots: &'static [ArchModelSlot],
    /// What new Blueprints of this arch can do.
    pub capabilities: ArchCapabilities,
    /// The arch whose LoRA files this one loads. Archs with the same family share
    /// LoRAs: Pony and Illustrious are SDXL finetunes, so an `sdxl` LoRA variant runs
    /// on them when a pack has no variant of their own.
    pub lora_family: RecipeArch,
    /// The arch whose ControlNet models this one runs and the way its graph runs them
    /// (`ControlNetApplyAdvanced`, or Z-Image's Fun model patch), or `None` when the graph
    /// takes no ControlNet. Like LoRAs, Pony and Illustrious run SDXL ControlNets.
    pub controlnet: Option<ArchControlNet>,
    /// The ways the graph takes a style reference (a picture whose look the image follows),
    /// the one a request gets when it names none first; empty when it takes none. SD 1.5 and
    /// the SDXL family run an IP-Adapter, Flux.1 runs Flux Redux or USO, Krea 2 its style
    /// reference LoRA.
    pub style_references: &'static [StyleReference],
    /// The graph can repaint part of a start image: under a painted mask, or in an
    /// outpaint's new border (`InpaintModelConditioning` on a `KSampler`,
    /// `SetLatentNoiseMask` on custom sampling). `false` hides Inpaint in the Studio.
    pub inpaint: bool,
    /// How the graph edits a picture from the prompt's words ("make the sky purple"), or
    /// `None` when it can't: an edit job on such an arch is refused, and the Studio offers
    /// no Edit mode. Flux.2 adds the picture to its conditioning (`ReferenceLatent`), FLUX 3
    /// to both conditionings and the latent it samples from (`ReferenceMultiLatent`), Qwen
    /// Image re-encodes the prompt with the picture (`TextEncodeQwenImageEditPlus`), and
    /// Ideogram 4.6 adds it at its own size and puts back what the edit didn't change
    /// (`Ideogram46Snapback`).
    pub edit: Option<EditMethod>,
    /// Only Blueprints made to edit (`flowType` `edit`) can edit: the arch's way of editing
    /// needs a model trained for it. Qwen-Image-Edit 2511 is one; Qwen Image 2512, a
    /// text-to-image model of the same arch, is not, so its Blueprints offer no Edit mode.
    pub edit_needs_edit_flow: bool,
    /// How the graph places labelled things where the user drew boxes ("a red car" here),
    /// or `None` when it can't: a job with a layout on such an arch is refused, and the Studio
    /// offers no Layout control. FLUX 3 appends a layout table to its prompt
    /// (`CreateBoundingBoxes` -> `Flux3LayoutPrompt`).
    pub layout: Option<LayoutMethod>,
    /// Prompt dialect Prompt Tools write for this arch on "Auto".
    pub prompt_target: PromptTarget,
    /// The graph samples with a named ComfyUI scheduler (`KSampler`'s `scheduler`).
    /// Flux.2 and Ideogram 4 use their own scheduler node, so a Scheduler pick would
    /// do nothing there.
    pub named_scheduler: bool,
    /// The graph samples with a CFG scale (a `KSampler`'s or a guider's `cfg`). `false` for
    /// a model with no CFG at all: Ideogram 4.6 takes one pass per step through a
    /// `BasicGuider`, so the Studio and the Creator show no CFG control for it. Guidance
    /// archs (Flux) show Guidance in CFG's place whatever this says.
    pub has_cfg: bool,
    /// Checkpoint graphs: skip CLIP's last layer (`CLIPSetLastLayer` −2).
    pub clip_skip: bool,
    /// Checkpoint graphs: sample as v-prediction with zero terminal SNR.
    pub v_prediction: bool,
    /// Arch-specific graph settings.
    pub tuning: ArchTuning,
    /// Variants picked by a manifest `defaults` entry (Flux.1 Schnell, Flux.2 [klein]).
    pub variants: &'static [ArchVariant],
}

const UNET: ArchModelSlot = ArchModelSlot {
    role: "unet",
    path: "diffusion_models",
    label: "Diffusion model",
    required: true,
    default_url: None,
    default_filename: None,
};

const CHECKPOINT: ArchModelSlot = ArchModelSlot {
    role: "checkpoint",
    path: "checkpoints",
    label: "Checkpoint",
    required: true,
    default_url: None,
    default_filename: None,
};

const OPTIONAL_VAE: ArchModelSlot = ArchModelSlot {
    role: "vae",
    path: "vae",
    label: "VAE (optional)",
    required: false,
    default_url: None,
    default_filename: None,
};

/// A required text encoder in `text_encoders`.
const fn text_encoder(role: &'static str, label: &'static str, url: &'static str) -> ArchModelSlot {
    ArchModelSlot {
        role,
        path: "text_encoders",
        label,
        required: true,
        default_url: Some(url),
        default_filename: None,
    }
}

/// A required VAE with a stock download.
const fn vae(label: &'static str, url: &'static str) -> ArchModelSlot {
    ArchModelSlot {
        role: "vae",
        path: "vae",
        label,
        required: true,
        default_url: Some(url),
        default_filename: None,
    }
}

/// A required diffusion model with a stock download.
const fn unet(role: &'static str, label: &'static str, url: &'static str) -> ArchModelSlot {
    ArchModelSlot {
        role,
        path: "diffusion_models",
        label,
        required: true,
        default_url: Some(url),
        default_filename: None,
    }
}

const FLUX_AE: &str = "https://huggingface.co/Comfy-Org/Lumina-Image-2/resolve/5b072540ef86570fecb8249c505f23d5bdeb88cd/split_files/vae/ae.safetensors";
/// The full Flux.2 VAE that Flux.2 [klein] and Ideogram 4 share: one source for one file.
const FLUX2_VAE: &str =
    "https://huggingface.co/Comfy-Org/Flux-2-Dev/resolve/9630c1b4b6e690497ae0c19bb6b1b35d4ebedcb7/split_files/vae/flux2-vae.safetensors";
/// Black Forest Labs' Flux.2 VAE with its full encoder and a small decoder (Apache-2.0,
/// 0.25 GB), which the official `image_flux2` template loads: it decodes about 1.4x faster
/// in about 1.4x less VRAM, with almost identical pictures. The full encoder keeps Edit's
/// `VAEEncode` as it was. Flux.2 Dev's stock VAE.
const FLUX2_SMALL_DECODER_VAE: &str =
    "https://huggingface.co/black-forest-labs/FLUX.2-small-decoder/resolve/a3efc24f613ef42d9428af62fdbd6f5fd8856c4a/full_encoder_small_decoder.safetensors";
/// The Qwen 3 4B text encoder Z-Image and Flux.2 [klein] share: one source for one file.
const QWEN3_4B: &str = "https://huggingface.co/Comfy-Org/Z-Image-Turbo/resolve/6fc90a3b1b653e935a0d175e260736de25b84df5/split_files/text_encoders/qwen_3_4b.safetensors";
/// A file in Black Forest Labs' gated (approved at once) FLUX 3 Image Klein repo for
/// ComfyUI, at the commit the Official Blueprint pins.
macro_rules! flux3_file {
    ($path:literal) => {
        concat!(
            "https://huggingface.co/black-forest-labs/flux-3-image-klein-comfy/resolve/09192d1abae1e57e1a2fcbc5b701cd1d9e2abd51/",
            $path
        )
    };
}
/// FLUX 3 Image Klein's Qwen3-VL 4B text encoder (bf16, which runs on every card). Not Krea
/// 2's bf16 copy: same upstream name, other bytes.
const FLUX3_TEXT_ENCODER: &str = flux3_file!("text_encoders/qwen3vl_4b_bf16.safetensors");
/// The name FLUX 3's bf16 text encoder is saved under, so it never replaces Krea 2's file of
/// the same upstream name.
const FLUX3_TEXT_ENCODER_FILENAME: &str = "qwen3vl_4b_flux3_bf16.safetensors";
/// FLUX 3 Image Klein's VAE. Upstream calls it `flux2-vae.safetensors`, but it is not the
/// Flux.2 VAE that Flux.2 [klein] and Ideogram 4 save under that name.
const FLUX3_VAE: &str = flux3_file!("vae/flux2-vae.safetensors");
/// The name FLUX 3's VAE is saved under, so it and Flux.2's `flux2-vae.safetensors` never
/// overwrite each other in the models folder.
const FLUX3_VAE_FILENAME: &str = "flux3-vae.safetensors";
/// Qwen3.5 9B in bf16, from the repo and at the commit the Prompt Tools 9B (its int8 copy,
/// `prompt_tools::PromptToolsModelId::Qwen9B`) downloads from. MOSS-Image's text encoder:
/// bf16 runs on every card.
const QWEN35_9B_BF16: &str = "https://huggingface.co/Comfy-Org/Qwen3.5/resolve/a3f61d217d07c6936174625ce5d06e6079e9393e/text_encoders/qwen3.5_9b_bf16.safetensors";
/// The small-decoder Flux.2 VAE that Comfy-Org's MOSS-Image template loads (0.25 GB). Not
/// Black Forest Labs' `full_encoder_small_decoder` (other bytes) and not the full `flux2-vae`.
const MOSS_VAE: &str = "https://huggingface.co/Comfy-Org/MOSS-Image/resolve/2929efe3cdd506c0a430bcfca70a9a8d805cc095/vae/flux2-vae_small.safetensors";
/// ERNIE-Image's Ministral 3 3B text encoder.
const ERNIE_TEXT_ENCODER: &str = "https://huggingface.co/Comfy-Org/ERNIE-Image/resolve/50509a88bc4fb9e89583a98605f4c81dc221eb8c/text_encoders/ministral-3-3b.safetensors";
/// A file in Comfy-Org's Qwen-Image 2.1 repo (Qwen Research License: non-commercial), at the
/// commit the Official Blueprint pins.
macro_rules! qwen_image21_file {
    ($path:literal) => {
        concat!(
            "https://huggingface.co/Comfy-Org/Qwen-Image-2.1/resolve/aacf31a6d48e707f352ecba714cee0680da3479b/",
            $path
        )
    };
}
/// Ideogram 4.6 dev's int8 diffusion model for ComfyUI, from Ideogram's own gated (approved
/// at once) repo at the commit the Official Blueprint pins.
const IDEOGRAM46_UNET: &str = "https://huggingface.co/ideogram-ai/Ideogram-4.6-dev-Comfy/resolve/d93b2476272e07ca999f8931ed950b7d8691c2ac/diffusion_models/ideogram_4.6_int8_convrot.safetensors";
const QWEN_VAE: &str = "https://huggingface.co/Comfy-Org/Qwen-Image/resolve/1f12b17be14c89b026c51a91d67c32f84bb047bc/split_files/vae/qwen_image_vae.safetensors";
const T5XXL_FP16: &str =
    "https://huggingface.co/comfyanonymous/flux_text_encoders/resolve/6af2a98e3f615bdfa612fbd85da93d1ed5f69ef5/t5xxl_fp16.safetensors";
/// The fp8 T5-XXL the Flux.1, SD 3.5 and Chroma Blueprints share (half the size of fp16).
const T5XXL_FP8_SCALED: &str =
    "https://huggingface.co/comfyanonymous/flux_text_encoders/resolve/6af2a98e3f615bdfa612fbd85da93d1ed5f69ef5/t5xxl_fp8_e4m3fn_scaled.safetensors";
const CLIP_L: &str =
    "https://huggingface.co/comfyanonymous/flux_text_encoders/resolve/6af2a98e3f615bdfa612fbd85da93d1ed5f69ef5/clip_l.safetensors";

/// `family`'s ControlNets, run with `ControlNetLoader` + `ControlNetApplyAdvanced`.
const fn applies_advanced(family: RecipeArch) -> Option<ArchControlNet> {
    Some(ArchControlNet {
        family,
        method: ControlNetMethod::ApplyAdvanced,
    })
}

const BOTH: ArchCapabilities = ArchCapabilities {
    negative: true,
    loras: true,
};
const LORAS_ONLY: ArchCapabilities = ArchCapabilities {
    negative: false,
    loras: true,
};

/// Flux.1 Schnell: timestep-distilled without a guidance input, sampled at the model's
/// own shift in about four steps (official `flux_schnell` template: no `FluxGuidance`,
/// no `ModelSamplingFlux`).
const FLUX_VARIANTS: &[ArchVariant] = &[ArchVariant {
    key: "fluxVariant",
    value: "schnell",
    label: "Flux.1 Schnell",
    hint: Some("The fast, freely licensed Flux: about 4 steps and no guidance. For Dev-style models, pick Flux.1."),
    steps: 4,
    guidance: false,
    slots: None,
    capabilities: None,
}];

/// Flux.2 [klein] 4B: step-distilled without a guidance input, sampled through a
/// `CFGGuider` at CFG 1 in four steps (the distilled subgraph of the official
/// `image_flux2_klein_text_to_image` template). Same graph as Flux.2 Dev, but Z-Image's
/// Qwen 3 4B text encoder and the full Flux.2 VAE (Ideogram 4's), and Dev's LoRAs don't fit
/// it.
const FLUX2_VARIANTS: &[ArchVariant] = &[ArchVariant {
    key: "flux2Variant",
    value: "klein",
    label: "Flux.2 [klein]",
    hint: Some("The small, fast Flux.2 that allows commercial use: 4 steps, no guidance, and Z-Image's text encoder. Flux.2 Dev LoRAs don't work on it. For Flux.2 Dev, pick Flux.2."),
    steps: 4,
    guidance: false,
    slots: Some(const { &[
        UNET,
        text_encoder("clip", "Text encoder (shared with Z-Image)", QWEN3_4B),
        vae("VAE (shared with Ideogram 4)", FLUX2_VAE),
    ] }),
    capabilities: Some(ArchCapabilities {
        negative: false,
        loras: false,
    }),
}];

/// The profile row for `arch`.
pub fn arch_profile(arch: RecipeArch) -> ArchProfile {
    let base = ArchProfile {
        label: "",
        hint: None,
        models_hint: None,
        slots: &[],
        capabilities: BOTH,
        lora_family: arch,
        controlnet: None,
        style_references: &[],
        // Every graph's sampler starts from a latent the mask can go on (see
        // `recipe::inpaint`), so every arch inpaints unless its row says otherwise.
        inpaint: true,
        edit: None,
        edit_needs_edit_flow: false,
        layout: None,
        prompt_target: PromptTarget::StableDiffusion,
        named_scheduler: true,
        has_cfg: true,
        clip_skip: false,
        v_prediction: false,
        tuning: NO_TUNING,
        variants: &[],
    };
    match arch {
        RecipeArch::ZImage => ArchProfile {
            label: "Z-Image",
            slots: const { &[
                UNET,
                text_encoder("text_encoder", "Text encoder", QWEN3_4B),
                vae("VAE", FLUX_AE),
            ] },
            capabilities: LORAS_ONLY,
            controlnet: Some(ArchControlNet {
                family: RecipeArch::ZImage,
                method: ControlNetMethod::FunModelPatch,
            }),
            prompt_target: PromptTarget::ZImageKrea,
            tuning: ArchTuning {
                clip_type: Some("lumina2"),
                weight_dtype: Some("default"),
                aura_shift: Some(3.0),
                ..NO_TUNING
            },
            ..base
        },
        RecipeArch::Krea2 => ArchProfile {
            label: "Krea 2",
            slots: const { &[
                UNET,
                text_encoder(
                    "text_encoder",
                    "Text encoder",
                    "https://huggingface.co/Comfy-Org/Krea-2/resolve/588feaf955b08b9ac4723eeb751752ab045dba71/text_encoders/qwen3vl_4b_fp8_scaled.safetensors",
                ),
                vae("VAE", QWEN_VAE),
            ] },
            capabilities: LORAS_ONLY,
            style_references: &[StyleReference::Krea2StyleLora],
            prompt_target: PromptTarget::ZImageKrea,
            tuning: ArchTuning {
                clip_type: Some("krea2"),
                weight_dtype: Some("default"),
                ..NO_TUNING
            },
            ..base
        },
        RecipeArch::Flux => ArchProfile {
            label: "Flux.1",
            slots: const { &[
                UNET,
                text_encoder("t5", "T5 text encoder", T5XXL_FP16),
                text_encoder("clip_l", "CLIP-L", CLIP_L),
                vae("VAE", FLUX_AE),
            ] },
            capabilities: LORAS_ONLY,
            controlnet: applies_advanced(RecipeArch::Flux),
            style_references: &[StyleReference::FluxRedux, StyleReference::FluxUso],
            prompt_target: PromptTarget::Flux,
            tuning: ArchTuning {
                weight_dtype: Some("default"),
                max_shift: Some(1.15),
                base_shift: Some(0.5),
                ..NO_TUNING
            },
            variants: FLUX_VARIANTS,
            ..base
        },
        RecipeArch::Flux2 => ArchProfile {
            label: "Flux.2",
            slots: const { &[
                UNET,
                text_encoder(
                    "clip",
                    "Text encoder",
                    "https://huggingface.co/Comfy-Org/Flux-2-Dev/resolve/9630c1b4b6e690497ae0c19bb6b1b35d4ebedcb7/split_files/text_encoders/mistral_3_small_flux2_bf16.safetensors",
                ),
                vae("VAE", FLUX2_SMALL_DECODER_VAE),
            ] },
            capabilities: LORAS_ONLY,
            edit: Some(EditMethod::ReferenceLatent),
            prompt_target: PromptTarget::Flux,
            named_scheduler: false,
            tuning: ArchTuning {
                weight_dtype: Some("default"),
                ..NO_TUNING
            },
            variants: FLUX2_VARIANTS,
            ..base
        },
        RecipeArch::Flux3 => ArchProfile {
            label: "FLUX 3",
            hint: Some("Black Forest Labs' FLUX 3 Image Klein. The distilled model takes 16 steps at CFG 1, the Base model about 50 steps at CFG 3.5. It can edit pictures from your words."),
            models_hint: Some("The default text encoder and VAE come from Black Forest Labs' gated Hugging Face repo, which approves access at once. Accept the license on Hugging Face, then add a Hugging Face token in Settings before installing."),
            slots: const { &[
                UNET,
                ArchModelSlot {
                    default_filename: Some(FLUX3_TEXT_ENCODER_FILENAME),
                    ..text_encoder("text_encoder", "Text encoder", FLUX3_TEXT_ENCODER)
                },
                ArchModelSlot {
                    default_filename: Some(FLUX3_VAE_FILENAME),
                    ..vae("VAE", FLUX3_VAE)
                },
            ] },
            capabilities: LORAS_ONLY,
            edit: Some(EditMethod::ReferenceMultiLatent),
            layout: Some(LayoutMethod::Flux3LayoutPrompt),
            prompt_target: PromptTarget::Flux,
            tuning: ArchTuning {
                clip_type: Some("flux3"),
                weight_dtype: Some("default"),
                ..NO_TUNING
            },
            ..base
        },
        RecipeArch::Ideogram4 => ArchProfile {
            label: "Ideogram 4",
            slots: const { &[
                unet(
                    "unet",
                    "Diffusion model",
                    "https://huggingface.co/Comfy-Org/Ideogram-4/resolve/2aa6c75ce6d5fabded0ca4d0f76abbfaf8edc87d/diffusion_models/ideogram4_fp8_scaled.safetensors",
                ),
                unet(
                    "unet_uncond",
                    "Unconditional diffusion model",
                    "https://huggingface.co/Comfy-Org/Ideogram-4/resolve/2aa6c75ce6d5fabded0ca4d0f76abbfaf8edc87d/diffusion_models/ideogram4_unconditional_fp8_scaled.safetensors",
                ),
                text_encoder(
                    "text_encoder",
                    "Text encoder",
                    "https://huggingface.co/Comfy-Org/Ideogram-4/resolve/2aa6c75ce6d5fabded0ca4d0f76abbfaf8edc87d/text_encoders/qwen3vl_8b_fp8_scaled.safetensors",
                ),
                // Same bytes as Flux.2 [klein]'s: not Ideogram-4's similarly named file,
                // which has another size and hash and would overwrite (and break) klein's.
                vae("VAE (shared with Flux.2 [klein])", FLUX2_VAE),
            ] },
            capabilities: LORAS_ONLY,
            prompt_target: PromptTarget::Ideogram,
            named_scheduler: false,
            tuning: ArchTuning {
                weight_dtype: Some("default"),
                // The template's "Default" preset (20 steps): mu 0.0, std 1.75. The
                // scheduler node's own widget says 0.5, but the template feeds it from
                // the preset, so that widget value is never used.
                mu: Some(0.0),
                std: Some(1.75),
                cfg_override: Some(3.0),
                cfg_override_start: Some(0.7),
                cfg_override_end: Some(1.0),
                ..NO_TUNING
            },
            ..base
        },
        // Not a variant of Ideogram 4: one diffusion model, no CFG, and another text encoder.
        RecipeArch::Ideogram46 => ArchProfile {
            label: "Ideogram 4.6",
            hint: Some("Ideogram 4.6 dev: readable text in pictures in 12 steps, with no CFG. Free for commercial use only while your yearly revenue is under US$1M. For Ideogram 4's files, pick Ideogram 4."),
            models_hint: Some("The default diffusion model comes from Ideogram's gated Hugging Face repo, which approves access at once. Accept the license on Hugging Face, then add a Hugging Face token in Settings before installing."),
            slots: const { &[
                unet("unet", "Diffusion model", IDEOGRAM46_UNET),
                // The very file (link and hash) Qwen Image 2.1 downloads on NVIDIA cards.
                text_encoder(
                    "text_encoder",
                    "Text encoder (Qwen3-VL 8B)",
                    qwen_image21_file!("text_encoders/qwen3vl_8b_int8_convrot.safetensors"),
                ),
                vae("VAE (shared with Ideogram 4)", FLUX2_VAE),
            ] },
            capabilities: LORAS_ONLY,
            prompt_target: PromptTarget::Ideogram,
            named_scheduler: false,
            has_cfg: false,
            // The template's "Ideogram 4.6: Image Edit": the same model edits.
            edit: Some(EditMethod::ReferenceMultiLatentSnapback),
            tuning: ArchTuning {
                clip_type: Some("ideogram4"),
                weight_dtype: Some("default"),
                // The template's Ideogram 4 Scheduler, with the 4.6 numbers its tooltips give.
                mu: Some(1.25),
                std: Some(2.25),
                alpha: Some(0.25),
                ..NO_TUNING
            },
            ..base
        },
        RecipeArch::Sdxl => ArchProfile {
            label: "SDXL",
            slots: const { &[CHECKPOINT, OPTIONAL_VAE] },
            controlnet: applies_advanced(RecipeArch::Sdxl),
            style_references: &[StyleReference::IpAdapterSdxl],
            ..base
        },
        RecipeArch::Sd15 => ArchProfile {
            label: "SD 1.5",
            slots: const { &[CHECKPOINT, OPTIONAL_VAE] },
            controlnet: applies_advanced(RecipeArch::Sd15),
            style_references: &[StyleReference::IpAdapterSd15],
            ..base
        },
        RecipeArch::Pony => ArchProfile {
            label: "Pony",
            slots: const { &[
                ArchModelSlot {
                    default_url: Some("https://huggingface.co/LyliaEngine/Pony_Diffusion_V6_XL/resolve/14885f1c01d7723bcbf676773def286c1fd733bc/ponyDiffusionV6XL_v6StartWithThisOne.safetensors"),
                    ..CHECKPOINT
                },
                ArchModelSlot {
                    default_url: Some("https://huggingface.co/stabilityai/sdxl-vae/resolve/6f5909a7e596173e25d4e97b07fd19cdf9611c76/sdxl_vae.safetensors"),
                    ..OPTIONAL_VAE
                },
            ] },
            lora_family: RecipeArch::Sdxl,
            controlnet: applies_advanced(RecipeArch::Sdxl),
            style_references: &[StyleReference::IpAdapterSdxl],
            clip_skip: true,
            ..base
        },
        RecipeArch::QwenImage => ArchProfile {
            label: "Qwen Image",
            slots: const { &[
                unet(
                    "unet",
                    "Diffusion model",
                    "https://huggingface.co/Comfy-Org/Qwen-Image/resolve/1f12b17be14c89b026c51a91d67c32f84bb047bc/split_files/diffusion_models/qwen_image_fp8_e4m3fn.safetensors",
                ),
                text_encoder(
                    "text_encoder",
                    "Text encoder",
                    "https://huggingface.co/Comfy-Org/Qwen-Image/resolve/1f12b17be14c89b026c51a91d67c32f84bb047bc/split_files/text_encoders/qwen_2.5_vl_7b_fp8_scaled.safetensors",
                ),
                vae("VAE", QWEN_VAE),
            ] },
            controlnet: applies_advanced(RecipeArch::QwenImage),
            // Qwen-Image-Edit 2511 edits; Qwen Image 2512 can't, so only edit Blueprints do.
            edit: Some(EditMethod::QwenImageEditPlus),
            edit_needs_edit_flow: true,
            prompt_target: PromptTarget::QwenImage,
            tuning: ArchTuning {
                clip_type: Some("qwen_image"),
                weight_dtype: Some("default"),
                aura_shift: Some(3.1),
                ..NO_TUNING
            },
            ..base
        },
        // `illustrious` always samples as v-pred: say so, or eps Illustrious
        // checkpoints get picked here and come out washed out.
        RecipeArch::Illustrious => ArchProfile {
            label: "Illustrious (v-pred)",
            hint: Some("For v-prediction checkpoints such as NoobAI v-pred. For a regular (eps) Illustrious checkpoint, pick SDXL instead, or images come out washed out."),
            slots: const { &[CHECKPOINT, OPTIONAL_VAE] },
            lora_family: RecipeArch::Sdxl,
            controlnet: applies_advanced(RecipeArch::Sdxl),
            style_references: &[StyleReference::IpAdapterSdxl],
            clip_skip: true,
            v_prediction: true,
            ..base
        },
        RecipeArch::Sd35 => ArchProfile {
            label: "SD 3.5",
            models_hint: Some("The default checkpoint and CLIP-G come from Stability AI's gated Hugging Face repo. Accept the license on Hugging Face, then add a Hugging Face token in Settings before installing."),
            slots: const { &[
                ArchModelSlot {
                    default_url: Some("https://huggingface.co/stabilityai/stable-diffusion-3.5-large/resolve/ceddf0a7fdf2064ea28e2213e3b84e4afa170a0f/sd3.5_large.safetensors"),
                    ..CHECKPOINT
                },
                text_encoder("clip_l", "CLIP-L", CLIP_L),
                text_encoder(
                    "clip_g",
                    "CLIP-G",
                    "https://huggingface.co/stabilityai/stable-diffusion-3.5-large/resolve/ceddf0a7fdf2064ea28e2213e3b84e4afa170a0f/text_encoders/clip_g.safetensors",
                ),
                text_encoder("t5", "T5-XXL", T5XXL_FP8_SCALED),
            ] },
            // No ControlNet: the catalog's SD 3.5 ones went with the SD 3.5 Blueprints.
            tuning: ArchTuning {
                sd3_shift: Some(3.0),
                ..NO_TUNING
            },
            ..base
        },
        RecipeArch::Chroma => ArchProfile {
            label: "Chroma",
            slots: const { &[
                UNET,
                text_encoder("text_encoder", "T5 text encoder", T5XXL_FP8_SCALED),
                vae("VAE", FLUX_AE),
            ] },
            prompt_target: PromptTarget::Flux,
            tuning: ArchTuning {
                clip_type: Some("chroma"),
                weight_dtype: Some("default"),
                aura_shift: Some(1.0),
                ..NO_TUNING
            },
            ..base
        },
        RecipeArch::MossImage => ArchProfile {
            label: "MOSS-Image",
            hint: Some("OpenMOSS's MOSS-Image: about 25 steps at CFG 2.5, with a negative prompt. Its text encoder is Qwen3.5 9B, the Prompt Tools 9B model."),
            slots: const { &[
                UNET,
                text_encoder("text_encoder", "Text encoder (Qwen3.5 9B)", QWEN35_9B_BF16),
                vae("VAE", MOSS_VAE),
            ] },
            prompt_target: PromptTarget::Flux,
            tuning: ArchTuning {
                clip_type: Some("moss_image"),
                weight_dtype: Some("default"),
                skip_layers: Some("22"),
                skip_layers_start: Some(0.0),
                skip_layers_end: Some(0.5),
                ..NO_TUNING
            },
            ..base
        },
        RecipeArch::ErnieImage => ArchProfile {
            label: "ERNIE-Image",
            hint: Some("Baidu's ERNIE-Image. Turbo takes 8 steps at CFG 1; the full model about 20 steps at CFG 4, with a negative prompt. Needs about 24 GB of VRAM."),
            slots: const { &[
                UNET,
                text_encoder("text_encoder", "Text encoder", ERNIE_TEXT_ENCODER),
                vae("VAE (shared with Flux.2 [klein])", FLUX2_VAE),
            ] },
            capabilities: LORAS_ONLY,
            prompt_target: PromptTarget::Flux,
            tuning: ArchTuning {
                clip_type: Some("flux2"),
                weight_dtype: Some("default"),
                ..NO_TUNING
            },
            ..base
        },
        // Non-commercial (Qwen Research License): say so wherever the arch is picked.
        RecipeArch::QwenImage21 => ArchProfile {
            label: "Qwen Image 2.1 (research only)",
            hint: Some("Alibaba's Qwen-Image 2.1, for research and non-commercial use only: its license forbids commercial use. About 25 steps at CFG 1. For commercial work, pick Qwen Image (2512)."),
            models_hint: Some("Qwen-Image 2.1's files are under the Qwen Research License: research and non-commercial use only."),
            slots: const { &[
                UNET,
                text_encoder(
                    "text_encoder",
                    "Text encoder (Qwen3-VL 8B)",
                    qwen_image21_file!("text_encoders/qwen3vl_8b_bf16.safetensors"),
                ),
                vae(
                    "VAE",
                    qwen_image21_file!("vae/qwen_image_2.1_vae_bf16.safetensors"),
                ),
            ] },
            capabilities: LORAS_ONLY,
            prompt_target: PromptTarget::QwenImage,
            tuning: ArchTuning {
                clip_type: Some("qwen_image"),
                weight_dtype: Some("default"),
                cache_device: Some("auto"),
                cache_dtype: Some("default"),
                ..NO_TUNING
            },
            ..base
        },
    }
}

/// Whether a LoRA made for `lora_arch` runs on a model of `model_arch`: the same arch,
/// or two archs of one LoRA family (SDXL, Pony and Illustrious).
pub fn loras_compatible(lora_arch: RecipeArch, model_arch: RecipeArch) -> bool {
    lora_arch == model_arch
        || arch_profile(lora_arch).lora_family == arch_profile(model_arch).lora_family
}

/// The variant a Blueprint picks with its `defaults` (Flux.1 Schnell, Flux.2 [klein]), if
/// any.
pub(crate) fn manifest_variant(
    manifest: &ManifestFile,
    arch: RecipeArch,
) -> Option<&'static ArchVariant> {
    arch_profile(arch)
        .variants
        .iter()
        .find(|v| manifest.defaults.get(v.key).and_then(Value::as_str) == Some(v.value))
}

/// A text setting from [`ArchTuning`]: the Blueprint's own `defaults[key]`, else `stock`.
///
/// # Errors
/// Neither is set: the arch's profile is missing a setting its compiler reads.
pub(crate) fn tuned_text<'a>(
    manifest: &'a ManifestFile,
    key: &str,
    stock: Option<&'static str>,
) -> Result<&'a str, String> {
    manifest
        .defaults
        .get(key)
        .and_then(Value::as_str)
        .or(stock)
        .ok_or_else(|| missing_tuning(manifest, key))
}

/// A number setting from [`ArchTuning`]: the Blueprint's own `defaults[key]`, else `stock`.
///
/// # Errors
/// Neither is set: the arch's profile is missing a setting its compiler reads.
pub(crate) fn tuned_number(
    manifest: &ManifestFile,
    key: &str,
    stock: Option<f64>,
) -> Result<f64, String> {
    manifest
        .defaults
        .get(key)
        .and_then(Value::as_f64)
        .or(stock)
        .ok_or_else(|| missing_tuning(manifest, key))
}

fn missing_tuning(manifest: &ManifestFile, key: &str) -> String {
    format!(
        "arch '{}' has no stock '{key}' - set defaults.{key} in the Blueprint",
        manifest.arch
    )
}

/// `RECIPE_ARCH_PROFILES` as TypeScript, appended to the generated bindings.
pub fn typescript_profiles_const() -> String {
    let rows = RecipeArch::ALL
        .iter()
        .map(|arch| {
            let row = serde_json::to_string(&arch_profile(*arch)).unwrap_or_default();
            format!("  {}: {row}", Value::from(arch.as_str()))
        })
        .collect::<Vec<_>>()
        .join(",\n");
    format!(
        "/** Everything known about each recipe arch - generated from `recipe::arch_profile`. */\n\
         export const RECIPE_ARCH_PROFILES = {{\n{rows},\n}} as const satisfies Record<RecipeArch, ArchProfile>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_arch_has_a_label_and_required_slots() {
        for arch in RecipeArch::ALL {
            let p = arch_profile(*arch);
            assert!(!p.label.is_empty(), "{arch}");
            assert!(p.slots.iter().any(|s| s.required), "{arch}");
            let mut roles: Vec<_> = p.slots.iter().map(|s| s.role).collect();
            roles.sort_unstable();
            roles.dedup();
            assert_eq!(roles.len(), p.slots.len(), "{arch}: duplicate slot role");
            // A family is named by the arch whose LoRAs it loads, which is its own.
            assert_eq!(
                arch_profile(p.lora_family).lora_family,
                p.lora_family,
                "{arch}"
            );
        }
    }

    #[test]
    fn sdxl_family_shares_loras_and_nothing_else_does() {
        use RecipeArch::*;
        for model in [Sdxl, Pony, Illustrious] {
            for lora in [Sdxl, Pony, Illustrious] {
                assert!(loras_compatible(lora, model), "{lora} on {model}");
            }
        }
        assert!(!loras_compatible(Sd15, Sdxl));
        assert!(!loras_compatible(Flux, Flux2));
        assert!(!loras_compatible(Flux, Chroma));
        assert!(!loras_compatible(Sdxl, Sd35));
        for arch in RecipeArch::ALL {
            if !matches!(arch, Sdxl | Pony | Illustrious) {
                let shared: Vec<_> = RecipeArch::ALL
                    .iter()
                    .filter(|other| loras_compatible(**other, *arch))
                    .collect();
                assert_eq!(shared, [arch], "{arch} shares LoRAs only with itself");
            }
        }
    }

    #[test]
    fn controlnet_families_name_an_arch_that_runs_its_own() {
        use RecipeArch::*;
        for arch in RecipeArch::ALL {
            if let Some(support) = arch_profile(*arch).controlnet {
                // A family is named by the arch whose ControlNets it loads, which is its own,
                // and runs them the same way.
                assert_eq!(
                    arch_profile(support.family).controlnet,
                    Some(support),
                    "{arch}"
                );
                assert_eq!(support.family, arch_profile(*arch).lora_family, "{arch}");
            }
        }
        // ControlNetApplyAdvanced runs these.
        let advanced = [Sdxl, Sd15, Pony, Illustrious, Flux, QwenImage];
        // Core ZImageFunControlnet patches Z-Image's model with a Fun ControlNet.
        let fun_patch = [ZImage];
        // No core ControlNet path: Krea 2's pose ControlNet needs a custom node, no Flux.2
        // or FLUX 3 one loads in core, and none exist for Ideogram 4, Ideogram 4.6 or Chroma.
        // MOSS-Image's control LoRA and Qwen-Image 2.1's Fun ControlNet are not in the
        // catalog yet. SD 3.5 has no Official Blueprint left, so its ControlNets left the
        // catalog.
        let without = [
            Sd35,
            Krea2,
            Flux2,
            Flux3,
            Ideogram4,
            Ideogram46,
            Chroma,
            MossImage,
            ErnieImage,
            QwenImage21,
        ];
        assert_eq!(
            advanced.len() + fun_patch.len() + without.len(),
            RecipeArch::ALL.len()
        );
        let method = |arch: RecipeArch| arch_profile(arch).controlnet.map(|c| c.method);
        for arch in advanced {
            assert_eq!(
                method(arch),
                Some(ControlNetMethod::ApplyAdvanced),
                "{arch}"
            );
        }
        for arch in fun_patch {
            assert_eq!(
                method(arch),
                Some(ControlNetMethod::FunModelPatch),
                "{arch}"
            );
        }
        for arch in without {
            assert_eq!(method(arch), None, "{arch}");
        }
        let ts = typescript_profiles_const();
        assert!(
            ts.contains("\"controlnet\":{\"family\":\"z-image\",\"method\":\"funModelPatch\"}"),
            "{ts}"
        );
        assert!(ts.contains("\"controlnet\":null"), "{ts}");
    }

    #[test]
    fn style_references_follow_the_family_that_runs_them() {
        use RecipeArch::*;
        for arch in RecipeArch::ALL {
            // A style reference runs on the family's own models, like its LoRAs.
            assert_eq!(
                arch_profile(*arch).style_references,
                arch_profile(arch_profile(*arch).lora_family).style_references,
                "{arch}"
            );
        }
        assert_eq!(
            arch_profile(Sd15).style_references,
            [StyleReference::IpAdapterSd15]
        );
        for arch in [Sdxl, Pony, Illustrious] {
            assert_eq!(
                arch_profile(arch).style_references,
                [StyleReference::IpAdapterSdxl],
                "{arch}"
            );
        }
        // Redux first: what a request that names none gets, as before USO.
        assert_eq!(
            arch_profile(Flux).style_references,
            [StyleReference::FluxRedux, StyleReference::FluxUso]
        );
        assert_eq!(
            arch_profile(Krea2).style_references,
            [StyleReference::Krea2StyleLora]
        );
        for arch in [
            ZImage,
            Flux2,
            Flux3,
            Ideogram4,
            Ideogram46,
            Chroma,
            Sd35,
            QwenImage,
            MossImage,
            ErnieImage,
            QwenImage21,
        ] {
            assert!(arch_profile(arch).style_references.is_empty(), "{arch}");
        }
        let ts = typescript_profiles_const();
        assert!(
            ts.contains("\"styleReferences\":[\"fluxRedux\",\"fluxUso\"]"),
            "{ts}"
        );
    }

    #[test]
    fn only_flux2_flux3_ideogram46_and_qwen_image_edit_for_now() {
        for arch in RecipeArch::ALL {
            let want = match arch {
                RecipeArch::Flux2 => Some(EditMethod::ReferenceLatent),
                RecipeArch::Flux3 => Some(EditMethod::ReferenceMultiLatent),
                RecipeArch::Ideogram46 => Some(EditMethod::ReferenceMultiLatentSnapback),
                RecipeArch::QwenImage => Some(EditMethod::QwenImageEditPlus),
                _ => None,
            };
            let profile = arch_profile(*arch);
            assert_eq!(profile.edit, want, "{arch}");
            // Only Qwen Image's text-to-image models can't edit: its edit model can.
            assert_eq!(
                profile.edit_needs_edit_flow,
                *arch == RecipeArch::QwenImage,
                "{arch}"
            );
        }
        let ts = typescript_profiles_const();
        assert!(ts.contains("\"edit\":\"referenceLatent\""), "{ts}");
        assert!(ts.contains("\"edit\":\"referenceMultiLatent\""), "{ts}");
        assert!(ts.contains("\"edit\":\"qwenImageEditPlus\""), "{ts}");
        assert!(
            ts.contains("\"edit\":\"referenceMultiLatentSnapback\""),
            "{ts}"
        );
        assert!(ts.contains("\"edit\":null"), "{ts}");
        assert!(ts.contains("\"editNeedsEditFlow\":true"), "{ts}");
    }

    #[test]
    fn only_flux3_takes_layout_boxes() {
        for arch in RecipeArch::ALL {
            let want = (*arch == RecipeArch::Flux3).then_some(LayoutMethod::Flux3LayoutPrompt);
            assert_eq!(arch_profile(*arch).layout, want, "{arch}");
        }
        let ts = typescript_profiles_const();
        assert!(ts.contains("\"layout\":\"flux3LayoutPrompt\""), "{ts}");
        assert!(ts.contains("\"layout\":null"), "{ts}");
    }

    #[test]
    fn flux3_saves_its_vae_and_text_encoder_under_their_own_names() {
        // Upstream names FLUX 3's VAE `flux2-vae.safetensors`, but its bytes are not the
        // Flux.2 VAE Flux.2 [klein] and Ideogram 4 save under that name: one would overwrite
        // the other. The Creator saves the stock download under FLUX 3's own name.
        let slots = arch_profile(RecipeArch::Flux3).slots;
        let slot = |role: &str| slots.iter().find(|s| s.role == role).copied().unwrap();
        let vae = slot("vae");
        assert!(vae
            .default_url
            .unwrap()
            .ends_with("/vae/flux2-vae.safetensors"));
        assert_eq!(vae.default_filename, Some("flux3-vae.safetensors"));
        let te = slot("text_encoder");
        assert!(te
            .default_url
            .unwrap()
            .ends_with("/qwen3vl_4b_bf16.safetensors"));
        assert_eq!(
            te.default_filename,
            Some("qwen3vl_4b_flux3_bf16.safetensors")
        );
        // No other arch saves a stock download under either name.
        for arch in RecipeArch::ALL.iter().filter(|a| **a != RecipeArch::Flux3) {
            let p = arch_profile(*arch);
            let variant_slots = p.variants.iter().flat_map(|v| v.slots.unwrap_or(&[]));
            for s in p.slots.iter().chain(variant_slots) {
                let name = s
                    .default_filename
                    .or_else(|| s.default_url.and_then(|u| u.rsplit('/').next()));
                assert_ne!(name, vae.default_filename, "{arch}");
                assert_ne!(name, te.default_filename, "{arch}");
            }
        }
        let ts = typescript_profiles_const();
        assert!(
            ts.contains("\"defaultFilename\":\"flux3-vae.safetensors\""),
            "{ts}"
        );
        assert!(ts.contains("\"defaultFilename\":null"), "{ts}");
    }

    #[test]
    fn schnell_is_picked_by_its_defaults_entry() {
        let manifest = |defaults: Value| -> ManifestFile {
            serde_json::from_value(json!({
                "id": "t", "name": "T", "category": "image", "runtime": "comfyui",
                "arch": "flux", "defaults": defaults
            }))
            .unwrap()
        };
        let schnell = manifest_variant(
            &manifest(json!({ "fluxVariant": "schnell" })),
            RecipeArch::Flux,
        )
        .expect("schnell");
        assert_eq!(schnell.label, "Flux.1 Schnell");
        assert_eq!((schnell.steps, schnell.guidance), (4, false));
        assert!(manifest_variant(&manifest(json!({})), RecipeArch::Flux).is_none());
        assert!(
            manifest_variant(&manifest(json!({ "fluxVariant": "dev" })), RecipeArch::Flux)
                .is_none()
        );
        // The key means nothing outside Flux.1.
        assert!(manifest_variant(
            &manifest(json!({ "fluxVariant": "schnell" })),
            RecipeArch::Flux2
        )
        .is_none());
    }

    #[test]
    fn klein_is_picked_by_its_defaults_entry_with_its_own_models() {
        let manifest = |arch: &str, defaults: Value| -> ManifestFile {
            serde_json::from_value(json!({
                "id": "t", "name": "T", "category": "image", "runtime": "comfyui",
                "arch": arch, "defaults": defaults
            }))
            .unwrap()
        };
        let klein = manifest_variant(
            &manifest("flux2", json!({ "flux2Variant": "klein" })),
            RecipeArch::Flux2,
        )
        .expect("klein");
        assert_eq!(klein.label, "Flux.2 [klein]");
        assert_eq!((klein.steps, klein.guidance), (4, false));
        assert_eq!(
            klein.capabilities,
            Some(ArchCapabilities {
                negative: false,
                loras: false
            })
        );
        // Z-Image's text encoder and Ideogram 4's full Flux.2 VAE, from the very same links
        // (Flux.2 Dev itself decodes with the small decoder).
        let slots = klein.slots.expect("klein slots");
        let url = |slots: &[ArchModelSlot], role: &str| {
            slots
                .iter()
                .find(|s| s.role == role)
                .and_then(|s| s.default_url)
        };
        let z_image = arch_profile(RecipeArch::ZImage).slots;
        assert_eq!(url(slots, "clip"), url(z_image, "text_encoder"));
        assert_eq!(url(slots, "clip"), Some(QWEN3_4B));
        assert_eq!(
            url(slots, "vae"),
            url(arch_profile(RecipeArch::Ideogram4).slots, "vae")
        );
        assert_eq!(url(slots, "vae"), Some(FLUX2_VAE));
        assert_eq!(
            url(arch_profile(RecipeArch::Flux2).slots, "vae"),
            Some(FLUX2_SMALL_DECODER_VAE)
        );
        assert!(manifest_variant(&manifest("flux2", json!({})), RecipeArch::Flux2).is_none());
        // The key means nothing outside Flux.2.
        assert!(manifest_variant(
            &manifest("flux", json!({ "flux2Variant": "klein" })),
            RecipeArch::Flux
        )
        .is_none());
    }

    #[test]
    fn a_variant_keeps_its_archs_model_roles() {
        // The compiler finds models by role, so a variant's own slots must name the same
        // ones as its arch's: only the labels and stock downloads differ.
        for arch in RecipeArch::ALL {
            let p = arch_profile(*arch);
            let roles = |slots: &[ArchModelSlot]| slots.iter().map(|s| s.role).collect::<Vec<_>>();
            for v in p.variants {
                if let Some(slots) = v.slots {
                    assert_eq!(roles(slots), roles(p.slots), "{arch} {}", v.value);
                }
            }
            let mut markers: Vec<_> = p.variants.iter().map(|v| (v.key, v.value)).collect();
            markers.sort_unstable();
            markers.dedup();
            assert_eq!(markers.len(), p.variants.len(), "{arch}: duplicate variant");
        }
    }

    /// A Blueprint the Creator would save for `arch`: one file per profile slot and the
    /// profile's capabilities, with no `defaults` of its own.
    fn creator_blueprint(arch: RecipeArch) -> ManifestFile {
        let p = arch_profile(arch);
        creator_blueprint_with(arch, p.slots, p.capabilities)
    }

    /// A Blueprint the Creator would save for `slots` and `capabilities` of `arch`.
    fn creator_blueprint_with(
        arch: RecipeArch,
        slots: &[ArchModelSlot],
        capabilities: ArchCapabilities,
    ) -> ManifestFile {
        let models: Vec<Value> = slots
            .iter()
            .map(|s| json!({ "role": s.role, "path": s.path, "filename": format!("{}.safetensors", s.role) }))
            .collect();
        serde_json::from_value(json!({
            "id": "t", "name": "T", "category": "image", "runtime": "comfyui",
            "arch": arch.as_str(),
            "capabilities": { "negative": capabilities.negative, "loras": capabilities.loras },
            "models": models,
        }))
        .unwrap()
    }

    #[test]
    fn every_variant_compiles_with_its_own_slots_and_marker() {
        let values = std::collections::HashMap::from([("prompt".to_string(), json!("a cat"))]);
        for arch in RecipeArch::ALL {
            let p = arch_profile(*arch);
            for v in p.variants {
                let mut bp = creator_blueprint_with(
                    *arch,
                    v.slots.unwrap_or(p.slots),
                    v.capabilities.unwrap_or(p.capabilities),
                );
                bp.defaults.insert(v.key.into(), json!(v.value));
                assert_eq!(manifest_variant(&bp, *arch), Some(v), "{arch}");
                let graph = crate::recipe::compile(&bp, &values)
                    .unwrap_or_else(|e| panic!("{arch} {}: {e}", v.value));
                let nodes: Vec<&Value> = graph.as_object().unwrap().values().collect();
                let has = |class: &str| nodes.iter().any(|n| n["class_type"] == class);
                // A variant without a guidance input gets no guidance node.
                if !v.guidance {
                    assert!(!has("FluxGuidance"), "{arch} {}", v.value);
                }
                assert!(
                    nodes.iter().any(|n| n["inputs"]["steps"] == json!(v.steps)),
                    "{arch} {}: steps",
                    v.value
                );
            }
        }
    }

    #[test]
    fn klein_variant_samples_through_a_cfg_guider_at_one() {
        let p = arch_profile(RecipeArch::Flux2);
        let klein = &p.variants[0];
        let mut bp = creator_blueprint_with(
            RecipeArch::Flux2,
            klein.slots.unwrap(),
            klein.capabilities.unwrap(),
        );
        bp.defaults.insert("flux2Variant".into(), json!("klein"));
        let values = std::collections::HashMap::from([("prompt".to_string(), json!("a cat"))]);
        let graph = crate::recipe::compile(&bp, &values).unwrap();
        assert_eq!(graph["5"]["class_type"], "ConditioningZeroOut");
        assert_eq!(graph["5"]["inputs"]["conditioning"], json!(["4", 0]));
        assert_eq!(graph["8"]["class_type"], "CFGGuider");
        assert_eq!(graph["8"]["inputs"]["cfg"], json!(1.0));
        assert_eq!(graph["8"]["inputs"]["positive"], json!(["4", 0]));
        assert_eq!(graph["8"]["inputs"]["negative"], json!(["5", 0]));
        assert_eq!(graph["10"]["inputs"]["steps"], json!(4));
        assert_eq!(graph["2"]["inputs"]["type"], "flux2");

        // Flux.2 Dev keeps FluxGuidance into a BasicGuider.
        let dev = crate::recipe::compile(&creator_blueprint(RecipeArch::Flux2), &values).unwrap();
        assert_eq!(dev["5"]["class_type"], "FluxGuidance");
        assert_eq!(dev["8"]["class_type"], "BasicGuider");
        assert_eq!(dev["10"]["inputs"]["steps"], json!(20));
    }

    #[test]
    fn every_profile_compiles_with_its_own_slots_and_tuning() {
        let values = std::collections::HashMap::from([("prompt".to_string(), json!("a cat"))]);
        for arch in RecipeArch::ALL {
            let graph = crate::recipe::compile(&creator_blueprint(*arch), &values)
                .unwrap_or_else(|e| panic!("{arch}: {e}"));
            let nodes: Vec<&Value> = graph.as_object().unwrap().values().collect();
            let has_input =
                |name: &str, want: Value| nodes.iter().any(|n| n["inputs"][name] == want);
            let t = arch_profile(*arch).tuning;
            if let Some(clip_type) = t.clip_type {
                assert!(has_input("type", json!(clip_type)), "{arch}: clip type");
            }
            if let Some(dtype) = t.weight_dtype {
                assert!(has_input("weight_dtype", json!(dtype)), "{arch}: dtype");
            }
            if let Some(shift) = t.aura_shift.or(t.sd3_shift) {
                assert!(has_input("shift", json!(shift)), "{arch}: shift");
            }
            if let Some(mu) = t.mu {
                assert!(has_input("mu", json!(mu)), "{arch}: mu");
            }
            if let Some(alpha) = t.alpha {
                assert!(has_input("alpha", json!(alpha)), "{arch}: alpha");
            }
            let class = |c: &str| nodes.iter().any(|n| n["class_type"] == c);
            let p = arch_profile(*arch);
            assert_eq!(class("CLIPSetLastLayer"), p.clip_skip, "{arch}");
            assert_eq!(class("ModelSamplingDiscrete"), p.v_prediction, "{arch}");
        }
    }

    #[test]
    fn a_zero_tuning_value_is_kept_not_replaced_by_the_stock_one() {
        // A Blueprint's own 0 wins over a non-zero stock value.
        let mut bp = creator_blueprint(RecipeArch::Ideogram4);
        bp.defaults.insert("mu".into(), json!(0.0));
        assert_eq!(tuned_number(&bp, "mu", Some(0.5)), Ok(0.0));
        bp.defaults.insert("mu".into(), json!(0));
        assert_eq!(tuned_number(&bp, "mu", Some(0.5)), Ok(0.0));
        // A stock 0 is used when the Blueprint sets none, not reported as missing.
        let bare = creator_blueprint(RecipeArch::Ideogram4);
        assert_eq!(tuned_number(&bare, "mu", Some(0.0)), Ok(0.0));
    }

    #[test]
    fn ideogram4_schedules_with_mu_zero_by_default() {
        assert_eq!(arch_profile(RecipeArch::Ideogram4).tuning.mu, Some(0.0));
        let values = std::collections::HashMap::from([("prompt".to_string(), json!("a cat"))]);
        let graph =
            crate::recipe::compile(&creator_blueprint(RecipeArch::Ideogram4), &values).unwrap();
        let sched = graph
            .as_object()
            .unwrap()
            .values()
            .find(|n| n["class_type"] == "Ideogram4Scheduler")
            .expect("Ideogram4Scheduler");
        assert_eq!(sched["inputs"]["mu"].as_f64(), Some(0.0));
    }

    #[test]
    fn schnell_variant_compiles_without_guidance() {
        let mut bp = creator_blueprint(RecipeArch::Flux);
        bp.defaults.insert("fluxVariant".into(), json!("schnell"));
        let values = std::collections::HashMap::from([("prompt".to_string(), json!("a cat"))]);
        let graph = crate::recipe::compile(&bp, &values).unwrap();
        let classes: Vec<_> = graph
            .as_object()
            .unwrap()
            .values()
            .map(|n| n["class_type"].as_str().unwrap_or_default().to_string())
            .collect();
        assert!(!classes.iter().any(|c| c == "FluxGuidance"), "{classes:?}");
        assert!(
            !classes.iter().any(|c| c == "ModelSamplingFlux"),
            "{classes:?}"
        );
        let sampler = graph
            .as_object()
            .unwrap()
            .values()
            .find(|n| n["class_type"] == "KSampler")
            .unwrap();
        assert_eq!(sampler["inputs"]["steps"], json!(4));
    }

    #[test]
    fn typescript_const_covers_every_arch() {
        let ts = typescript_profiles_const();
        for arch in RecipeArch::ALL {
            assert!(ts.contains(&format!("\"{}\": {{", arch.as_str())), "{arch}");
        }
        assert!(ts.contains("\"loraFamily\":\"sdxl\""), "{ts}");
        assert!(ts.contains("\"promptTarget\":\"zImageKrea\""), "{ts}");
        assert!(ts.contains("\"clipType\":\"lumina2\""), "{ts}");
        assert!(ts.contains("\"fluxVariant\""), "{ts}");
        assert!(ts.contains("\"flux2Variant\""), "{ts}");
        // A variant without its own models or capabilities says so.
        assert!(ts.contains("\"slots\":null,\"capabilities\":null"), "{ts}");
    }

    #[test]
    fn qwen_image_21_is_labelled_research_only_wherever_it_is_picked() {
        // Qwen Research License: non-commercial. The Creator's picker shows the label and
        // the hint, and the model rows the models hint.
        let p = arch_profile(RecipeArch::QwenImage21);
        assert!(p.label.contains("research only"), "{}", p.label);
        assert!(p.hint.unwrap().contains("non-commercial use only"));
        assert!(p.models_hint.unwrap().contains("Qwen Research License"));
        let ts = typescript_profiles_const();
        assert!(
            ts.contains("\"label\":\"Qwen Image 2.1 (research only)\""),
            "{ts}"
        );
    }

    #[test]
    fn moss_image_reads_qwen35_from_the_prompt_tools_repo_and_commit() {
        // The Official MOSS-Image Blueprint's int8 encoder is the Prompt Tools 9B file; the
        // Creator's stock bf16 copy comes from the same repo at the same commit.
        let p = arch_profile(RecipeArch::MossImage);
        let te = p.slots.iter().find(|s| s.role == "text_encoder").unwrap();
        let url = te.default_url.unwrap();
        let prompt_tools = crate::prompt_tools::PromptToolsModelId::Qwen9B.url();
        let folder = |u: &str| u.rsplit_once('/').unwrap().0.to_string();
        assert_eq!(folder(url), folder(&prompt_tools));
        assert!(url.ends_with("/qwen3.5_9b_bf16.safetensors"), "{url}");
        // It samples with a negative, whose pass the skip-layer patch thins.
        assert!(p.capabilities.negative);
        assert_eq!(p.tuning.clip_type, Some("moss_image"));
        assert_eq!(p.tuning.skip_layers, Some("22"));
    }

    #[test]
    fn ernie_image_shares_the_flux2_vae_klein_and_ideogram_4_use() {
        let vae = |arch: RecipeArch| {
            arch_profile(arch)
                .slots
                .iter()
                .find(|s| s.role == "vae")
                .and_then(|s| s.default_url)
        };
        assert_eq!(vae(RecipeArch::ErnieImage), Some(FLUX2_VAE));
        assert_eq!(vae(RecipeArch::ErnieImage), vae(RecipeArch::Ideogram4));
    }

    #[test]
    fn ideogram46_samples_one_model_without_cfg_on_the_46_schedule() {
        let p = arch_profile(RecipeArch::Ideogram46);
        // One diffusion model: no unconditional one, as Ideogram 4 has.
        let roles: Vec<_> = p.slots.iter().map(|s| s.role).collect();
        assert_eq!(roles, ["unet", "text_encoder", "vae"]);
        let url = |role: &str| {
            p.slots
                .iter()
                .find(|s| s.role == role)
                .and_then(|s| s.default_url)
                .unwrap()
        };
        assert_eq!(url("unet"), IDEOGRAM46_UNET);
        // Ideogram 4's VAE file, and the int8 Qwen3-VL 8B Qwen Image 2.1 downloads.
        assert_eq!(url("vae"), FLUX2_VAE);
        assert_eq!(
            url("text_encoder"),
            qwen_image21_file!("text_encoders/qwen3vl_8b_int8_convrot.safetensors")
        );
        assert_eq!(
            (p.tuning.mu, p.tuning.std, p.tuning.alpha),
            (Some(1.25), Some(2.25), Some(0.25))
        );
        assert_eq!(p.tuning.clip_type, Some("ideogram4"));
        assert_eq!(p.tuning.cfg_override, None);
        // No CFG and its own scheduler node: neither control means anything.
        assert!(!p.has_cfg && !p.named_scheduler);
        assert!(!p.capabilities.negative && p.capabilities.loras);
        assert_eq!(p.lora_family, RecipeArch::Ideogram46);
        assert_eq!(p.prompt_target, PromptTarget::Ideogram);
        assert!(p.inpaint);
        // It edits with the same model, so every Blueprint of it can.
        assert_eq!(p.edit, Some(EditMethod::ReferenceMultiLatentSnapback));
        assert!(!p.edit_needs_edit_flow);
        assert_eq!((p.controlnet, p.layout), (None, None));
        // Only Ideogram 4.6 has no CFG.
        for arch in RecipeArch::ALL {
            assert_eq!(
                arch_profile(*arch).has_cfg,
                *arch != RecipeArch::Ideogram46,
                "{arch}"
            );
        }
        let ts = typescript_profiles_const();
        assert!(ts.contains("\"hasCfg\":false"), "{ts}");
        assert!(ts.contains("\"alpha\":0.25"), "{ts}");
    }
}
