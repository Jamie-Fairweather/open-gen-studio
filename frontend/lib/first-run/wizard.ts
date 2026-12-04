import type { GpuInfo, SystemSpecs } from "@/lib/host"
import {
  belowHardwareFloor,
  stepAfterStorage as resumeStepAfterStorage,
  type OnboardingState,
  type OnboardingStep,
} from "./helpers"

/** PC facts the wizard reads to decide which step comes next. */
export type FirstRunWizardContext = {
  gpu: GpuInfo | null
  specs: SystemSpecs | null
  /** A data folder was saved before, so Specs can skip straight past Storage. */
  storageChosen: boolean
  hasHfToken: boolean
}

/**
 * Something the user did on the current step. `continue` means the step's main action
 * already finished (folder saved, GPU saved, token saved or skipped, …).
 */
export type FirstRunWizardEvent =
  | { type: "continue" }
  | { type: "back" }
  | { type: "select-blueprint"; blueprintId: string | null }

/**
 * Mixed GPU vendors: inside the wizard the GPU step is shown (again) whenever the PC
 * needs a pick, even with a vendor saved, so the user can change it.
 */
function gpuStepApplies(ctx: FirstRunWizardContext): boolean {
  return Boolean(ctx.gpu?.needsVendorChoice)
}

function stepAfterStorage(ctx: FirstRunWizardContext): OnboardingStep {
  // No saved vendor passed on purpose: see `gpuStepApplies`.
  return resumeStepAfterStorage(ctx.gpu, null)
}

function continueStep(
  state: OnboardingState,
  ctx: FirstRunWizardContext
): OnboardingStep | null {
  switch (state.step) {
    case "specs":
      return ctx.storageChosen ? stepAfterStorage(ctx) : "storage"
    case "storage":
      return stepAfterStorage(ctx)
    case "gpu":
      return "blueprint"
    case "blueprint":
      if (!state.blueprintId) return null
      // A saved token makes the optional HF step pointless.
      return ctx.hasHfToken ? "install" : "hf"
    case "hf":
      return "install"
    case "install":
      return null
  }
}

/**
 * Where Back goes from `step`, or null when the step has no Back. Storage only goes back
 * to Specs on a PC below the hardware floor (otherwise Specs was never shown).
 */
export function firstRunBackStep(
  step: OnboardingStep,
  ctx: FirstRunWizardContext
): OnboardingStep | null {
  switch (step) {
    case "storage":
      return ctx.specs != null && belowHardwareFloor(ctx.specs, ctx.gpu)
        ? "specs"
        : null
    case "gpu":
      return "storage"
    case "blueprint":
      return gpuStepApplies(ctx) ? "gpu" : "storage"
    case "hf":
      return "blueprint"
    case "specs":
    case "install":
      return null
  }
}

/**
 * The first-run wizard's state machine: the next wizard state after `event`. Returns
 * the same object when nothing changes, so callers can skip saving. Continuing past
 * Specs records the bypass; going back to Specs clears it.
 */
export function firstRunWizardTransition(
  state: OnboardingState,
  event: FirstRunWizardEvent,
  ctx: FirstRunWizardContext
): OnboardingState {
  switch (event.type) {
    case "select-blueprint":
      return state.blueprintId === event.blueprintId
        ? state
        : { ...state, blueprintId: event.blueprintId }
    case "back": {
      const step = firstRunBackStep(state.step, ctx)
      if (!step) return state
      return {
        ...state,
        step,
        specsBypassed: step === "specs" ? false : state.specsBypassed,
      }
    }
    case "continue": {
      const step = continueStep(state, ctx)
      if (!step) return state
      return {
        ...state,
        step,
        specsBypassed: state.step === "specs" ? true : state.specsBypassed,
      }
    }
  }
}
