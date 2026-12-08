import type { GpuInfo, PromptToolsModelId, SystemSpecs } from "@/lib/host"
import type { FirstRunState, FirstRunStep } from "./helpers"

/**
 * First-run overlay flags `planFirstRunInstall` reads to start Comfy, the Blueprint and
 * the chat model.
 */
export type PlanFirstRunInstallInput = {
  step: FirstRunStep
  blueprintId: string | null
  hidden: boolean
  runtimeReady: boolean
  runtimeError: boolean
  runtimeJobPending: boolean
  runtimeInstalling: boolean
  runtimeStarted: boolean
  /**
   * ComfyUI must be installed again (the GPU pick changed after its install began), so
   * an install already there or finished doesn't count.
   */
  runtimeRestart: boolean
  blueprintFound: boolean
  blueprintInstalled: boolean
  blueprintJobError: boolean
  blueprintJobQueued: boolean
  blueprintStarted: boolean
  /**
   * Chat mode is on and the user starts in Chat (`chatModelRequired`): setup also
   * installs the chat model picked on the Chat model step, and isn't done until it is
   * installed too.
   */
  chatModelRequired: boolean
  /** The picked chat model, or null before a pick. */
  chatModelId: PromptToolsModelId | null
  chatModelInstalled: boolean
  chatModelJobError: boolean
  chatModelJobQueued: boolean
  chatModelStarted: boolean
  /** An install request failed and its error is showing: wait for Retry, don't re-kick. */
  requestFailed: boolean
}

/** Next first-run install action (start, wait, reset a stale started flag). */
export type PlanFirstRunInstallResult =
  | { action: "done" }
  | { action: "wait" }
  | { action: "reset-runtime-started" }
  | { action: "reset-blueprint-started" }
  | { action: "mark-blueprint-queued" }
  | { action: "reset-chat-model-started" }
  | { action: "mark-chat-model-queued" }
  | { action: "start-runtime" }
  | { action: "start-blueprint" }
  | { action: "start-chat-model" }

/** Persisted first-run + host facts used to pick the resume step. */
export type ResumeFirstRunInput = {
  persisted: FirstRunState | null
  gpu: GpuInfo | null
  savedVendor: string | null | undefined
  storageChosen: boolean
  specs: SystemSpecs | null
  catalog: readonly FirstRunCatalogRow[]
  /**
   * Chat mode is on, so setup asks how to start, and for a chat model when starting in
   * Chat. Off when left out.
   */
  chatEnabled?: boolean
}

/** The Blueprint fields the first-run default pick reads (id, and VRAM need when known). */
export type FirstRunCatalogRow = {
  id: string
  minimumVramGb?: number | null
}

/** Step / Blueprint / skip flags after a cold start or settings reopen. */
export type ResumeFirstRunResult = FirstRunState
