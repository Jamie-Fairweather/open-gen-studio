import { blueprintVramFit } from "@/lib/hardware-fit"
import {
  bytesToGb,
  FIRST_RUN_RECOMMENDED,
  resolveFirstRunStep,
  savedStartMode,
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
  for (const { id } of FIRST_RUN_RECOMMENDED) {
    const row = catalog.find((r) => r.id === id)
    if (row && fits(row)) return row.id
  }
  return catalog.find(fits)?.id ?? catalog[0]?.id ?? null
}

/** Restore first-run step + Blueprint pick from persisted progress and Catalog. */
export function resumeFirstRun(
  input: ResumeFirstRunInput
): ResumeFirstRunResult {
  const step = resolveFirstRunStep({
    persisted: input.persisted,
    gpu: input.gpu,
    savedVendor: input.savedVendor,
    storageChosen: input.storageChosen,
    specs: input.specs,
    chatEnabled: input.chatEnabled,
  })
  const blueprintId = pickFirstRunBlueprintId(
    input.catalog,
    input.persisted?.blueprintId,
    bytesToGb(input.specs?.vramBytes)
  )
  // Chat model and Install carry on with the saved pick only. With none (e.g. the Catalog
  // failed to load) go back to Blueprint, which shows the load error and Retry instead of
  // waiting forever; with one the Catalog no longer lists (a Blueprint an update retired),
  // go back so the user picks again rather than installing a Blueprint they never chose.
  const keepsPick = blueprintId === input.persisted?.blueprintId
  const afterBlueprint = step === "chat-model" || step === "install"
  return {
    step: afterBlueprint && !keepsPick ? "blueprint" : step,
    blueprintId,
    specsBypassed: Boolean(input.persisted?.specsBypassed),
    chatModelId: input.persisted?.chatModelId ?? null,
    // With Chat off the start mode isn't asked for, so an older save isn't read as one.
    startMode: input.chatEnabled
      ? savedStartMode(input.persisted)
      : (input.persisted?.startMode ?? null),
  }
}
