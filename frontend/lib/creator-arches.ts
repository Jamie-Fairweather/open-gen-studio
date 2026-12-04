/** Creator UI arch registry - product metadata (slots/defaults), not an IPC DTO. */

import type { RecipeCapabilities } from "@/lib/generated/bindings"
import { isRecipeArch, RECIPE_ARCH_DEFAULTS, type RecipeArch } from "@/lib/arch"

/** Creator/recipe architecture id — same closed set as IPC `RecipeArch`. */
type ArchId = RecipeArch

/** One downloadable weight slot for an arch; `defaultUrl` prefills the stock companion. */
type ModelSlotDef = {
  role: string
  path: string
  label: string
  required: boolean
  /** Stock companion URL prefilled when this arch is selected. */
  defaultUrl?: string
}

/** Creator UI arch registry row — product metadata (slots/defaults), not an IPC DTO. */
type ArchDef = {
  id: ArchId
  label: string
  /** Shown under the Architecture picker: when to pick this arch (or another one). */
  hint?: string
  /** Shown above the model slots: what the default downloads need before they install. */
  modelsHint?: string
  slots: ModelSlotDef[]
  sampler: string
  scheduler: string
  /** Local metadata - always fully specified (IPC RecipeCapabilities fields are optional). */
  capabilities: Required<RecipeCapabilities>
  /** Flux uses distilled guidance instead of CFG. */
  usesGuidance?: boolean
  defaults: {
    width: number
    height: number
    steps: number
    cfg: number
    seed: number
    guidance?: number
    clipType?: string
    auraShift?: number
    weightDtype?: string
    /** Ideogram 4 scheduler / DualModelGuider extras (baked into recipe). */
    mu?: number
    std?: number
    cfgOverride?: number
    cfgOverrideStart?: number
    cfgOverrideEnd?: number
    /** SD 3.5 ModelSamplingSD3 shift. */
    sd3Shift?: number
  }
}

/** Sampler, scheduler and CFG-vs-guidance for `id`, from the Rust stock table. */
function stockSettings(
  id: ArchId
): Pick<ArchDef, "sampler" | "scheduler" | "usesGuidance"> {
  const stock = RECIPE_ARCH_DEFAULTS[id]
  return {
    sampler: stock.sampler,
    scheduler: stock.scheduler,
    usesGuidance: stock.guidance != null,
  }
}

/** Size, steps, CFG and guidance defaults for `id`, from the Rust stock table. */
function stockDefaults(
  id: ArchId
): Pick<
  ArchDef["defaults"],
  "width" | "height" | "steps" | "cfg" | "seed" | "guidance"
> {
  const stock = RECIPE_ARCH_DEFAULTS[id]
  return {
    width: stock.size,
    height: stock.size,
    steps: stock.steps,
    cfg: stock.cfg,
    seed: 0,
    ...(stock.guidance != null ? { guidance: stock.guidance } : {}),
  }
}

