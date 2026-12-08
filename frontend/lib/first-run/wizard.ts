import type { AppMode } from "@/lib/app-mode"
import type { GpuInfo, PromptToolsModelId, SystemSpecs } from "@/lib/host"
import {
  belowHardwareFloor,
  chatModelRequired,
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
   * Chat mode is on (`chatEnabled()`), so setup asks how to start (Chat or Studio) after
   * Specs, and starting in Chat puts the Chat model step between Blueprint and Install.
   * Off when left out: both steps are skipped.
   */
  chatEnabled?: boolean
}

/**
 * Something the user did on the current step. `continue` means the step's main action
 * already finished (folder saved, GPU saved, …). `back` on Install is "Change Blueprint"
 * (or "Change chat model" when starting in Chat): the caller cancels the setup downloads
 * first. There is no skip: the start-mode and Chat model steps only go on with a pick.
 */
export type FirstRunWizardEvent =
  | { type: "continue" }
  | { type: "back" }
  | { type: "select-start-mode"; startMode: AppMode }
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

/** After the start mode (or Specs, with Chat off): Storage unless a folder is saved. */
function stepAfterMode(ctx: FirstRunWizardContext): FirstRunStep {
  return ctx.storageChosen ? stepAfterStorage(ctx) : "storage"
}

/** The Specs step is where Back ends up, on a PC below the hardware floor. */
function specsIsBehind(ctx: FirstRunWizardContext): boolean {
  return ctx.specs != null && belowHardwareFloor(ctx.specs, ctx.gpu)
}

function continueStep(
  state: FirstRunState,
  ctx: FirstRunWizardContext
): FirstRunStep | null {
  switch (state.step) {
    case "specs":
      return ctx.chatEnabled ? "mode" : stepAfterMode(ctx)
    case "mode":
      return state.startMode ? stepAfterMode(ctx) : null
    case "storage":
      return stepAfterStorage(ctx)
    case "gpu":
      return "blueprint"
    case "blueprint":
      if (!state.blueprintId) return null
      return chatModelRequired(ctx.chatEnabled, state.startMode)
        ? "chat-model"
        : "install"
    case "chat-model":
      return state.chatModelId ? "install" : null
    case "install":
      return null
  }
}

/**
 * Where Back goes from `state`'s step, or null when the step has no Back. The start-mode
 * step (and Storage, with Chat off) only goes back to Specs on a PC below the hardware
 * floor (otherwise Specs was never shown). With Chat on, Storage goes back to the start
 * mode. Install goes back to the Chat model step when starting in Chat, else to
 * Blueprint, so the user can change a pick while ComfyUI keeps installing.
 */
export function firstRunBackStep(
  state: Pick<FirstRunState, "step" | "startMode">,
  ctx: FirstRunWizardContext
): FirstRunStep | null {
  switch (state.step) {
    case "mode":
      return specsIsBehind(ctx) ? "specs" : null
    case "storage":
      if (ctx.chatEnabled) return "mode"
      return specsIsBehind(ctx) ? "specs" : null
    case "gpu":
      return "storage"
    case "blueprint":
      return gpuStepApplies(ctx) ? "gpu" : "storage"
    case "chat-model":
      return "blueprint"
    case "install":
      return chatModelRequired(ctx.chatEnabled, state.startMode)
        ? "chat-model"
        : "blueprint"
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
    case "select-start-mode":
      return state.startMode === event.startMode
        ? state
        : { ...state, startMode: event.startMode }
    case "select-blueprint":
      return state.blueprintId === event.blueprintId
        ? state
        : { ...state, blueprintId: event.blueprintId }
    case "select-chat-model":
      return state.chatModelId === event.chatModelId
        ? state
        : { ...state, chatModelId: event.chatModelId }
    case "back": {
      const step = firstRunBackStep(state, ctx)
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
