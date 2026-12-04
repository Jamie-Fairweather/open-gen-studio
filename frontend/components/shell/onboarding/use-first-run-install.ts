"use client"

import { useEffect, useEffectEvent, useRef, useState } from "react"
import { useStudioStore } from "@/components/studio/store"
import { isInstalled } from "@/lib/blueprint-helpers"
import {
  deriveFirstRunInstall,
  planFirstRunInstall,
  snapshotHasJob,
  type FirstRunInstallStatus,
  type OnboardingStep,
} from "@/lib/first-run"
import { listDownloads } from "@/lib/host"

/**
 * After a Blueprint install request succeeds, its download job must show up in the
 * queue within this long; otherwise setup shows an error with Retry instead of waiting.
 */
const BLUEPRINT_JOB_WATCHDOG_MS = 20_000
const BLUEPRINT_JOB_MISSING_ERROR =
  "The Blueprint download didn't start. Tap Retry."

/** The Install step's live state and actions, from `useFirstRunInstall`. */
export type FirstRunInstall = {
  status: FirstRunInstallStatus
  /** What failed (a request or a job), or null. Shows Retry. */
  error: string | null
  retry: () => void
  /** Forget this session's install attempts (on entering Install, and on close). */
  reset: () => void
}

function errorMessage(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

/**
 * Drives the first-run install while the wizard is on Install: starts ComfyUI, then the
 * picked Blueprint, watches for a job that never appears, and saves first-run as done
 * once both are installed. `planFirstRunInstall` decides each move.
 */
export function useFirstRunInstall({
  step,
  blueprintId,
  hidden,
}: {
  step: OnboardingStep
  blueprintId: string | null
  /** The overlay isn't showing: never start anything. */
  hidden: boolean
}): FirstRunInstall {
  const firstRunComplete = useStudioStore((s) => s.firstRunComplete)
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

  const [requestError, setRequestError] = useState<string | null>(null)
  const [installKick, setInstallKick] = useState(0)
  const installStartedRef = useRef({ comfy: false, blueprint: false })
  // Bumped per Blueprint request and on reset, so a late answer from an older
  // request never overwrites newer state.
  const blueprintAttemptRef = useRef(0)
  /** The last accepted Blueprint request; arms the "no job appeared" watchdog. */
  const [blueprintRequest, setBlueprintRequest] = useState<{
    id: string
    jobId: string | null
    /** `blueprintAttemptRef` value of the request; a newer one replaces it. */
    attempt: number
  } | null>(null)

  const status = deriveFirstRunInstall({
    snapshot: downloadSnapshot,
    runtimes,
    blueprints,
    blueprintId,
  })
  const error = requestError ?? (step === "install" ? status.error : null)

  // Armed after a request succeeded until its job shows up (or the pack is on disk).
  const blueprintWatchdogArmed =
    step === "install" &&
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
      step,
      blueprintId,
      hidden,
      runtimeReady: status.runtimeReady,
      runtimeError: status.runtimeFailed,
      runtimeJobPending: status.runtimeJobPending,
      runtimeInstalling: status.runtimeInstalling,
      runtimeStarted: installStartedRef.current.comfy,
      blueprintFound: status.blueprint != null,
      blueprintInstalled: status.blueprintInstalled,
      blueprintJobError: status.blueprintJobFailed,
      blueprintJobQueued: status.blueprintJobPending,
      blueprintStarted: installStartedRef.current.blueprint,
      requestFailed: requestError != null,
    })
  )

  function reset() {
    installStartedRef.current = { comfy: false, blueprint: false }
    blueprintAttemptRef.current += 1
    setBlueprintRequest(null)
    setRequestError(null)
  }

  // Finish first-run once Runtime + Blueprint are both Installed: save the flag, so
  // the wizard never comes back (even if every Blueprint is uninstalled later).
  useEffect(() => {
    if (firstRunComplete === true) return
    if (currentPlan().action !== "done" || !blueprintId) return
    selectBlueprint(blueprintId)
    void markFirstRunComplete()
  }, [
    step,
    blueprintId,
    hidden,
    runtimes,
    blueprints,
    selectBlueprint,
    markFirstRunComplete,
    firstRunComplete,
  ])

  // Kick Runtime install. Keep deps narrow — including runtimeBusy/downloadSnapshot
  // re-ran this effect mid-invoke, cancelled the async, and showed a fake
  // "did not start" error while swallowing the real failure.
  useEffect(() => {
    const action = currentPlan().action
    if (action === "reset-runtime-started") {
      installStartedRef.current.comfy = false
      return
    }
    if (action !== "start-runtime") return

    let showError = true
    installStartedRef.current.comfy = true
    void (async () => {
      try {
        await handleInstallComfy()
        const snap = await listDownloads()
        setDownloadSnapshot(snap)
        const hasRuntime =
          snap.active?.kind === "runtime" ||
          snap.queued.some((j) => j.kind === "runtime")
        if (!hasRuntime) {
          throw new Error(
            "ComfyUI install did not queue a download job. Tap Retry."
          )
        }
      } catch (e) {
        installStartedRef.current.comfy = false
        setRuntimeBusy(false)
        if (showError) setRequestError(errorMessage(e))
      }
    })()

    return () => {
      showError = false
    }
  }, [
    step,
    blueprintId,
    hidden,
    runtimes,
    status.runtimeFailed,
    status.runtimeJobPending,
    handleInstallComfy,
    setDownloadSnapshot,
    setRuntimeBusy,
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
    const result = await requestBlueprintInstall(id, { notify: false })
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
    if (result.status === "ready") void reloadBlueprints()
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
    void (async () => {
      await startBlueprintFromEffect(blueprintId)
    })()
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
  ])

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
      () => void checkBlueprintJobStarted(),
      BLUEPRINT_JOB_WATCHDOG_MS
    )
    return () => window.clearTimeout(id)
  }, [blueprintWatchdogArmed])

  function retry() {
    installStartedRef.current = { comfy: false, blueprint: false }
    setRequestError(null)
    // Mid-extract quit leaves runtimeBusy true with a failed history job.
    setRuntimeBusy(false)
    const comfyReadyNow = status.runtimeReady
    void (async () => {
      if (!comfyReadyNow) {
        installStartedRef.current.comfy = true
        try {
          await handleInstallComfy()
          setDownloadSnapshot(await listDownloads())
        } catch (e) {
          setRequestError(errorMessage(e))
          installStartedRef.current.comfy = false
        }
        setInstallKick((n) => n + 1)
        return
      }
      if (blueprintId) await startBlueprintInstall(blueprintId)
      setInstallKick((n) => n + 1)
    })()
  }

  return { status, error, retry, reset }
}
