import { DEFAULT_UPSCALE_MODEL_ID } from "@/lib/setting-keys"
import { loraVariantFor } from "@/lib/arch"
import { normalizeControlValues } from "@/lib/control-values"
import { controlNetRequest } from "@/lib/controlnet"
import { layoutRequest } from "@/lib/layout"
import { styleReferenceRequest } from "@/lib/style-reference"
import type { LoraPack, LoraStackEntry } from "@/lib/host"
import { loraAllowedOn, type HelperTarget } from "@/lib/lora-packs"
import { varyRequest } from "@/lib/vary"
import type { BuildGenerateValuesInput } from "./types"

type LoraStackInput = Pick<
  BuildGenerateValuesInput,
  "activeDetail" | "activeArch" | "loraStack" | "loraPacks"
>

/**
 * Whether `entry`'s pack (looked up in `packs`) runs on `blueprint`, whose arch is
 * `arch`: the pack has a variant for it (its own, or one of the arch's LoRA family),
 * and it is the user's own pack or an Official helper for that Blueprint (see
 * `loraAllowedOn`). A pack that is gone runs nowhere.
 */
export function loraRunsOn(
  packs: readonly LoraPack[],
  entry: LoraStackEntry,
  arch: string,
  blueprint: HelperTarget | null | undefined
): boolean {
  const pack = packs.find((p) => p.id === entry.id)
  return (
    pack != null &&
    loraAllowedOn(pack, blueprint) &&
    loraVariantFor(pack.variants, arch) != null
  )
}

/**
 * LoRA stack entries a generate sends: none when the Blueprint takes no LoRAs
 * or has no arch, else the entries whose pack runs on it (an SDXL LoRA runs on
 * Pony and Illustrious too; a helper only on the Blueprints it names).
 */
export function sentLoraStack(input: LoraStackInput): LoraStackEntry[] {
  const arch = input.activeArch
  const detail = input.activeDetail
  if (!arch || !detail?.capabilities?.loras) return []
  return input.loraStack.filter((entry) =>
    loraRunsOn(input.loraPacks, entry, arch, detail)
  )
}

/**
 * Stack entries a generate leaves out because their pack doesn't run on the
 * active Blueprint (no variant for its arch, a helper for another Blueprint, or
 * the pack is gone), so the Studio can say so instead of dropping them
 * silently. Empty when the Blueprint takes no LoRAs at all.
 */
export function skippedLoraStack(input: LoraStackInput): LoraStackEntry[] {
  const arch = input.activeArch
  const detail = input.activeDetail
  if (!arch || !detail?.capabilities?.loras) return []
  return input.loraStack.filter(
    (entry) => !loraRunsOn(input.loraPacks, entry, arch, detail)
  )
}

/** Upscale model id a generate sends, or null when Refine is off. */
export function sentUpscaleModelId(
  input: Pick<
    BuildGenerateValuesInput,
    "studioTab" | "upscaleEnabled" | "upscaleModelId"
  >
): string | null {
  if (input.studioTab !== "image" || !input.upscaleEnabled) return null
  return input.upscaleModelId || DEFAULT_UPSCALE_MODEL_ID
}

/** Compile studio controls into the host generate payload. */
export function buildGenerateValues(
  input: BuildGenerateValuesInput
): Record<string, unknown> {
  // Last guard: every number sent is in the Blueprint's range, never junk.
  const controlValues = normalizeControlValues(
    input.activeDetail?.controls ?? [],
    input.controlValues
  )
  const values: Record<string, unknown> = {
    ...controlValues,
    prompt: input.prompt.trim(),
  }

  const cfgValue = Number(
    controlValues.cfg ??
      input.activeDetail?.controls?.find((c) => c.id === "cfg")?.default ??
      1
  )
  const hasNegativePrompt = Boolean(
    input.activeDetail?.capabilities?.negative && cfgValue > 1
  )
  if (hasNegativePrompt) {
    values.negative = String(input.controlValues.negative ?? "").trim()
  } else {
    delete values.negative
  }

  const loras = sentLoraStack(input)
  if (loras.length > 0) {
    values.loras = loras
  } else {
    delete values.loras
  }

  const upscaleModelId = sentUpscaleModelId(input)
  if (upscaleModelId) {
    values.upscale = {
      modelId: upscaleModelId,
      usdu: input.usduEnabled,
      ...(input.usduEnabled
        ? {
            usduScale: input.usduScale,
            usduSteps: input.usduSteps,
            usduDenoise: input.usduDenoise,
          }
        : {}),
    }
  } else {
    delete values.upscale
  }

  // A reused image's settings may carry the Vary it was made with: only the
  // start image set now is sent.
  const img2img = varyRequest(input)
  if (img2img) {
    values.img2img = img2img
  } else {
    delete values.img2img
  }

  // The same for the control image it was steered by.
  const controlnet = controlNetRequest(input)
  if (controlnet) {
    values.controlnet = controlnet
  } else {
    delete values.controlnet
  }

  // And for the picture whose look it took.
  const styleReference = styleReferenceRequest(input)
  if (styleReference) {
    values.styleReference = styleReference
  } else {
    delete values.styleReference
  }

  // And for the boxes that placed things in it.
  const layout = layoutRequest(input)
  if (layout) {
    values.layout = layout
  } else {
    delete values.layout
  }

  return values
}
