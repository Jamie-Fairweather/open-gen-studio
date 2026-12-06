import { blueprintIdOf } from "@/lib/catalog-install"
import { isInstalled } from "@/lib/blueprint-helpers"
import { unfinishedJobs } from "@/lib/download-snapshot"
import type {
  Blueprint,
  DownloadJobView,
  DownloadSnapshot,
  PromptToolsModelId,
  PromptToolsModels,
  RuntimeInstall,
} from "@/lib/host"
import { latestFinishedJob } from "./downloads"
import {
  isComfyInstallFailed,
  isComfyInstalling,
  isComfyReady,
} from "./helpers"

/** What the Install step reads to work out where setup stands. */
export type FirstRunInstallInput = {
  snapshot: DownloadSnapshot
  runtimes: RuntimeInstall[]
  blueprints: Blueprint[]
  blueprintId: string | null
  /**
   * The chat model setup installs with the Blueprint (Chat mode on). Null or left out
   * when there is none to install (Chat off, or nothing picked yet).
   */
  chatModelId?: PromptToolsModelId | null
  /** The Prompt Tools model list, which says whether the chat model is installed. */
  promptToolsModels?: PromptToolsModels | null
}

/** Where the first-run install stands, read from the runtimes, Catalog and download queue. */
export type FirstRunInstallStatus = {
  /** ComfyUI's install job finished (extensions included). */
  runtimeReady: boolean
  runtimeInstalling: boolean
  /** A runtime job is running or queued. Configure marks ComfyUI ready before it ends. */
  runtimeJobPending: boolean
  /** The ComfyUI install failed, by its saved state or by a failed runtime job. */
  runtimeFailed: boolean
  /** The picked Blueprint, or null when the Catalog doesn't have it. */
  blueprint: Blueprint | null
  blueprintInstalled: boolean
  /** The picked Blueprint's job, while it is the active download. */
  activeBlueprintJob: DownloadJobView | null
  /** The picked Blueprint's job is running (and not failed) or queued. */
  blueprintJobPending: boolean
  /** The picked Blueprint's running, paused or queued job: what "Change Blueprint" cancels. */
  pendingBlueprintJob: DownloadJobView | null
  /**
   * The picked Blueprint's last job failed, once ComfyUI is done. A cancelled one isn't a
   * failure: in setup only "Change Blueprint" cancels, and picking it again starts afresh.
   */
  blueprintJobFailed: boolean
  /** The picked chat model's file is installed; false when there is no chat model to install. */
  chatModelInstalled: boolean
  /** The picked chat model's running, paused or queued (and not failed) job. */
  pendingChatModelJob: DownloadJobView | null
  /** The picked chat model's job is running (and not failed) or queued. */
  chatModelJobPending: boolean
  /** The picked chat model's last job failed, once ComfyUI is done (like the Blueprint's). */
  chatModelJobFailed: boolean
  /**
   * The setup job Pause / Resume acts on: ComfyUI's while it installs, else the picked
   * Blueprint's, else the chat model's. Null while none has a job running, paused or
   * queued.
   */
  setupJob: DownloadJobView | null
  /** The message for whatever failed, or null while nothing has. */
  error: string | null
  /** The Install step's heading. */
  title: string
}

