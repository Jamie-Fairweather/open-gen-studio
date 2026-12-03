import { ONBOARDING_RECOMMENDED, resolveOnboardingStep } from "./helpers"
import type { ResumeFirstRunInput, ResumeFirstRunResult } from "./types"

/** First-run Blueprint pick: the preferred id when the Catalog has it, else the top recommendation, else the first row. */
export function pickFirstRunBlueprintId(
  catalog: readonly { id: string }[],
  preferred: string | null | undefined
): string | null {
  if (preferred && catalog.some((row) => row.id === preferred)) {
    return preferred
  }
  const recommendedId = ONBOARDING_RECOMMENDED[0]?.id
  return (
    catalog.find((row) => row.id === recommendedId)?.id ??
    catalog[0]?.id ??
    null
  )
}

/** Restore first-run step + Blueprint pick from persisted progress and Catalog. */
export function resumeFirstRun(
  input: ResumeFirstRunInput
): ResumeFirstRunResult {
  const step = resolveOnboardingStep({
    persisted: input.persisted,
    gpu: input.gpu,
    savedVendor: input.savedVendor,
    storageChosen: input.storageChosen,
    specs: input.specs,
  })
  const blueprintId = pickFirstRunBlueprintId(
    input.catalog,
    input.persisted?.blueprintId
  )
  // HF and Install need a pick; with none (e.g. the Catalog failed to load) go back to
  // Blueprint, which shows the load error and Retry instead of waiting forever.
  const needsPick = step === "hf" || step === "install"
  return {
    step:
      needsPick && !blueprintId
        ? "blueprint"
        : step === "hf" && input.hasHfToken
          ? "install"
          : step,
    blueprintId,
    hfSkipped: Boolean(input.persisted?.hfSkipped),
    specsBypassed: Boolean(input.persisted?.specsBypassed),
  }
}
