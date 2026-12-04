import { blueprintVramFit } from "@/lib/hardware-fit"
import {
  bytesToGb,
  ONBOARDING_RECOMMENDED,
  resolveOnboardingStep,
} from "./helpers"
import type {
  FirstRunCatalogRow,
  ResumeFirstRunInput,
  ResumeFirstRunResult,
} from "./types"

/**
 * First-run Blueprint pick: the preferred id when the Catalog has it, else the best
 * recommendation that fits `vramGb`, else the first row that fits, else the first row.
 * Unknown VRAM counts as fitting.
 */
export function pickFirstRunBlueprintId(
  catalog: readonly FirstRunCatalogRow[],
  preferred: string | null | undefined,
  vramGb: number | null = null
): string | null {
  if (preferred && catalog.some((row) => row.id === preferred)) {
    return preferred
  }
  const fits = (row: FirstRunCatalogRow) =>
    blueprintVramFit(row.minimumVramGb, vramGb) !== "needs-more"
  for (const { id } of ONBOARDING_RECOMMENDED) {
    const row = catalog.find((r) => r.id === id)
    if (row && fits(row)) return row.id
  }
  return catalog.find(fits)?.id ?? catalog[0]?.id ?? null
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
    input.persisted?.blueprintId,
    bytesToGb(input.specs?.vramBytes)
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
    specsBypassed: Boolean(input.persisted?.specsBypassed),
  }
}
