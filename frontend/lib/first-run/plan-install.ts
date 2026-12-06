import type { FirstRunStep } from "./helpers"
import type {
  PlanFirstRunInstallInput,
  PlanFirstRunInstallResult,
} from "./types"

const WAIT: PlanFirstRunInstallResult = { action: "wait" }

/**
 * The ComfyUI download may start on this step: storage and the GPU are chosen by then,
 * which is all its install needs, so it runs while the user picks a Blueprint (and the
 * chat model).
 */
export function comfyInstallCanStart(step: FirstRunStep): boolean {
  return step === "blueprint" || step === "chat-model" || step === "install"
}

/**
 * Decide the next first-run install kick. ComfyUI starts from the Blueprint step on; the
 * Blueprint download starts on Install once ComfyUI is done, and with Chat mode on the
 * chat model download starts with it. Setup is done once ComfyUI, the Blueprint and (with
 * Chat on) the chat model are all installed. The overlay maps snapshot/jobs to booleans.
 */
export function planFirstRunInstall(
  input: PlanFirstRunInstallInput
): PlanFirstRunInstallResult {
  if (input.hidden || !comfyInstallCanStart(input.step)) return WAIT
  const onInstall =
    input.step === "install" &&
    input.blueprintId != null &&
    (!input.chatModelRequired || input.chatModelId != null)
  const runtimeDone = input.runtimeReady && !input.runtimeRestart
  const chatModelDone = !input.chatModelRequired || input.chatModelInstalled

  if (
    onInstall &&
    runtimeDone &&
    input.blueprintFound &&
    input.blueprintInstalled &&
    chatModelDone
  ) {
    return { action: "done" }
  }

  if (!runtimeDone) {
    // A restart replaces the failed or cancelled install, so its error doesn't count.
    if (input.runtimeError && !input.runtimeRestart) {
      return { action: "reset-runtime-started" }
    }
    if (
      input.runtimeJobPending ||
      input.runtimeInstalling ||
      input.runtimeStarted
    ) {
      return WAIT
    }
    // A failed request stays on screen until Retry; any re-render must not re-kick it.
    if (input.requestFailed) return WAIT
    return { action: "start-runtime" }
  }

  if (!onInstall || input.runtimeJobPending) return WAIT
  // The Blueprint goes first; once it has nothing to do, the chat model is started too,
  // so both downloads are queued together.
  const blueprint = planBlueprintDownload(input)
  if (blueprint.action !== "wait" || !input.chatModelRequired) return blueprint
  return planChatModelDownload(input)
}

function planBlueprintDownload(
  input: PlanFirstRunInstallInput
): PlanFirstRunInstallResult {
  if (input.blueprintJobError) return { action: "reset-blueprint-started" }
  if (
    !input.blueprintFound ||
    input.blueprintInstalled ||
    input.blueprintStarted
  ) {
    return WAIT
  }
  if (input.blueprintJobQueued) return { action: "mark-blueprint-queued" }
  if (input.requestFailed) return WAIT
  return { action: "start-blueprint" }
}

function planChatModelDownload(
  input: PlanFirstRunInstallInput
): PlanFirstRunInstallResult {
  if (input.chatModelJobError) return { action: "reset-chat-model-started" }
  if (input.chatModelInstalled || input.chatModelStarted) return WAIT
  if (input.chatModelJobQueued) return { action: "mark-chat-model-queued" }
  if (input.requestFailed) return WAIT
  return { action: "start-chat-model" }
}
