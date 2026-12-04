import { hasMissingModels } from "./missing-models"
import type { PlanGenerateSubmitInput, PlanGenerateSubmitResult } from "./types"

/**
 * Gate a Generate click: Catalog ready, Blueprint Installed and loaded, its
 * LoRAs and upscale model installed, a start image (and a mask or outpaint on
 * it) when the Blueprint needs one, a ControlNet model for a control image,
 * the style reference models for a style picture, and a prompt unless a start
 * image (Vary, inpaint or outpaint) is sent - the picture guides those.
 */
export function planGenerateSubmit(
  input: PlanGenerateSubmitInput
): PlanGenerateSubmitResult {
  if (!input.catalogReady) return { action: "wait-catalog" }
  if (!input.blueprintId) return { action: "pick-blueprint" }
  if (!input.installed && (input.modelsReady ?? 0) < (input.modelCount ?? 1)) {
    return { action: "install-first" }
  }
  if (input.detailState === "loading") return { action: "wait-detail" }
  if (input.detailState === "failed") return { action: "retry-detail" }
  // A job sent with a missing LoRA or upscaler waits its turn, then fails.
  if (input.missingModels && hasMissingModels(input.missingModels)) {
    return { action: "install-models-first", missing: input.missingModels }
  }
  if (input.needsStartImage) return { action: "need-start-image" }
  if (input.needsMask) return { action: "need-mask" }
  if (input.needsControlNetModel) return { action: "need-controlnet-model" }
  if (input.missingStyleModels) {
    return {
      action: "install-style-models-first",
      row: input.missingStyleModels,
    }
  }
  if (!input.prompt.trim() && !input.hasStartImage) {
    return { action: "need-prompt" }
  }
  return { action: "submit", blueprintId: input.blueprintId }
}
