"use client"

import { useEffect, useEffectEvent, useRef, useState } from "react"
import type { BlueprintInstallRequest } from "@/components/studio/slices/settings"
import { useStudioStore } from "@/components/studio/store"
import { pushStudioPath } from "@/components/studio/studio-router"
import { CHAT_PATH, SETTING_LAST_MODE } from "@/lib/app-mode"
import { isInstalled } from "@/lib/blueprint-helpers"
import { unfinishedJobs } from "@/lib/download-snapshot"
import {
  deriveFirstRunInstall,
  planFirstRunInstall,
  snapshotHasJob,
  type FirstRunInstallStatus,
  type FirstRunStep,
} from "@/lib/first-run"
import {
  ensureDownload,
  listDownloads,
  setPromptToolsModel,
  setSetting,
  type DownloadSnapshot,
  type EnsureResult,
  type PromptToolsModelId,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"

/**
 * After a Blueprint install request succeeds, its download job must show up in the
 * queue within this long; otherwise setup shows an error with Retry instead of waiting.
 */
const BLUEPRINT_JOB_WATCHDOG_MS = 20_000
const BLUEPRINT_JOB_MISSING_ERROR =
  "The Blueprint download didn't start. Tap Retry."
const CHAT_MODEL_JOB_MISSING_ERROR =
  "The chat model download didn't start. Tap Retry."

/**
 * "Change Blueprint" waits this long for a cancelled download to stop before leaving
 * Install, checking every `CANCEL_POLL_MS`. A running job stops at its next check.
 */
const CANCEL_SETTLE_MS = 10_000
const CANCEL_POLL_MS = 250

/** The Install step's live state and actions, from `useFirstRunInstall`. */
export type FirstRunInstall = {
  status: FirstRunInstallStatus
  /** What failed (a request or a job), or null. Shows Retry. */
  error: string | null
  retry: () => void
  /** Forget this session's install attempts (when the overlay closes). */
  reset: () => void
  /**
   * Pause the setup job (`status.setupJob`): ComfyUI's, else the Blueprint's, else the
   * chat model's. The chat model's job is paused with the Blueprint's, so it doesn't
   * download on while setup shows as paused.
   */
  pause: () => Promise<void>
  /** Resume the paused setup job (and the chat model's with it). */
  resume: () => Promise<void>
  /** A Pause, Resume or Change Blueprint request is in flight. */
  controlBusy: boolean
  /**
   * Cancel the picked Blueprint's and chat model's downloads (ComfyUI carries on), wait
   * for them to stop, then call `leave` to go back a step. A failed cancel shows as the
   * error instead and stays on Install.
   */
  changeBlueprint: (leave: () => void) => Promise<void>
  /**
   * The GPU pick changed: cancel a ComfyUI install that started with the old one and
   * install it again with the new one. Nothing happens when ComfyUI never started.
   */
  restartRuntime: () => Promise<void>
}

function errorMessage(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

/**
 * Let a setup step run on its own. Each step shows its expected failures itself; anything
 * else still reaches `showError` (Install's error with Retry) rather than vanishing.
 */
function runStep(step: Promise<unknown>, showError: (message: string) => void) {
  step.catch((e: unknown) => showError(errorMessage(e)))
}

const jobIsPending = (snap: DownloadSnapshot, jobId: string) =>
  unfinishedJobs(snap).some((j) => j.id === jobId)

/**
 * Drives the first-run install: starts ComfyUI as soon as the wizard reaches the
 * Blueprint step, then the picked Blueprint on Install (with the picked chat model when
 * starting in Chat), watches for a job that never appears, and saves first-run as done
 * once everything is installed, saving the chat model as the active Prompt Tools model
 * and opening Chat when the user starts there. `planFirstRunInstall` decides each move. Also offers Pause / Resume and Change
 * Blueprint for Install.
 */
export function useFirstRunInstall({
  step,
  blueprintId,
  chatModelRequired = false,
  chatModelId = null,
  landInChat = false,
  hidden,
}: {
  step: FirstRunStep
  blueprintId: string | null
  /**
   * Chat mode is on and the user starts in Chat: setup also installs `chatModelId` and
   * waits for it.
   */
  chatModelRequired?: boolean
  /** The chat model picked on the Chat model step, or null before a pick. */
  chatModelId?: PromptToolsModelId | null
  /** The user starts in Chat: once setup is done, the app opens the Chat page. */
  landInChat?: boolean
  /** The overlay isn't showing: never start anything. */
  hidden: boolean
}): FirstRunInstall {
  const firstRunComplete = useStudioStore((s) => s.firstRunComplete)
  const promptToolsModels = useStudioStore((s) => s.promptToolsModels)
  const refreshPromptToolsModels = useStudioStore(
    (s) => s.refreshPromptToolsModels
  )
  const markFirstRunComplete = useStudioStore((s) => s.markFirstRunComplete)
  const reloadBlueprints = useStudioStore((s) => s.reloadBlueprints)
  const blueprints = useStudioStore((s) => s.blueprints)
  const runtimes = useStudioStore((s) => s.runtimes)
  const setRuntimeBusy = useStudioStore((s) => s.setRuntimeBusy)
  const downloadSnapshot = useStudioStore((s) => s.downloadSnapshot)
  const setDownloadSnapshot = useStudioStore((s) => s.setDownloadSnapshot)
  const handleInstallComfy = useStudioStore((s) => s.handleInstallComfy)
  const requestBlueprintInstall = useStudioStore(
    (s) => s.requestBlueprintInstall
  )
  const selectBlueprint = useStudioStore((s) => s.selectBlueprint)
  const pauseDownload = useStudioStore((s) => s.pauseDownload)
  const resumeDownload = useStudioStore((s) => s.resumeDownload)
  const cancelDownload = useStudioStore((s) => s.cancelDownload)

  const [requestError, setRequestError] = useState<string | null>(null)
  const [installKick, setInstallKick] = useState(0)
  const [controlBusy, setControlBusy] = useState(false)
  // Install stays on screen while its Blueprint download is cancelled; meanwhile it
  // must not start that Blueprint again.
  const [changingBlueprint, setChangingBlueprint] = useState(false)
  const [runtimeRestart, setRuntimeRestart] = useState(false)
  const installStartedRef = useRef({
    comfy: false,
    blueprint: false,
    chatModel: false,
  })
  // Setup is being finished (`finishSetup` is saving the chat model choice).
  const finishingRef = useRef(false)
  // Bumped per chat model request and on reset, like `blueprintAttemptRef`.
  const chatModelAttemptRef = useRef(0)
  // The chat model request still on its way, if any (Change Blueprint cancels its job).
  const chatModelInFlightRef = useRef<Promise<EnsureResult | null> | null>(null)
  // Bumped per Blueprint request and on reset, so a late answer from an older
  // request never overwrites newer state.
  const blueprintAttemptRef = useRef(0)
  // The Blueprint request still on its way, if any. Change Blueprint waits for it: once
  // it lands it has queued a job, and that job must be cancelled too.
  const blueprintInFlightRef = useRef<Promise<BlueprintInstallRequest> | null>(
    null
  )
  // Bumped on reset and on a restart, so an older ComfyUI request's answer is ignored.
  const runtimeAttemptRef = useRef(0)
  /** The last accepted Blueprint request; arms the "no job appeared" watchdog. */
  const [blueprintRequest, setBlueprintRequest] = useState<{
    id: string
    jobId: string | null
    /** `blueprintAttemptRef` value of the request; a newer one replaces it. */
    attempt: number
  } | null>(null)

  const activeChatModelId = chatModelRequired ? chatModelId : null
  const status = deriveFirstRunInstall({
    snapshot: downloadSnapshot,
    runtimes,
    blueprints,
    blueprintId,
    chatModelId: activeChatModelId,
    promptToolsModels,
  })
  const error = requestError ?? (step === "install" ? status.error : null)
  // While Change Blueprint cancels, plan as if already back on the Blueprint step:
  // ComfyUI carries on, the Blueprint doesn't start again.
  const planStep: FirstRunStep =
    changingBlueprint && step === "install" ? "blueprint" : step

  // Armed after a request succeeded until its job shows up (or the pack is on disk).
  const blueprintWatchdogArmed =
    planStep === "install" &&
    !hidden &&
    blueprintRequest != null &&
    blueprintRequest.id === blueprintId &&
    !status.blueprintInstalled &&
    !error &&
    !(
      blueprintRequest.jobId != null &&
      snapshotHasJob(downloadSnapshot, blueprintRequest.jobId)
    )

  const currentPlan = useEffectEvent(() =>
    planFirstRunInstall({
      step: planStep,
      blueprintId,
      hidden,
      runtimeReady: status.runtimeReady,
      runtimeError: status.runtimeFailed,
      runtimeJobPending: status.runtimeJobPending,
      runtimeInstalling: status.runtimeInstalling,
      runtimeStarted: installStartedRef.current.comfy,
      runtimeRestart,
      blueprintFound: status.blueprint != null,
      blueprintInstalled: status.blueprintInstalled,
      blueprintJobError: status.blueprintJobFailed,
      blueprintJobQueued: status.blueprintJobPending,
      blueprintStarted: installStartedRef.current.blueprint,
      chatModelRequired,
      chatModelId: activeChatModelId,
      chatModelInstalled: status.chatModelInstalled,
      chatModelJobError: status.chatModelJobFailed,
      chatModelJobQueued: status.chatModelJobPending,
      chatModelStarted: installStartedRef.current.chatModel,
      requestFailed: requestError != null,
    })
  )

  function reset() {
    installStartedRef.current = {
      comfy: false,
      blueprint: false,
      chatModel: false,
    }
    blueprintAttemptRef.current += 1
    chatModelAttemptRef.current += 1
    runtimeAttemptRef.current += 1
    setBlueprintRequest(null)
    setRequestError(null)
    setChangingBlueprint(false)
    setRuntimeRestart(false)
  }

  /**
   * Save the picked chat model as the one Chat and the Prompt Tools run (the
   * `prompt_tools_model` setting; the host only takes an installed model, so this waits
   * for setup to be done), then save first-run as done. A failed save is said but doesn't
   * hold setup up: the host falls back to an installed model.
   */
  async function finishSetup(chatModel: PromptToolsModelId | null) {
    // The effect below can fire again while the chat model save is on its way (a
    // Catalog reload re-renders): finish once.
    if (finishingRef.current) return
    finishingRef.current = true
    try {
      if (chatModel) {
        try {
          await setPromptToolsModel(chatModel)
        } catch (e) {
          notifyHostError(e, "Couldn't save the chat model choice")
        }
        // The store keeps the last answer when the read fails, so this never rejects.
        refreshPromptToolsModels().catch(() => {})
      }
      // The mode setup lands in is the mode the app was last in, so the next launch opens
      // in it ("Where I left off"), whatever page the studio behind the wizard showed.
      await setSetting(SETTING_LAST_MODE, landInChat ? "chat" : "studio").catch(
        (e: unknown) =>
          notifyHostError(e, "Couldn't save how you want to start")
      )
      await markFirstRunComplete()
      // The studio behind the wizard opened on Studio's page; open the mode picked.
      if (landInChat) pushStudioPath(CHAT_PATH)
    } finally {
      finishingRef.current = false
    }
  }

  const finishSetupFromEffect = useEffectEvent(finishSetup)

  // Finish first-run once Runtime + Blueprint (and the chat model, with Chat on) are all
  // Installed: save the flag, so the wizard never comes back (even if every Blueprint is
  // uninstalled later).
  useEffect(() => {
    if (firstRunComplete === true) return
    if (currentPlan().action !== "done" || !blueprintId) return
    selectBlueprint(blueprintId)
    runStep(finishSetupFromEffect(activeChatModelId), setRequestError)
  }, [
    step,
    blueprintId,
    activeChatModelId,
    hidden,
    runtimes,
    blueprints,
    promptToolsModels,
    selectBlueprint,
    markFirstRunComplete,
    firstRunComplete,
  ])

  /**
   * Ask for the ComfyUI install. Only the newest attempt's outcome counts, so an older
   * request finishing late (after a reset or a restart) changes nothing.
   */
  async function startRuntimeInstall() {
    const attempt = runtimeAttemptRef.current
    installStartedRef.current.comfy = true
    try {
      await handleInstallComfy()
      const snap = await listDownloads()
      setDownloadSnapshot(snap)
      const hasRuntime = unfinishedJobs(snap).some((j) => j.kind === "runtime")
      if (!hasRuntime) {
        throw new Error(
          "ComfyUI install did not queue a download job. Tap Retry."
        )
      }
      if (attempt === runtimeAttemptRef.current) setRuntimeRestart(false)
    } catch (e) {
      if (attempt !== runtimeAttemptRef.current) return
      installStartedRef.current.comfy = false
      setRuntimeBusy(false)
      setRequestError(errorMessage(e))
    }
  }

  const startRuntimeFromEffect = useEffectEvent(() => startRuntimeInstall())

  // Kick Runtime install from the Blueprint step on. Moving to Install mid-request
  // re-runs this effect; the request carries on and still reports its own failure.
  useEffect(() => {
    const action = currentPlan().action
    if (action === "reset-runtime-started") {
      installStartedRef.current.comfy = false
      return
    }
    if (action !== "start-runtime") return
    // Async so its state updates land after the effect, not inside it.
    runStep(
      (async () => {
        await startRuntimeFromEffect()
      })(),
      setRequestError
    )
  }, [
    step,
    blueprintId,
    hidden,
    runtimes,
    status.runtimeFailed,
    status.runtimeJobPending,
    runtimeRestart,
    installKick,
  ])

  /**
   * Request the picked Blueprint's download. A failure shows in the overlay with Retry
   * (the store returns it instead of only toasting under the overlay).
   */
  async function startBlueprintInstall(id: string) {
    blueprintAttemptRef.current += 1
    const attempt = blueprintAttemptRef.current
    installStartedRef.current.blueprint = true
    const request = requestBlueprintInstall(id, { notify: false })
    blueprintInFlightRef.current = request
    const result = await request
    if (blueprintInFlightRef.current === request) {
      blueprintInFlightRef.current = null
    }
    // A newer request or a reset happened meanwhile — its state wins.
    if (attempt !== blueprintAttemptRef.current) return
    if (!result.ok) {
      installStartedRef.current.blueprint = false
      setBlueprintRequest(null)
      setRequestError(result.error)
      return
    }
    setBlueprintRequest({ id, jobId: result.jobId, attempt })
    // Already on disk: reload so the overlay sees it installed and finishes.
    if (result.status === "ready") runStep(reloadBlueprints(), setRequestError)
  }

  const startBlueprintFromEffect = useEffectEvent((id: string) =>
    startBlueprintInstall(id)
  )

  // Enqueue Blueprint only after Runtime is fully done (including extensions).
  useEffect(() => {
    const action = currentPlan().action
    if (action === "reset-blueprint-started") {
      installStartedRef.current.blueprint = false
      return
    }
    if (action === "mark-blueprint-queued") {
      installStartedRef.current.blueprint = true
      return
    }
    if (action !== "start-blueprint" || !blueprintId) return
    // Async so its state updates land after the effect, not inside it.
    runStep(
      (async () => {
        await startBlueprintFromEffect(blueprintId)
      })(),
      setRequestError
    )
  }, [
    step,
    blueprintId,
    hidden,
    runtimes,
    blueprints,
    status.runtimeJobPending,
    status.activeBlueprintJob?.status,
    downloadSnapshot,
    installKick,
    changingBlueprint,
    runtimeRestart,
  ])

  /**
   * Queue the picked chat model's download (a Prompt Tools model) via `ensure_download`.
   * A failure, or a queued job the download list doesn't have, shows in the overlay with
   * Retry. Only the newest attempt's outcome counts.
   */
  async function startChatModelInstall(id: PromptToolsModelId) {
    chatModelAttemptRef.current += 1
    const attempt = chatModelAttemptRef.current
    installStartedRef.current.chatModel = true
    // Settles with null on failure, so Change Blueprint can wait on it without throwing.
    const request = ensureDownload({ kind: "prompt-tools", provider: id })
    const settled = request.catch(() => null)
    chatModelInFlightRef.current = settled
    try {
      const result = await request
      if (attempt !== chatModelAttemptRef.current) return
      if (result.status === "ready") {
        // Already on disk: re-read the models so setup sees it installed and finishes.
        await refreshPromptToolsModels()
        return
      }
      const snap = await listDownloads()
      if (attempt !== chatModelAttemptRef.current) return
      setDownloadSnapshot(snap)
      if (result.jobId == null || !snapshotHasJob(snap, result.jobId)) {
        throw new Error(CHAT_MODEL_JOB_MISSING_ERROR)
      }
    } catch (e) {
      if (attempt !== chatModelAttemptRef.current) return
      installStartedRef.current.chatModel = false
      setRequestError(errorMessage(e))
    } finally {
      if (chatModelInFlightRef.current === settled) {
        chatModelInFlightRef.current = null
      }
    }
  }

  const startChatModelFromEffect = useEffectEvent((id: PromptToolsModelId) =>
    startChatModelInstall(id)
  )

  // Enqueue the chat model with the Blueprint (the plan only asks once the Blueprint has
  // been started or has nothing to download).
  useEffect(() => {
    const action = currentPlan().action
    if (action === "reset-chat-model-started") {
      installStartedRef.current.chatModel = false
      return
    }
    if (action === "mark-chat-model-queued") {
      installStartedRef.current.chatModel = true
      return
    }
    if (action !== "start-chat-model" || !activeChatModelId) return
    // Async so its state updates land after the effect, not inside it.
    runStep(
      (async () => {
        await startChatModelFromEffect(activeChatModelId)
      })(),
      setRequestError
    )
  }, [
    step,
    blueprintId,
    activeChatModelId,
    hidden,
    runtimes,
    blueprints,
    promptToolsModels,
    status.runtimeJobPending,
    downloadSnapshot,
    installKick,
    changingBlueprint,
    runtimeRestart,
  ])

  // The chat model's download left the queue: re-read the models, so a finished one
  // shows as installed (the download events don't say so themselves).
  const pendingChatModelJobId = status.pendingChatModelJob?.id ?? null
  const seenChatModelJobRef = useRef<string | null>(null)
  useEffect(() => {
    const seen = seenChatModelJobRef.current
    seenChatModelJobRef.current = pendingChatModelJobId
    if (seen != null && pendingChatModelJobId == null) {
      // The store keeps the last answer when the read fails, so this never rejects.
      refreshPromptToolsModels().catch(() => {})
    }
  }, [pendingChatModelJobId, refreshPromptToolsModels])

  // Watchdog: a request that "worked" but never produced a job would otherwise leave
  // setup on "Installing…" forever. Ask the backend once more before failing.
  const checkBlueprintJobStarted = useEffectEvent(async () => {
    const request = blueprintRequest
    if (!request || request.attempt !== blueprintAttemptRef.current) return
    const attempt = request.attempt
    let started = false
    if (request.jobId != null) {
      const snap = await listDownloads().catch(() => null)
      if (snap) setDownloadSnapshot(snap)
      started = snap != null && snapshotHasJob(snap, request.jobId)
    } else {
      // "Already installed" — reload so the gate sees the pack on disk.
      await reloadBlueprints()
      const bp = useStudioStore
        .getState()
        .blueprints.find((b) => b.id === request.id)
      started = Boolean(bp && isInstalled(bp))
    }
    if (started || attempt !== blueprintAttemptRef.current) return
    installStartedRef.current.blueprint = false
    setRequestError(BLUEPRINT_JOB_MISSING_ERROR)
  })

  useEffect(() => {
    if (!blueprintWatchdogArmed) return
    const id = window.setTimeout(
      // Never rejects: a failed read counts as "not started".
      () => checkBlueprintJobStarted().catch(() => {}),
      BLUEPRINT_JOB_WATCHDOG_MS
    )
    return () => window.clearTimeout(id)
  }, [blueprintWatchdogArmed])

  function retry() {
    installStartedRef.current = {
      comfy: false,
      blueprint: false,
      chatModel: false,
    }
    setRequestError(null)
    // Mid-extract quit leaves runtimeBusy true with a failed history job.
    setRuntimeBusy(false)
    const comfyReadyNow = status.runtimeReady && !runtimeRestart
    const chatModelToStart =
      activeChatModelId &&
      !status.chatModelInstalled &&
      !status.chatModelJobPending
        ? activeChatModelId
        : null
    runStep(
      (async () => {
        if (!comfyReadyNow) {
          await startRuntimeInstall()
          setInstallKick((n) => n + 1)
          return
        }
        if (blueprintId) await startBlueprintInstall(blueprintId)
        if (chatModelToStart) await startChatModelInstall(chatModelToStart)
        setInstallKick((n) => n + 1)
      })(),
      setRequestError
    )
  }

  /** Pull the queue now, so Install shows a control's effect without waiting for events. */
  async function refreshSnapshot(): Promise<DownloadSnapshot | null> {
    const snap = await listDownloads().catch(() => null)
    if (snap) setDownloadSnapshot(snap)
    return snap
  }

  async function control(
    run: (jobId: string) => Promise<void>,
    failTitle: string
  ) {
    const job = status.setupJob
    if (!job || controlBusy) return
    // The Blueprint and chat model download side by side: act on both, or the chat
    // model would run on while the Blueprint shows as paused. The host leaves a job
    // that is already in the asked-for state alone.
    const jobIds = new Set([job.id])
    if (status.pendingChatModelJob) jobIds.add(status.pendingChatModelJob.id)
    setControlBusy(true)
    try {
      for (const jobId of jobIds) await run(jobId)
      await refreshSnapshot()
    } catch (e) {
      notifyHostError(e, failTitle)
    } finally {
      setControlBusy(false)
    }
  }

  const pause = () => control(pauseDownload, "Could not pause")
  const resume = () => control(resumeDownload, "Could not resume")

  /** Wait (bounded) until `jobId` has left the running and queued slots. */
  async function waitForJobToStop(jobId: string) {
    const deadline = Date.now() + CANCEL_SETTLE_MS
    for (;;) {
      const snap = await refreshSnapshot()
      if (snap && !jobIsPending(snap, jobId)) return
      if (Date.now() >= deadline) return
      await new Promise((resolve) => window.setTimeout(resolve, CANCEL_POLL_MS))
    }
  }

  async function changeBlueprint(leave: () => void) {
    if (controlBusy) return
    const job = status.pendingBlueprintJob
    const chatModelJob = status.pendingChatModelJob
    const inFlight = blueprintInFlightRef.current
    const chatModelInFlight = chatModelInFlightRef.current
    // Drop any answer still on its way for the current requests.
    blueprintAttemptRef.current += 1
    chatModelAttemptRef.current += 1
    setControlBusy(true)
    setChangingBlueprint(true)
    try {
      const jobIds = new Set<string>()
      if (job) jobIds.add(job.id)
      if (chatModelJob) jobIds.add(chatModelJob.id)
      // A request still on its way queues its job when it lands: cancel that one too,
      // or it would download in the background after the user picked another.
      const landed = inFlight ? await inFlight : null
      if (landed?.ok && landed.jobId) jobIds.add(landed.jobId)
      const chatModelLanded = chatModelInFlight ? await chatModelInFlight : null
      if (chatModelLanded?.jobId) jobIds.add(chatModelLanded.jobId)
      for (const jobId of jobIds) {
        await cancelDownload(jobId)
        await waitForJobToStop(jobId)
      }
    } catch (e) {
      setRequestError(
        `Couldn't cancel the Blueprint download: ${errorMessage(e)}`
      )
      setChangingBlueprint(false)
      setControlBusy(false)
      return
    }
    // All in one go with the step change, so Install never re-plans in between.
    installStartedRef.current.blueprint = false
    installStartedRef.current.chatModel = false
    setBlueprintRequest(null)
    setRequestError(null)
    setChangingBlueprint(false)
    setControlBusy(false)
    leave()
  }

  async function restartRuntime() {
    const started =
      installStartedRef.current.comfy ||
      status.runtimeJobPending ||
      status.runtimeInstalling ||
      status.runtimeReady
    if (!started) return
    const job = status.setupJob?.kind === "runtime" ? status.setupJob : null
    if (job) await cancelDownload(job.id)
    runtimeAttemptRef.current += 1
    installStartedRef.current.comfy = false
    setRequestError(null)
    setRuntimeRestart(true)
  }

  return {
    status,
    error,
    retry,
    reset,
    pause,
    resume,
    controlBusy,
    changeBlueprint,
    restartRuntime,
  }
}