/** Work out where the first-run install stands. Pure: the overlay maps store state in. */
export function deriveFirstRunInstall(
  input: FirstRunInstallInput
): FirstRunInstallStatus {
  const { snapshot, runtimes, blueprints, blueprintId } = input
  const chatModelId = input.chatModelId ?? null
  const comfy = runtimes.find((r) => r.engine === "comfyui")
  const runtimeReady = isComfyReady(runtimes)
  const blueprint = blueprintId
    ? (blueprints.find((b) => b.id === blueprintId) ?? null)
    : null
  const blueprintInstalled = Boolean(blueprint && isInstalled(blueprint))

  const isPickedBlueprintJob = (job: DownloadJobView) =>
    job.kind === "blueprint" &&
    blueprintId != null &&
    blueprintIdOf(job) === blueprintId
  const isRuntimeJob = (job: DownloadJobView) => job.kind === "runtime"
  const isChatModelJob = (job: DownloadJobView) =>
    chatModelId != null &&
    job.spec.kind === "prompt-tools" &&
    job.spec.provider === chatModelId
  const chatModelInstalled = Boolean(
    chatModelId &&
    input.promptToolsModels?.models.some((m) => m.id === chatModelId && m.ready)
  )

  // A paused job is still this setup's job: it waits for Resume, not for a new start.
  const unfinished = unfinishedJobs(snapshot)
  const activeBlueprintJob =
    [snapshot.active, ...snapshot.paused].find(
      (job): job is DownloadJobView => job != null && isPickedBlueprintJob(job)
    ) ?? null
  // A job that already reads "error" is done, wherever a snapshot lists it.
  const pendingBlueprintJob =
    unfinished.find(
      (job) => isPickedBlueprintJob(job) && job.status !== "error"
    ) ?? null
  const blueprintJobPending = pendingBlueprintJob != null
  const pendingChatModelJob =
    unfinished.find((job) => isChatModelJob(job) && job.status !== "error") ??
    null
  const chatModelJobPending = pendingChatModelJob != null
  const pendingRuntimeJob = unfinished.find(isRuntimeJob) ?? null
  const runtimeJobPending = pendingRuntimeJob != null

  // A failed job leaves the active slot for history, so look there too — otherwise
  // setup waits forever on a job that already failed.
  const failedRuntimeJob = runtimeJobPending
    ? null
    : failedJob(latestFinishedJob(snapshot, isRuntimeJob), ["error"])
  // Only once ComfyUI is done: the Blueprint download hasn't started before that.
  const failedBlueprintJob =
    blueprintJobPending || !runtimeReady || runtimeJobPending
      ? null
      : (failedJob(activeBlueprintJob, ["error"]) ??
        failedJob(latestFinishedJob(snapshot, isPickedBlueprintJob), ["error"]))
  // Same rules as the Blueprint: it only starts once ComfyUI is done.
  const failedChatModelJob =
    chatModelJobPending || !runtimeReady || runtimeJobPending
      ? null
      : (failedJob(unfinished.find(isChatModelJob) ?? null, ["error"]) ??
        failedJob(latestFinishedJob(snapshot, isChatModelJob), ["error"]))

  // A queued or running runtime job is a fresh attempt: the saved "failed" from the last
  // one stays until that job starts, and must not show as an error meanwhile.
  const comfyFailed = !runtimeJobPending && isComfyInstallFailed(runtimes)
  return {
    runtimeReady,
    runtimeInstalling: isComfyInstalling(runtimes),
    runtimeJobPending,
    runtimeFailed: comfyFailed || failedRuntimeJob != null,
    blueprint,
    blueprintInstalled,
    activeBlueprintJob,
    blueprintJobPending,
    pendingBlueprintJob,
    blueprintJobFailed: failedBlueprintJob != null,
    chatModelInstalled,
    pendingChatModelJob,
    chatModelJobPending,
    chatModelJobFailed: failedChatModelJob != null,
    setupJob: pendingRuntimeJob ?? pendingBlueprintJob ?? pendingChatModelJob,
    error: comfyFailed
      ? comfy?.error || "ComfyUI install failed"
      : failedRuntimeJob
        ? failedRuntimeJob.error || "ComfyUI install failed"
        : failedBlueprintJob
          ? failedBlueprintJob.error || "Blueprint install failed"
          : failedChatModelJob
            ? failedChatModelJob.error || "Chat model install failed"
            : null,
    // One title for the whole setup install: the bar under it tracks ComfyUI, the
    // Blueprint and the chat model together, and the step list names each part.
    // Configure marks the runtime ready before the extensions step finishes, so a running
    // or queued runtime job still counts as installing.
    title:
      !runtimeReady ||
      runtimeJobPending ||
      (blueprint && !blueprintInstalled) ||
      (chatModelId && !chatModelInstalled)
        ? "Installing"
        : "Finishing setup",
  }
}

function failedJob(
  job: DownloadJobView | null,
  statuses: readonly string[]
): DownloadJobView | null {
  return job && statuses.includes(job.status) ? job : null
}
