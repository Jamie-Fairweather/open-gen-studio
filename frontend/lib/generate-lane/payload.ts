import { DEFAULT_UPSCALE_MODEL_ID } from "@/components/studio/slices/setting-keys"
import { normalizeControlValues } from "@/lib/control-values"
import type { LoraStackEntry } from "@/lib/host"
import type { BuildGenerateValuesInput } from "./types"

/**
 * LoRA stack entries a generate sends: none when the Blueprint takes no LoRAs
 * or has no arch, else the entries whose pack has a variant for that arch.
 */
export function sentLoraStack(
  input: Pick<
    BuildGenerateValuesInput,
    "activeDetail" | "activeArch" | "loraStack" | "loraPacks"
  >
): LoraStackEntry[] {
  const arch = input.activeArch
  if (!arch || !input.activeDetail?.capabilities?.loras) return []
  return input.loraStack.filter((entry) =>
    input.loraPacks.some(
      (p) => p.id === entry.id && p.variants.some((v) => v.arch === arch)
    )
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

  return values
}
