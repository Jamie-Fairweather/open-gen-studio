import type { GpuInfo, PromptToolsModelId, SystemSpecs } from "@/lib/host"
import {
  belowHardwareFloor,
  stepAfterStorage as resumeStepAfterStorage,
  type FirstRunState,
  type FirstRunStep,
} from "./helpers"

/** PC facts the wizard reads to decide which step comes next. */
export type FirstRunWizardContext = {
  gpu: GpuInfo | null
  specs: SystemSpecs | null
  /** A data folder was saved before, so Specs can skip straight past Storage. */
  storageChosen: boolean
  /**
   * Chat mode is on (`chatEnabled()`), so the Chat model step sits between Blueprint and
   * Install. Off when left out: the step is skipped.
   */
  chatEnabled?: boolean
}

/**
 * Something the user did on the current step. `continue` means the step's main action
 * already finished (folder saved, GPU saved, …). `back` on Install is "Change Blueprint"
 * (or "Change chat model" with Chat on): the caller cancels the setup downloads first.
 * There is no skip: the Chat model step only goes on with a pick.
 */
export type FirstRunWizardEvent =
  | { type: "continue" }
  | { type: "back" }
  | { type: "select-blueprint"; blueprintId: string | null }
  | { type: "select-chat-model"; chatModelId: PromptToolsModelId | null }

/**
 * Mixed GPU vendors: inside the wizard the GPU step is shown (again) whenever the PC
 * needs a pick, even with a vendor saved, so the user can change it.
 */
function gpuStepApplies(ctx: FirstRunWizardContext): boolean {
  return Boolean(ctx.gpu?.needsVendorChoice)
}

function stepAfterStorage(ctx: FirstRunWizardContext): FirstRunStep {
  // No saved vendor passed on purpose: see `gpuStepApplies`.
  return resumeStepAfterStorage(ctx.gpu, null)
}

function continueStep(
  state: FirstRunState,
  ctx: FirstRunWizardContext
): FirstRunStep | null {
  switch (state.step) {
    case "specs":
      return ctx.storageChosen ? stepAfterStorage(ctx) : "storage"
    case "storage":
      return stepAfterStorage(ctx)
    case "gpu":
      return "blueprint"
    case "blueprint":
      if (!state.blueprintId) return null
      return ctx.chatEnabled ? "chat-model" : "install"
    case "chat-model":
      return state.chatModelId ? "install" : null
    case "install":
      return null
  }
}

/**
 * Where Back goes from `step`, or null when the step has no Back. Storage only goes back
 * to Specs on a PC below the hardware floor (otherwise Specs was never shown). Install goes
 * back to the Chat model step with Chat on, else to Blueprint, so the user can change a
 * pick while ComfyUI keeps installing.
 */
export function firstRunBackStep(
  step: FirstRunStep,
  ctx: FirstRunWizardContext
): FirstRunStep | null {
  switch (step) {
    case "storage":
      return ctx.specs != null && belowHardwareFloor(ctx.specs, ctx.gpu)
        ? "specs"
        : null
    case "gpu":
      return "storage"
    case "blueprint":
      return gpuStepApplies(ctx) ? "gpu" : "storage"
    case "chat-model":
      return "blueprint"
    case "install":
      return ctx.chatEnabled ? "chat-model" : "blueprint"
    case "specs":
      return null
  }
}

/**
 * The first-run wizard's state machine: the next wizard state after `event`. Returns
 * the same object when nothing changes, so callers can skip saving. Continuing past
 * Specs records the bypass; going back to Specs clears it.
 */
export function firstRunWizardTransition(
  state: FirstRunState,
  event: FirstRunWizardEvent,
  ctx: FirstRunWizardContext
): FirstRunState {
  switch (event.type) {
    case "select-blueprint":
      return state.blueprintId === event.blueprintId
        ? state
        : { ...state, blueprintId: event.blueprintId }
    case "select-chat-model":
      return state.chatModelId === event.chatModelId
        ? state
        : { ...state, chatModelId: event.chatModelId }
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