const ARCHES: ArchDef[] = [
  {
    id: "z-image",
    label: "Z-Image",
    slots: [
      {
        role: "unet",
        path: "diffusion_models",
        label: "Diffusion model",
        required: true,
      },
      {
        role: "text_encoder",
        path: "text_encoders",
        label: "Text encoder",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Z-Image-Turbo/resolve/6fc90a3b1b653e935a0d175e260736de25b84df5/split_files/text_encoders/qwen_3_4b.safetensors",
      },
      {
        role: "vae",
        path: "vae",
        label: "VAE",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Lumina-Image-2/resolve/5b072540ef86570fecb8249c505f23d5bdeb88cd/split_files/vae/ae.safetensors",
      },
    ],
    ...stockSettings("z-image"),
    capabilities: {
      negative: false,
      loras: true,
    },
    defaults: {
      ...stockDefaults("z-image"),
      clipType: "lumina2",
      auraShift: 3,
    },
  },
  {
    id: "krea2",
    label: "Krea 2",
    slots: [
      {
        role: "unet",
        path: "diffusion_models",
        label: "Diffusion model",
        required: true,
      },
      {
        role: "text_encoder",
        path: "text_encoders",
        label: "Text encoder",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Krea-2/resolve/588feaf955b08b9ac4723eeb751752ab045dba71/text_encoders/qwen3vl_4b_fp8_scaled.safetensors",
      },
      {
        role: "vae",
        path: "vae",
        label: "VAE",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Qwen-Image/resolve/1f12b17be14c89b026c51a91d67c32f84bb047bc/split_files/vae/qwen_image_vae.safetensors",
      },
    ],
    ...stockSettings("krea2"),
    capabilities: {
      negative: false,
      loras: true,
    },
    defaults: {
      ...stockDefaults("krea2"),
      clipType: "krea2",
      weightDtype: "default",
    },
  },
  {
    id: "flux",
    label: "Flux.1",
    slots: [
      {
        role: "unet",
        path: "diffusion_models",
        label: "Diffusion model",
        required: true,
      },
      {
        role: "t5",
        path: "text_encoders",
        label: "T5 text encoder",
        required: true,
        defaultUrl:
          "https://huggingface.co/comfyanonymous/flux_text_encoders/resolve/6af2a98e3f615bdfa612fbd85da93d1ed5f69ef5/t5xxl_fp16.safetensors",
      },
      {
        role: "clip_l",
        path: "text_encoders",
        label: "CLIP-L",
        required: true,
        defaultUrl:
          "https://huggingface.co/comfyanonymous/flux_text_encoders/resolve/6af2a98e3f615bdfa612fbd85da93d1ed5f69ef5/clip_l.safetensors",
      },
      {
        role: "vae",
        path: "vae",
        label: "VAE",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Lumina-Image-2/resolve/5b072540ef86570fecb8249c505f23d5bdeb88cd/split_files/vae/ae.safetensors",
      },
    ],
    ...stockSettings("flux"),
    capabilities: {
      negative: false,
      loras: true,
    },
    defaults: {
      ...stockDefaults("flux"),
      weightDtype: "default",
    },
  },
  {
    id: "flux2",
    label: "Flux.2",
    slots: [
      {
        role: "unet",
        path: "diffusion_models",
        label: "Diffusion model",
        required: true,
      },
      {
        role: "clip",
        path: "text_encoders",
        label: "Text encoder",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Flux-2-Dev/resolve/9630c1b4b6e690497ae0c19bb6b1b35d4ebedcb7/split_files/text_encoders/mistral_3_small_flux2_bf16.safetensors",
      },
      {
        role: "vae",
        path: "vae",
        label: "VAE",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Flux-2-Dev/resolve/9630c1b4b6e690497ae0c19bb6b1b35d4ebedcb7/split_files/vae/flux2-vae.safetensors",
      },
    ],
    ...stockSettings("flux2"),
    capabilities: {
      negative: false,
      loras: true,
    },
    defaults: {
      ...stockDefaults("flux2"),
      weightDtype: "default",
    },
  },
  {
    id: "ideogram4",
    label: "Ideogram 4",
    slots: [
      {
        role: "unet",
        path: "diffusion_models",
        label: "Diffusion model",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Ideogram-4/resolve/2aa6c75ce6d5fabded0ca4d0f76abbfaf8edc87d/diffusion_models/ideogram4_fp8_scaled.safetensors",
      },
      {
        role: "unet_uncond",
        path: "diffusion_models",
        label: "Unconditional diffusion model",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Ideogram-4/resolve/2aa6c75ce6d5fabded0ca4d0f76abbfaf8edc87d/diffusion_models/ideogram4_unconditional_fp8_scaled.safetensors",
      },
      {
        role: "text_encoder",
        path: "text_encoders",
        label: "Text encoder",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Ideogram-4/resolve/2aa6c75ce6d5fabded0ca4d0f76abbfaf8edc87d/text_encoders/qwen3vl_8b_fp8_scaled.safetensors",
      },
      {
        role: "vae",
        path: "vae",
        label: "VAE (shared with Flux.2)",
        required: true,
        // Same bytes as Flux.2 — do not use Ideogram-4's similarly named file
        // (different size/hash; overwriting breaks Flux.2).
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Flux-2-Dev/resolve/9630c1b4b6e690497ae0c19bb6b1b35d4ebedcb7/split_files/vae/flux2-vae.safetensors",
      },
    ],
    ...stockSettings("ideogram4"),
    capabilities: {
      negative: false,
      loras: true,
    },
    defaults: {
      ...stockDefaults("ideogram4"),
      weightDtype: "default",
      mu: 0.5,
      std: 1.75,
      cfgOverride: 3,
      cfgOverrideStart: 0.7,
      cfgOverrideEnd: 1,
    },
  },
  {
    id: "sdxl",
    label: "SDXL",
    slots: [
      {
        role: "checkpoint",
        path: "checkpoints",
        label: "Checkpoint",
        required: true,
      },
      { role: "vae", path: "vae", label: "VAE (optional)", required: false },
    ],
    ...stockSettings("sdxl"),
    capabilities: {
      negative: true,
      loras: true,
    },
    defaults: {
      ...stockDefaults("sdxl"),
    },
  },
  {
    id: "sd15",
    label: "SD 1.5",
    slots: [
      {
        role: "checkpoint",
        path: "checkpoints",
        label: "Checkpoint",
        required: true,
      },
      { role: "vae", path: "vae", label: "VAE (optional)", required: false },
    ],
    ...stockSettings("sd15"),
    capabilities: {
      negative: true,
      loras: true,
    },
    defaults: {
      ...stockDefaults("sd15"),
    },
  },
  {
    id: "pony",
    label: "Pony",
    slots: [
      {
        role: "checkpoint",
        path: "checkpoints",
        label: "Checkpoint",
        required: true,
        defaultUrl:
          "https://huggingface.co/LyliaEngine/Pony_Diffusion_V6_XL/resolve/14885f1c01d7723bcbf676773def286c1fd733bc/ponyDiffusionV6XL_v6StartWithThisOne.safetensors",
      },
      {
        role: "vae",
        path: "vae",
        label: "VAE (optional)",
        required: false,
        defaultUrl:
          "https://huggingface.co/stabilityai/sdxl-vae/resolve/6f5909a7e596173e25d4e97b07fd19cdf9611c76/sdxl_vae.safetensors",
      },
    ],
    ...stockSettings("pony"),
    capabilities: {
      negative: true,
      loras: true,
    },
    defaults: {
      ...stockDefaults("pony"),
    },
  },
  {
    id: "qwen-image",
    label: "Qwen Image",
    slots: [
      {
        role: "unet",
        path: "diffusion_models",
        label: "Diffusion model",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Qwen-Image/resolve/1f12b17be14c89b026c51a91d67c32f84bb047bc/split_files/diffusion_models/qwen_image_fp8_e4m3fn.safetensors",
      },
      {
        role: "text_encoder",
        path: "text_encoders",
        label: "Text encoder",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Qwen-Image/resolve/1f12b17be14c89b026c51a91d67c32f84bb047bc/split_files/text_encoders/qwen_2.5_vl_7b_fp8_scaled.safetensors",
      },
      {
        role: "vae",
        path: "vae",
        label: "VAE",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Qwen-Image/resolve/1f12b17be14c89b026c51a91d67c32f84bb047bc/split_files/vae/qwen_image_vae.safetensors",
      },
    ],
    ...stockSettings("qwen-image"),
    capabilities: {
      negative: true,
      loras: true,
    },
    defaults: {
      ...stockDefaults("qwen-image"),
      clipType: "qwen_image",
      weightDtype: "default",
      auraShift: 3.1,
    },
  },
  {
    id: "illustrious",
    // Always samples as v-prediction (backend `checkpoint.rs`): say so, or eps
    // Illustrious checkpoints get picked here and come out washed out.
    label: "Illustrious (v-pred)",
    hint: "For v-prediction checkpoints such as NoobAI v-pred. For a regular (eps) Illustrious checkpoint, pick SDXL instead, or images come out washed out.",
    slots: [
      {
        role: "checkpoint",
        path: "checkpoints",
        label: "Checkpoint",
        required: true,
      },
      { role: "vae", path: "vae", label: "VAE (optional)", required: false },
    ],
    ...stockSettings("illustrious"),
    capabilities: {
      negative: true,
      loras: true,
    },
    defaults: {
      ...stockDefaults("illustrious"),
    },
  },
  {
    id: "sd3.5",
    label: "SD 3.5",
    modelsHint:
      "The default checkpoint and CLIP-G come from Stability AI's gated Hugging Face repo. Accept the license on Hugging Face, then add a Hugging Face token in Settings before installing.",
    slots: [
      {
        role: "checkpoint",
        path: "checkpoints",
        label: "Checkpoint",
        required: true,
        defaultUrl:
          "https://huggingface.co/stabilityai/stable-diffusion-3.5-large/resolve/ceddf0a7fdf2064ea28e2213e3b84e4afa170a0f/sd3.5_large.safetensors",
      },
      {
        role: "clip_l",
        path: "text_encoders",
        label: "CLIP-L",
        required: true,
        defaultUrl:
          "https://huggingface.co/comfyanonymous/flux_text_encoders/resolve/6af2a98e3f615bdfa612fbd85da93d1ed5f69ef5/clip_l.safetensors",
      },
      {
        role: "clip_g",
        path: "text_encoders",
        label: "CLIP-G",
        required: true,
        defaultUrl:
          "https://huggingface.co/stabilityai/stable-diffusion-3.5-large/resolve/ceddf0a7fdf2064ea28e2213e3b84e4afa170a0f/text_encoders/clip_g.safetensors",
      },
      {
        role: "t5",
        path: "text_encoders",
        label: "T5-XXL",
        required: true,
        defaultUrl:
          "https://huggingface.co/comfyanonymous/flux_text_encoders/resolve/6af2a98e3f615bdfa612fbd85da93d1ed5f69ef5/t5xxl_fp8_e4m3fn_scaled.safetensors",
      },
    ],
    ...stockSettings("sd3.5"),
    capabilities: {
      negative: true,
      loras: true,
    },
    defaults: {
      ...stockDefaults("sd3.5"),
      sd3Shift: 3,
    },
  },
  {
    id: "chroma",
    label: "Chroma",
    slots: [
      {
        role: "unet",
        path: "diffusion_models",
        label: "Diffusion model",
        required: true,
      },
      {
        role: "text_encoder",
        path: "text_encoders",
        label: "T5 text encoder",
        required: true,
        defaultUrl:
          "https://huggingface.co/comfyanonymous/flux_text_encoders/resolve/6af2a98e3f615bdfa612fbd85da93d1ed5f69ef5/t5xxl_fp16.safetensors",
      },
      {
        role: "vae",
        path: "vae",
        label: "VAE",
        required: true,
        defaultUrl:
          "https://huggingface.co/Comfy-Org/Lumina-Image-2/resolve/5b072540ef86570fecb8249c505f23d5bdeb88cd/split_files/vae/ae.safetensors",
      },
    ],
    ...stockSettings("chroma"),
    capabilities: {
      negative: true,
      loras: true,
    },
    defaults: {
      ...stockDefaults("chroma"),
      clipType: "chroma",
      weightDtype: "default",
      auraShift: 1,
    },
  },
]

const ARCH_ITEMS = ARCHES.map((a) => ({ label: a.label, value: a.id }))

/** Creator arch registry types — product metadata (slots/defaults), not IPC DTOs. */
export type { ArchId, ModelSlotDef, ArchDef }
export { ARCHES, ARCH_ITEMS }

/** Type guard: string is a Creator/RecipeArch id (same closed set as IPC). */
export function isArchId(value: string): value is ArchId {
  return isRecipeArch(value)
}

/** Display name for an arch id ("Flux.1" for `flux`); an unknown id is shown as-is. */
export function archLabel(arch: string): string {
  return ARCHES.find((a) => a.id === arch)?.label ?? arch
}
