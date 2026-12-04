import type { OnboardingStep } from "./helpers"
import type {
  PlanFirstRunInstallInput,
  PlanFirstRunInstallResult,
} from "./types"

/**
 * The ComfyUI download may start on this step: storage and the GPU are chosen by then,
 * which is all its install needs, so it runs while the user picks a Blueprint.
 */
export function comfyInstallCanStart(step: OnboardingStep): boolean {
  return step === "blueprint" || step === "install"
}

/**
 * Decide the next first-run install kick. ComfyUI starts from the Blueprint step on; the
 * Blueprint download starts on Install once ComfyUI is done. The overlay maps
 * snapshot/jobs to booleans.
 */
export function planFirstRunInstall(
  input: PlanFirstRunInstallInput
): PlanFirstRunInstallResult {
  if (input.hidden || !comfyInstallCanStart(input.step)) {
    return { action: "wait" }
  }
  const onInstall = input.step === "install" && input.blueprintId != null
  const runtimeDone = input.runtimeReady && !input.runtimeRestart

  if (
    onInstall &&
    runtimeDone &&
    input.blueprintFound &&
    input.blueprintInstalled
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
      return { action: "wait" }
    }
    // A failed request stays on screen until Retry; any re-render must not re-kick it.
    if (input.requestFailed) return { action: "wait" }
    return { action: "start-runtime" }
  }

  if (!onInstall || input.runtimeJobPending) return { action: "wait" }
  if (input.blueprintJobError) return { action: "reset-blueprint-started" }
  if (
    !input.blueprintFound ||
    input.blueprintInstalled ||
    input.blueprintStarted
  ) {
    return { action: "wait" }
  }
  if (input.blueprintJobQueued) return { action: "mark-blueprint-queued" }
  if (input.requestFailed) return { action: "wait" }
  return { action: "start-blueprint" }
}
