import {
  isInstalled,
  resolveUpscaleModelId,
  restorerName,
} from "@/lib/blueprint-helpers"
import {
  defaultUsduDenoise,
  defaultUsduSteps,
  type Blueprint,
  type GalleryRecipe,
  type UpscaleModelInfo,
  type UpscaleRequest,
} from "@/lib/host"

/** What the Upscale dialog picks for one gallery image (the same knobs as Refine). */
export type UpscalePicks = {
  modelId: string
  usduEnabled: boolean
  usduScale: 2 | 4
  usduSteps: number
  usduDenoise: number
}

/** The installed Blueprint that made the image, if it is still installed. */
export function sourceBlueprint(
  recipe: GalleryRecipe | null,
  blueprints: readonly Blueprint[]
): Blueprint | null {
  const id = recipe?.blueprintId
  if (!id) return null
  return blueprints.find((bp) => bp.id === id) ?? null
}

/**
 * Why Ultimate SD Upscale can't refine this image, or null when it can. The refine
 * samples each tile with the Blueprint that made the image (its models, prompt and
 * seed), so that Blueprint and its models must be installed. A plain upscale needs
 * neither.
 */
export function refineBlockedReason(
  recipe: GalleryRecipe | null,
  blueprints: readonly Blueprint[]
): string | null {
  if (!recipe?.blueprintId) {
    return "This image doesn't say which Blueprint made it, so it can only be upscaled."
  }
  const bp = sourceBlueprint(recipe, blueprints)
  const name = recipe.blueprintName || bp?.name || "Its Blueprint"
  if (!bp) return `${name} isn't installed, so this image can only be upscaled.`
  if (!isInstalled(bp)) {
    return `Install ${name}'s models to refine with it.`
  }
  return null
}

/**
 * Where the dialog starts: the Studio's Refine model, scale and refine switch (off
 * when the image can't be refined), with the stock refine steps and denoise of the
 * image's own arch when it is known.
 */
export function initialUpscalePicks(
  refine: UpscalePicks,
  arch: string | null,
  refineBlocked: boolean
): UpscalePicks {
  return {
    modelId: refine.modelId,
    usduEnabled: refine.usduEnabled && !refineBlocked,
    usduScale: refine.usduScale,
    usduSteps: arch ? defaultUsduSteps(arch) : refine.usduSteps,
    usduDenoise: arch ? defaultUsduDenoise(arch) : refine.usduDenoise,
  }
}

/**
 * The request queued for `picks`. The model resolves like Refine's, and the refine
 * knobs go only when the refine runs (SUPIR and SeedVR2 refine by themselves and
 * ignore it).
 */
export function buildUpscaleRequest(
  picks: UpscalePicks,
  models: readonly UpscaleModelInfo[]
): UpscaleRequest {
  const modelId = resolveUpscaleModelId(models, picks.modelId)
  const restores = restorerName(models.find((m) => m.id === modelId)) !== null
  if (!picks.usduEnabled || restores) return { modelId, usdu: false }
  return {
    modelId,
    usdu: true,
    usduScale: picks.usduScale,
    usduSteps: picks.usduSteps,
    usduDenoise: picks.usduDenoise,
  }
}

/**
 * Why the dialog can't queue the job yet, or null when it can. The upscale model
 * must be downloaded (the host refuses it otherwise); a missing Ultimate SD Upscale
 * node is fine, the job installs it.
 */
export function upscaleNotReadyReason(
  picks: UpscalePicks,
  models: readonly UpscaleModelInfo[]
): string | null {
  const modelId = resolveUpscaleModelId(models, picks.modelId)
  const model = models.find((m) => m.id === modelId)
  if (!model) return "No upscale models are listed yet."
  if (!model.ready) return `Download ${model.name} first.`
  return null
}
