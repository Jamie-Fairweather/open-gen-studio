"use client"

import { useEffect, useEffectEvent, useRef, useState } from "react"
import { ImageIcon } from "lucide-react"
import { BrandMark } from "@/components/brand/brand-mark"
import {
  vendorOptionsFromAdapters,
  type GpuVendorOption,
} from "@/components/dialogs/gpu-vendor-dialog"
import { OnboardingErrorAlert } from "@/components/shell/onboarding-error-alert"
import { OnboardingInstallProgress } from "@/components/shell/onboarding-install-progress"
import { Titlebar } from "@/components/shell/titlebar"
import { blueprintIdFromJobKey } from "@/components/studio/slices/job-keys"
import { SETTING_GPU_VENDOR } from "@/components/studio/slices/setting-keys"
import { useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { ScrollArea } from "@/components/ui/scroll-area"
import { useMediaQuery } from "@/hooks/use-media-query"
import { isInstalled } from "@/lib/blueprint-helpers"
import {
  beginDataDirMove,
  endDataDirMove,
  relaunchAfterDataDirMove,
} from "@/lib/data-dir-move"
import {
  pickFirstRunBlueprintId,
  planFirstRunInstall,
  planStorageConfirm,
  resumeFirstRun,
  storageChoiceFromInfo,
  type StorageChoice,
} from "@/lib/first-run"
import {
  detectGpu,
  gallerySrc,
  getDataDirInfo,
  getSystemSpecs,
  isTauri,
  listDownloads,
  listSettings,
  openExternalUrl,
  pickDataDir,
  relaunchApp,
  setDataDir,
  setProviderToken,
  setSetting,
  type Blueprint,
  type DataDirInfo,
  type DownloadJobView,
  type DownloadSnapshot,
  type GpuVendor,
  type SystemSpecs,
} from "@/lib/host"
import {
  bytesToGb,
  formatSpecGb,
  isComfyInstalling,
  isComfyReady,
  meetsMinimumSpecs,
  mergeSystemSpecs,
  MIN_RAM_GB,
  MIN_VRAM_GB,
  needsOnboarding,
  officialBlueprintsForOnboarding,
  parseOnboardingState,
  partitionRecommended,
  REC_RAM_GB,
  REC_VRAM_GB,
  recommendedBlurb,
  serializeOnboardingState,
  SETTING_ONBOARDING,
  stepAfterStorage,
  type OnboardingState,
  type OnboardingStep,
} from "@/lib/onboarding"
import { cn } from "@/lib/utils"

const HF_TOKENS_URL =
  "https://huggingface.co/settings/tokens/new?preset=read-only"

const EXIT_MS = 350
/** Opacity-only handoff — no blur/slide (those stutter on heavy steps). */
const STAGE_FADE_MS = 100
/**
 * After a Blueprint install request succeeds, its download job must show up in the
 * queue within this long; otherwise setup shows an error with Retry instead of waiting.
 */
const BLUEPRINT_JOB_WATCHDOG_MS = 20_000
const BLUEPRINT_JOB_MISSING_ERROR =
  "The Blueprint download didn't start. Tap Retry."

const STEP_LABEL: Record<OnboardingStep, string> = {
  specs: "Hardware",
  storage: "Storage",
  gpu: "GPU",
  hf: "Hugging Face",
  blueprint: "Blueprint",
  install: "Install",
}

type Phase = "hidden" | "enter" | "run" | "exit"
type StageAnim = "shown" | "exit" | "enter"

/** The download job id is anywhere in the queue snapshot (running, queued, or finished). */
function snapshotHasJob(snapshot: DownloadSnapshot, jobId: string): boolean {
  return (
    snapshot.active?.id === jobId ||
    snapshot.queued.some((job) => job.id === jobId) ||
    snapshot.history.some((job) => job.id === jobId)
  )
}

/** Newest finished job matching `match` (history is newest first). */
function latestFinishedJob(
  snapshot: DownloadSnapshot,
  match: (job: DownloadJobView) => boolean
): DownloadJobView | null {
  return snapshot.history.find(match) ?? null
}

/** First-run wizard: persist/resume, GPU/storage/HF/blueprint, and install kick. Covers studio until Comfy and the first blueprint are ready, then saves `first_run_complete` and never shows again. */
export function OnboardingOverlay() {
  const startupHydrated = useStudioStore((s) => s.startupHydrated)
  const firstRunComplete = useStudioStore((s) => s.firstRunComplete)
  const markFirstRunComplete = useStudioStore((s) => s.markFirstRunComplete)
  const blueprintsLoaded = useStudioStore((s) => s.blueprintsLoaded)
  const blueprintsError = useStudioStore((s) => s.blueprintsError)
  const reloadBlueprints = useStudioStore((s) => s.reloadBlueprints)
  const blueprints = useStudioStore((s) => s.blueprints)
  const runtimes = useStudioStore((s) => s.runtimes)
  const gpu = useStudioStore((s) => s.gpu)
  const hasHfToken = useStudioStore((s) => s.hasHfToken)
  const setRuntimeBusy = useStudioStore((s) => s.setRuntimeBusy)
  const runtimeMessage = useStudioStore((s) => s.runtimeMessage)
  const downloadSnapshot = useStudioStore((s) => s.downloadSnapshot)
  const setDownloadSnapshot = useStudioStore((s) => s.setDownloadSnapshot)
  const downloadSpeedBps = useStudioStore((s) => s.downloadSpeedBps)
  const handleInstallComfy = useStudioStore((s) => s.handleInstallComfy)
  const requestBlueprintInstall = useStudioStore(
    (s) => s.requestBlueprintInstall
  )
  const selectBlueprint = useStudioStore((s) => s.selectBlueprint)
  const refreshProviderTokenStatus = useStudioStore(
    (s) => s.refreshProviderTokenStatus
  )
  const setGpu = useStudioStore((s) => s.setGpu)
  const setGpuVendorDialogOpen = useStudioStore((s) => s.setGpuVendorDialogOpen)
  const setOnboardingCoverReady = useStudioStore(
    (s) => s.setOnboardingCoverReady
  )

  const [phase, setPhase] = useState<Phase>("hidden")
  const [step, setStep] = useState<OnboardingStep>("hf")
  const [blueprintId, setBlueprintId] = useState<string | null>(null)
  const [hfSkipped, setHfSkipped] = useState(false)
  const [specsBypassed, setSpecsBypassed] = useState(false)
  const [systemSpecs, setSystemSpecs] = useState<SystemSpecs | null>(null)
  const [bootstrapped, setBootstrapped] = useState(false)
  const [gpuSelected, setGpuSelected] = useState<GpuVendor | null>(null)
  const [gpuBusy, setGpuBusy] = useState(false)
  const [gpuError, setGpuError] = useState<string | null>(null)
  const [hfToken, setHfToken] = useState("")
  const [hfBusy, setHfBusy] = useState(false)
  const [hfError, setHfError] = useState<string | null>(null)
  const [storageInfo, setStorageInfo] = useState<DataDirInfo | null>(null)
  const [storageMode, setStorageMode] = useState<"default" | "custom">(
    "default"
  )
  const [customStoragePath, setCustomStoragePath] = useState<string | null>(
    null
  )
  const [storageBusy, setStorageBusy] = useState(false)
  const [storageError, setStorageError] = useState<{
    title: string
    description: string
  } | null>(null)
  const [installError, setInstallError] = useState<string | null>(null)
  const [installKick, setInstallKick] = useState(0)
  const installStartedRef = useRef({ comfy: false, blueprint: false })
  // Bumped per Blueprint request and on close, so a late answer from an older
  // request never overwrites newer state.
  const blueprintAttemptRef = useRef(0)
  /** The last accepted Blueprint request; arms the "no job appeared" watchdog. */
  const [blueprintRequest, setBlueprintRequest] = useState<{
    id: string
    jobId: string | null
    /** `blueprintAttemptRef` value of the request; a newer one replaces it. */
    attempt: number
  } | null>(null)
  const [catalogRetrying, setCatalogRetrying] = useState(false)
  const reducedMotion = useMediaQuery("(prefers-reduced-motion: reduce)")
  const [stageStep, setStageStep] = useState<OnboardingStep>("blueprint")
  const [stageAnim, setStageAnim] = useState<StageAnim>("shown")

  // The saved first-run flag is the only gate: uninstalling Blueprints later never
  // brings the wizard back.
  const gateOpen = isTauri() && needsOnboarding(firstRunComplete)
  // Once showing, stay up until the runtime job ends (extensions included), even though
  // configure already wrote the install path mid-job.
  const active =
    gateOpen || (isTauri() && phase !== "hidden" && isComfyInstalling(runtimes))
  const readyToShow =
    active && startupHydrated && blueprintsLoaded && bootstrapped

  function applyStorageChoice(choice: StorageChoice) {
    setStorageMode(choice.mode)
    setCustomStoragePath(choice.customPath)
  }

  // Load persisted progress once hydrate + catalog are ready and the wizard is needed.
  useEffect(() => {
    if (!gateOpen || !startupHydrated || !blueprintsLoaded || bootstrapped) {
      return
    }
    let cancelled = false
    void (async () => {
      // Startup already asked for the GPU; reuse it. If that answer hasn't landed yet,
      // the backend shares its single probe with this call rather than probing again.
      const knownGpu = useStudioStore.getState().gpu
      const [settings, dataDir, specsRaw, gpuInfo] = await Promise.all([
        listSettings().catch(() => ({}) as Record<string, string>),
        getDataDirInfo().catch(() => null),
        getSystemSpecs().catch(() => null),
        knownGpu ? null : detectGpu().catch(() => null),
      ])
      if (cancelled) return
      if (dataDir) setStorageInfo(dataDir)
      // Storage starts from where the library lives now, not always "Default".
      const storageChoice = storageChoiceFromInfo(dataDir)
      setStorageMode(storageChoice.mode)
      setCustomStoragePath(storageChoice.customPath)
      if (gpuInfo) setGpu(gpuInfo)
      const gpu = gpuInfo ?? useStudioStore.getState().gpu
      const specs = mergeSystemSpecs(specsRaw, gpu)
      setSystemSpecs(specs)
      const vendor = settings[SETTING_GPU_VENDOR]?.trim() || ""
      const persisted = parseOnboardingState(settings[SETTING_ONBOARDING])
      await refreshProviderTokenStatus()
      if (cancelled) return
      const resume = resumeFirstRun({
        persisted,
        gpu,
        savedVendor: vendor,
        storageChosen: dataDir?.storageChosen ?? true,
        specs,
        hasHfToken: useStudioStore.getState().hasHfToken,
        catalog: officialBlueprintsForOnboarding(
          useStudioStore.getState().blueprints
        ),
      })
      setStep(resume.step)
      setStageStep(resume.step)
      setStageAnim("shown")
      setBlueprintId(resume.blueprintId)
      setHfSkipped(resume.hfSkipped)
      setSpecsBypassed(resume.specsBypassed)
      setBootstrapped(true)
      // First-run GPU pick lives in this overlay — never open the dialog.
      setGpuVendorDialogOpen(false)
    })()
    return () => {
      cancelled = true
    }
  }, [
    gateOpen,
    startupHydrated,
    blueprintsLoaded,
    bootstrapped,
    refreshProviderTokenStatus,
    setGpu,
    setGpuVendorDialogOpen,
  ])

  // Show: hidden → enter, then a separate effect advances to run.
  // Defer setState out of the effect body (react-hooks/set-state-in-effect).
  useEffect(() => {
    if (!(readyToShow && phase === "hidden")) return
    const id = requestAnimationFrame(() => setPhase("enter"))
    return () => cancelAnimationFrame(id)
  }, [readyToShow, phase])

  useEffect(() => {
    if (phase !== "enter") return
    const id = requestAnimationFrame(() => setPhase("run"))
    return () => cancelAnimationFrame(id)
  }, [phase])

  // Forget this session's wizard state on close, so a later show starts fresh from
  // saved progress instead of sitting on a stale "already started" install.
  const resetAfterClose = useEffectEvent(() => {
    installStartedRef.current = { comfy: false, blueprint: false }
    blueprintAttemptRef.current += 1
    setBlueprintRequest(null)
    setInstallError(null)
    setStorageError(null)
    setGpuError(null)
    setHfError(null)
    setBootstrapped(false)
  })

  useEffect(() => {
    if (!(!active && (phase === "enter" || phase === "run"))) return
    let hideAt = 0
    const id = requestAnimationFrame(() => {
      setPhase("exit")
      hideAt = window.setTimeout(() => {
        setPhase("hidden")
        resetAfterClose()
      }, EXIT_MS)
    })
    return () => {
      cancelAnimationFrame(id)
      window.clearTimeout(hideAt)
    }
  }, [active, phase])

  // Signal StartupOverlay only once we're fully covering (opaque shell + content).
  useEffect(() => {
    const covering = phase === "run"
    setOnboardingCoverReady(covering)
    return () => setOnboardingCoverReady(false)
  }, [phase, setOnboardingCoverReady])

  // Opacity handoff between steps (footer + brand chrome stay put).
  useEffect(() => {
    if (!bootstrapped || step === stageStep) return
    if (reducedMotion) {
      const id = requestAnimationFrame(() => {
        setStageStep(step)
        setStageAnim("shown")
      })
      return () => cancelAnimationFrame(id)
    }
    let cancelled = false
    const startExit = requestAnimationFrame(() => setStageAnim("exit"))
    const exitAt = window.setTimeout(() => {
      if (cancelled) return
      setStageStep(step)
      setStageAnim("enter")
    }, STAGE_FADE_MS)
    return () => {
      cancelled = true
      cancelAnimationFrame(startExit)
      window.clearTimeout(exitAt)
    }
  }, [step, stageStep, bootstrapped, reducedMotion])

  // One paint at opacity 0, then fade in — timer beats nested rAF in tests/Tauri.
  useEffect(() => {
    if (stageAnim !== "enter") return
    const enterAt = window.setTimeout(
      () => setStageAnim("shown"),
      reducedMotion ? 0 : 16
    )
    return () => window.clearTimeout(enterAt)
  }, [stageAnim, reducedMotion])

  const options: GpuVendorOption[] = gpu
    ? vendorOptionsFromAdapters(gpu.adapters)
    : []
  const gpuChoice = gpuSelected ?? options[0]?.vendor ?? null

  const catalog = officialBlueprintsForOnboarding(blueprints)
  const { recommended, rest } = partitionRecommended(catalog)
  const comfy = runtimes.find((r) => r.engine === "comfyui")
  const selectedBp = blueprintId
    ? blueprints.find((b) => b.id === blueprintId)
    : null
  const showGpuBack = Boolean(gpu?.needsVendorChoice)

  const isPickedBlueprintJob = (job: DownloadJobView) =>
    job.kind === "blueprint" &&
    blueprintId != null &&
    blueprintIdFromJobKey(job.jobKey) === blueprintId
  const activeBpJob =
    downloadSnapshot.active && isPickedBlueprintJob(downloadSnapshot.active)
      ? downloadSnapshot.active
      : null
  const blueprintJobPending =
    (activeBpJob != null && activeBpJob.status !== "error") ||
    downloadSnapshot.queued.some(isPickedBlueprintJob)
  const runtimeJobPending =
    downloadSnapshot.active?.kind === "runtime" ||
    downloadSnapshot.queued.some((j) => j.kind === "runtime")
  // A failed job leaves the active slot for history (newest first), so look there too —
  // otherwise setup waits forever on a job that already failed. Only once ComfyUI is
  // done: the Blueprint step hasn't started before that.
  const lastBpJob = latestFinishedJob(downloadSnapshot, isPickedBlueprintJob)
  const failedBlueprintJob =
    blueprintJobPending || !isComfyReady(runtimes) || runtimeJobPending
      ? null
      : activeBpJob?.status === "error"
        ? activeBpJob
        : lastBpJob?.status === "error" || lastBpJob?.status === "cancelled"
          ? lastBpJob
          : null
  const lastRuntimeJob = latestFinishedJob(
    downloadSnapshot,
    (j) => j.kind === "runtime"
  )
  const failedRuntimeJob = !runtimeJobPending
    ? downloadSnapshot.active?.kind === "runtime" &&
      downloadSnapshot.active.status === "error"
      ? downloadSnapshot.active
      : lastRuntimeJob?.status === "error"
        ? lastRuntimeJob
        : null
    : null
  const derivedInstallError =
    step === "install"
      ? comfy?.installState === "failed"
        ? comfy.error || "ComfyUI install failed"
        : failedRuntimeJob
          ? failedRuntimeJob.error || "ComfyUI install failed"
          : failedBlueprintJob
            ? failedBlueprintJob.error ||
              (failedBlueprintJob.status === "cancelled"
                ? "The Blueprint download was cancelled."
                : "Blueprint install failed")
            : null
      : null
  const displayInstallError = installError ?? derivedInstallError
  const pickedBlueprintInstalled = Boolean(
    selectedBp && isInstalled(selectedBp)
  )
  // Armed after a request succeeded until its job shows up (or the pack is on disk).
  const blueprintWatchdogArmed =
    step === "install" &&
    phase !== "hidden" &&
    blueprintRequest != null &&
    blueprintRequest.id === blueprintId &&
    !pickedBlueprintInstalled &&
    !displayInstallError &&
    !(
      blueprintRequest.jobId != null &&
      snapshotHasJob(downloadSnapshot, blueprintRequest.jobId)
    )

  const currentFirstRunPlan = useEffectEvent(() =>
    planFirstRunInstall({
      step,
      blueprintId,
      hidden: phase === "hidden",
      runtimeReady: isComfyReady(runtimes),
      runtimeError:
        comfy?.installState === "failed" || Boolean(failedRuntimeJob),
      runtimeJobPending,
      runtimeInstalling: isComfyInstalling(runtimes),
      runtimeStarted: installStartedRef.current.comfy,
      blueprintFound: Boolean(selectedBp),
      blueprintInstalled: pickedBlueprintInstalled,
      blueprintJobError: failedBlueprintJob != null,
      blueprintJobQueued: blueprintJobPending,
      blueprintStarted: installStartedRef.current.blueprint,
      requestFailed: installError != null,
    })
  )

  async function advance(
    next: Partial<OnboardingState> & { step: OnboardingStep }
  ) {
    const state: OnboardingState = {
      step: next.step,
      blueprintId:
        next.blueprintId !== undefined ? next.blueprintId : blueprintId,
      hfSkipped: next.hfSkipped !== undefined ? next.hfSkipped : hfSkipped,
      specsBypassed:
        next.specsBypassed !== undefined ? next.specsBypassed : specsBypassed,
    }
    setStep(state.step)
    setBlueprintId(state.blueprintId)
    setHfSkipped(state.hfSkipped)
    setSpecsBypassed(state.specsBypassed)
    await setSetting(SETTING_ONBOARDING, serializeOnboardingState(state)).catch(
      () => {}
    )
  }

  async function continueFromSpecs(bypass: boolean) {
    const dataDir = storageInfo
    const storageChosen = dataDir?.storageChosen ?? true
    await advance({
      step: storageChosen ? stepAfterStorage(gpu, undefined) : "storage",
      specsBypassed: bypass || specsBypassed,
    })
  }

  async function confirmGpu() {
    if (!gpuChoice) return
    setGpuError(null)
    setGpuBusy(true)
    try {
      await setSetting(SETTING_GPU_VENDOR, gpuChoice)
      await advance({ step: "blueprint" })
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e)
      setGpuError(message)
    } finally {
      setGpuBusy(false)
    }
  }

  async function confirmStorage(path: string | null) {
    setStorageBusy(true)
    setStorageError(null)
    let moving = false
    try {
      const plan = planStorageConfirm(storageInfo, path)
      // Back then Continue on an unchanged choice must not touch the library.
      if (plan.action === "skip") {
        await advance({ step: stepAfterStorage(gpu, undefined) })
        return
      }
      // Show the blocking overlay whenever an existing library moves (to Default too).
      if (plan.action === "move") {
        beginDataDirMove("Pausing queue and preparing move…")
        moving = true
      }
      const result = await setDataDir(path)
      const info = await getDataDirInfo().catch(() => null)
      if (info) setStorageInfo(info)
      if (result.needsRestart) {
        await relaunchAfterDataDirMove(result.path, relaunchApp)
        return
      }
      if (moving) {
        endDataDirMove()
        moving = false
      }
      await advance({
        step: stepAfterStorage(gpu, undefined),
      })
    } catch (e) {
      if (moving) endDataDirMove()
      const message = e instanceof Error ? e.message : String(e)
      setStorageError({
        title: "Could not set data folder",
        description: message,
      })
    } finally {
      setStorageBusy(false)
    }
  }

  /** Back to Storage: re-select where the library lives now, so Continue keeps it there. */
  function backToStorage() {
    applyStorageChoice(storageChoiceFromInfo(storageInfo))
    setStorageError(null)
    void advance({ step: "storage", blueprintId, hfSkipped })
  }

  async function selectCustomStorage() {
    setStorageMode("custom")
    setStorageError(null)
    try {
      const picked = await pickDataDir()
      if (!picked) return
      setCustomStoragePath(picked)
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e)
      setStorageError({
        title: "Could not choose folder",
        description: message,
      })
    }
  }

  async function confirmStorageChoice() {
    // Continue stays disabled in custom mode until a folder is picked.
    if (storageMode === "custom") {
      if (!customStoragePath) return
      await confirmStorage(customStoragePath)
      return
    }
    await confirmStorage(null)
  }

  async function saveHfAndContinue() {
    const token = hfToken.trim()
    if (!token) return
    setHfBusy(true)
    setHfError(null)
    try {
      await setProviderToken("huggingFace", token)
      await refreshProviderTokenStatus()
      setHfToken("")
      installStartedRef.current = { comfy: false, blueprint: false }
      setInstallError(null)
      await advance({ step: "install", hfSkipped: false })
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e)
      setHfError(message)
    } finally {
      setHfBusy(false)
    }
  }

  async function skipHf() {
    installStartedRef.current = { comfy: false, blueprint: false }
    setInstallError(null)
    await advance({ step: "install", hfSkipped: true })
  }

  async function confirmBlueprint() {
    if (!blueprintId) return
    if (hasHfToken) {
      installStartedRef.current = { comfy: false, blueprint: false }
      setInstallError(null)
      await advance({ step: "install", blueprintId, hfSkipped: false })
      return
    }
    await advance({ step: "hf", blueprintId })
  }

  // Finish first-run once Runtime + Blueprint are both Installed: save the flag, so
  // the wizard never comes back (even if every Blueprint is uninstalled later).
  useEffect(() => {
    if (firstRunComplete === true) return
    if (currentFirstRunPlan().action !== "done" || !blueprintId) return
    selectBlueprint(blueprintId)
    void markFirstRunComplete()
  }, [
    step,
    blueprintId,
    phase,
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
    const action = currentFirstRunPlan().action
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
        if (showError) {
          setInstallError(e instanceof Error ? e.message : String(e))
        }
      }
    })()

    return () => {
      showError = false
    }
  }, [
    step,
    blueprintId,
    phase,
    runtimes,
    comfy?.installState,
    failedRuntimeJob,
    runtimeJobPending,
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
    // A newer request or a close happened meanwhile — its state wins.
    if (attempt !== blueprintAttemptRef.current) return
    if (!result.ok) {
      installStartedRef.current.blueprint = false
      setBlueprintRequest(null)
      setInstallError(result.error)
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
    const action = currentFirstRunPlan().action
    if (action === "reset-blueprint-started") {
      installStartedRef.current.blueprint = false
      return
    }
    if (action === "mark-blueprint-queued") {
      installStartedRef.current.blueprint = true
      return
    }
    if (action !== "start-blueprint" || !blueprintId) return
    void (async () => {
      await startBlueprintFromEffect(blueprintId)
    })()
  }, [
    step,
    blueprintId,
    phase,
    runtimes,
    blueprints,
    runtimeJobPending,
    activeBpJob?.status,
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
    setInstallError(BLUEPRINT_JOB_MISSING_ERROR)
  })

  useEffect(() => {
    if (!blueprintWatchdogArmed) return
    const id = window.setTimeout(
      () => void checkBlueprintJobStarted(),
      BLUEPRINT_JOB_WATCHDOG_MS
    )
    return () => window.clearTimeout(id)
  }, [blueprintWatchdogArmed])

  async function retryCatalog() {
    setCatalogRetrying(true)
    try {
      if (!(await reloadBlueprints())) return
      const fresh = officialBlueprintsForOnboarding(
        useStudioStore.getState().blueprints
      )
      setBlueprintId((prev) => pickFirstRunBlueprintId(fresh, prev))
    } finally {
      setCatalogRetrying(false)
    }
  }

  function retryInstall() {
    installStartedRef.current = { comfy: false, blueprint: false }
    setInstallError(null)
    // Mid-extract quit leaves runtimeBusy true with a failed history job.
    setRuntimeBusy(false)
    const comfyReadyNow = isComfyReady(runtimes)
    void (async () => {
      if (!comfyReadyNow) {
        installStartedRef.current.comfy = true
        try {
          await handleInstallComfy()
          const snap = await listDownloads()
          setDownloadSnapshot(snap)
        } catch (e) {
          setInstallError(e instanceof Error ? e.message : String(e))
          installStartedRef.current.comfy = false
        }
        setInstallKick((n) => n + 1)
        return
      }
      if (blueprintId) await startBlueprintInstall(blueprintId)
      setInstallKick((n) => n + 1)
    })()
  }

  if (phase === "hidden" || !readyToShow) return null

  // Configure marks the runtime "ready" before the extensions step finishes —
  // keep the Comfy title while a runtime job is still active/queued.
  const installPhaseLabel =
    !isComfyReady(runtimes) || runtimeJobPending
      ? "Installing ComfyUI"
      : selectedBp && !isInstalled(selectedBp)
        ? `Installing ${selectedBp.name}`
        : "Finishing setup"

  const stageTitle =
    stageStep === "specs"
      ? "This PC may be under-powered"
      : stageStep === "storage"
        ? "Choose data folder"
        : stageStep === "gpu"
          ? "Choose your GPU"
          : stageStep === "hf"
            ? "Hugging Face token"
            : stageStep === "blueprint"
              ? "Pick your first Blueprint"
              : installPhaseLabel

  const stageBusy = stageAnim === "exit" || stageAnim === "enter"
  // Footer tracks the visible stage so chrome doesn't jump mid-handoff.
  const footerStep = stageStep
  const detectedRamGb = bytesToGb(systemSpecs?.ramBytes)
  const detectedVramGb = bytesToGb(systemSpecs?.vramBytes)

  const canReturnToSpecs =
    systemSpecs != null && !meetsMinimumSpecs(systemSpecs)

  const footerBack =
    footerStep === "storage" && canReturnToSpecs ? (
      <Button
        type="button"
        variant="ghost"
        disabled={storageBusy || stageBusy}
        onClick={() =>
          void advance({
            step: "specs",
            blueprintId,
            hfSkipped,
            specsBypassed: false,
          })
        }
      >
        Back
      </Button>
    ) : footerStep === "gpu" ? (
      <Button
        type="button"
        variant="ghost"
        disabled={gpuBusy || stageBusy}
        onClick={backToStorage}
      >
        Back
      </Button>
    ) : footerStep === "blueprint" && showGpuBack ? (
      <Button
        type="button"
        variant="ghost"
        disabled={stageBusy}
        onClick={() =>
          void advance({
            step: "gpu",
            blueprintId,
            hfSkipped,
          })
        }
      >
        Back
      </Button>
    ) : footerStep === "blueprint" && !showGpuBack ? (
      <Button
        type="button"
        variant="ghost"
        disabled={stageBusy}
        onClick={backToStorage}
      >
        Back
      </Button>
    ) : footerStep === "hf" ? (
      <Button
        type="button"
        variant="ghost"
        disabled={hfBusy || stageBusy}
        onClick={() =>
          void advance({
            step: "blueprint",
            blueprintId,
            hfSkipped,
          })
        }
      >
        Back
      </Button>
    ) : (
      <span />
    )

  const footerPrimary =
    footerStep === "specs" ? (
      <Button
        type="button"
        disabled={stageBusy}
        onClick={() => void continueFromSpecs(true)}
      >
        Continue anyway
      </Button>
    ) : footerStep === "storage" ? (
      <Button
        type="button"
        disabled={
          storageBusy ||
          stageBusy ||
          (storageMode === "custom" && !customStoragePath)
        }
        onClick={() => void confirmStorageChoice()}
      >
        {storageBusy ? "Saving…" : "Continue"}
      </Button>
    ) : footerStep === "gpu" ? (
      <Button
        type="button"
        disabled={!gpuChoice || gpuBusy || stageBusy}
        onClick={() => void confirmGpu()}
      >
        {gpuBusy ? "Saving…" : "Continue"}
      </Button>
    ) : footerStep === "blueprint" ? (
      <Button
        type="button"
        disabled={
          !blueprintId ||
          !catalog.some((b) => b.id === blueprintId) ||
          stageBusy
        }
        onClick={() => void confirmBlueprint()}
      >
        Continue
      </Button>
    ) : footerStep === "hf" ? (
      <div className="flex flex-col gap-2 sm:flex-row">
        <Button
          type="button"
          variant="outline"
          disabled={hfBusy || stageBusy}
          onClick={() => void skipHf()}
        >
          Skip for now
        </Button>
        <Button
          type="button"
          disabled={!hfToken.trim() || hfBusy || stageBusy}
          onClick={() => void saveHfAndContinue()}
        >
          {hfBusy ? "Saving…" : "Save and continue"}
        </Button>
      </div>
    ) : displayInstallError ? (
      <Button type="button" onClick={retryInstall}>
        Retry
      </Button>
    ) : (
      <span className="text-xs text-muted-foreground tabular-nums">
        Installing…
      </span>
    )

  return (
    <div
      className={cn(
        // Below toasts, so setup errors and "Can't close yet" stay visible.
        // StartupOverlay stays higher so it can hand off without flashing studio.
        "fixed inset-0 z-(--z-onboarding) flex flex-col bg-background",
        phase === "exit" && "opacity-0 transition-opacity duration-300 ease-out"
      )}
      role="dialog"
      aria-modal="true"
      aria-label="Set up Open Gen Studio"
    >
      <Titlebar
        leading={
          <div className="flex items-center gap-2 text-sm font-medium">
            <BrandMark className="size-4" />
            <span className="hidden sm:inline">Open Gen Studio</span>
          </div>
        }
      />
      <div className="relative flex min-h-0 flex-1 flex-col">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 bg-[radial-gradient(ellipse_60%_45%_at_50%_48%,#141416_0%,transparent_70%)]"
        />

        <div
          className={cn(
            // Stable column: centered stage above a fixed footer.
            "relative mx-auto flex min-h-0 w-full max-w-4xl flex-1 flex-col px-4",
            phase === "enter" && "opacity-0",
            phase === "run" &&
              "opacity-100 transition-opacity duration-300 ease-out"
          )}
        >
          <div
            className={cn(
              "relative flex min-h-0 flex-1 flex-col py-6",
              // Tall blueprint grid fills the stage; shorter steps stay centered.
              stageStep === "blueprint"
                ? "overflow-hidden"
                : "justify-center overflow-y-auto"
            )}
          >
            <div
              key={stageStep}
              className={cn(
                "mx-auto flex w-full flex-col",
                stageStep === "blueprint"
                  ? "h-full min-h-0 max-w-4xl"
                  : "max-w-lg",
                !reducedMotion && "transition-opacity duration-100 ease-out",
                (stageAnim === "exit" || stageAnim === "enter") && "opacity-0",
                stageAnim === "shown" && "opacity-100"
              )}
            >
              <h1 className="mb-3 shrink-0 text-center font-heading text-xl font-semibold tracking-tight text-foreground sm:text-2xl">
                {stageTitle}
              </h1>

              {stageStep === "specs" ? (
                <div className="flex flex-col gap-4">
                  <p className="text-center text-sm text-muted-foreground">
                    Open Gen Studio runs image models locally. This machine
                    looks short of the recommended hardware — generation may be
                    slow, fail, or be unavailable.
                  </p>
                  <div className="overflow-hidden rounded-lg border border-border">
                    <table className="w-full text-left text-sm">
                      <thead className="bg-muted/40 text-[0.6875rem] font-medium tracking-[0.06em] text-muted-foreground uppercase">
                        <tr>
                          <th className="px-3 py-2 font-medium"> </th>
                          <th className="px-3 py-2 font-medium">This PC</th>
                          <th className="px-3 py-2 font-medium">Minimum</th>
                          <th className="px-3 py-2 font-medium">Recommended</th>
                        </tr>
                      </thead>
                      <tbody>
                        <tr className="border-t border-border">
                          <td className="px-3 py-2.5 font-medium">RAM</td>
                          <td
                            className={cn(
                              "px-3 py-2.5 tabular-nums",
                              detectedRamGb != null &&
                                detectedRamGb < MIN_RAM_GB &&
                                "text-destructive"
                            )}
                          >
                            {formatSpecGb(detectedRamGb)}
                          </td>
                          <td className="px-3 py-2.5 text-muted-foreground tabular-nums">
                            {MIN_RAM_GB} GB
                          </td>
                          <td className="px-3 py-2.5 text-muted-foreground tabular-nums">
                            {REC_RAM_GB} GB
                          </td>
                        </tr>
                        <tr className="border-t border-border">
                          <td className="px-3 py-2.5 font-medium">GPU VRAM</td>
                          <td
                            className={cn(
                              "px-3 py-2.5 tabular-nums",
                              (detectedVramGb == null ||
                                detectedVramGb < MIN_VRAM_GB) &&
                                "text-destructive"
                            )}
                          >
                            {formatSpecGb(detectedVramGb)}
                          </td>
                          <td className="px-3 py-2.5 text-muted-foreground tabular-nums">
                            {MIN_VRAM_GB} GB
                          </td>
                          <td className="px-3 py-2.5 text-muted-foreground tabular-nums">
                            {REC_VRAM_GB} GB
                          </td>
                        </tr>
                      </tbody>
                    </table>
                  </div>
                  {systemSpecs?.gpuName ? (
                    <p className="text-center text-xs text-muted-foreground">
                      Detected GPU: {systemSpecs.gpuName}
                    </p>
                  ) : (
                    <p className="text-center text-xs text-muted-foreground">
                      No supported discrete GPU was detected. Integrated
                      graphics usually cannot run these models.
                    </p>
                  )}
                  <p className="text-center text-xs text-muted-foreground">
                    You can continue anyway — setup will still run, but expect
                    limited results on this hardware.
                  </p>
                </div>
              ) : null}

              {stageStep === "storage" ? (
                <div className="flex flex-col gap-3">
                  <p className="text-center text-sm text-muted-foreground">
                    AI Models can use tens of gigabytes. Pick a drive with
                    enough free space.
                    <br />
                    Minimum 50GB - Recommended 400GB.
                    <br />
                    You can change and migrate your data later in Settings.
                  </p>
                  <div className="flex flex-col gap-2">
                    <button
                      type="button"
                      disabled={storageBusy}
                      onClick={() => {
                        setStorageMode("default")
                        setStorageError(null)
                      }}
                      className={cn(
                        "flex flex-col items-start gap-0.5 rounded-lg border px-3 py-2.5 text-left text-sm transition-colors",
                        storageMode === "default"
                          ? "border-primary bg-primary/5"
                          : "border-border hover:bg-muted/50"
                      )}
                    >
                      <span className="font-medium">Default location</span>
                      <span className="font-mono text-xs break-all text-muted-foreground">
                        {storageInfo?.defaultPath ??
                          storageInfo?.locatorPath ??
                          storageInfo?.path ??
                          "…"}
                      </span>
                    </button>
                    <button
                      type="button"
                      disabled={storageBusy}
                      onClick={() => void selectCustomStorage()}
                      className={cn(
                        "flex flex-col items-start gap-0.5 rounded-lg border px-3 py-2.5 text-left text-sm transition-colors",
                        storageMode === "custom"
                          ? "border-primary bg-primary/5"
                          : "border-border hover:bg-muted/50"
                      )}
                    >
                      <span className="font-medium">Custom location</span>
                      <span className="text-xs break-all text-muted-foreground">
                        {customStoragePath ? (
                          <span className="font-mono">{customStoragePath}</span>
                        ) : (
                          "Choose a folder on another drive…"
                        )}
                      </span>
                    </button>
                  </div>
                  {storageError ? (
                    <OnboardingErrorAlert
                      title={storageError.title}
                      description={storageError.description}
                    />
                  ) : null}
                </div>
              ) : null}

              {stageStep === "gpu" ? (
                <div className="flex flex-col gap-3">
                  <p className="text-center text-sm text-muted-foreground">
                    This PC has more than one GPU vendor. Pick which one to use
                    for generation.
                    <br />
                    You can change your GPU selection later in Settings.
                  </p>
                  <div className="flex flex-col gap-2">
                    {options.map(({ vendor, adapter }, index) => {
                      const activeVendor = gpuChoice === vendor
                      return (
                        <button
                          key={vendor}
                          type="button"
                          disabled={gpuBusy}
                          onClick={() => setGpuSelected(vendor)}
                          className={cn(
                            "flex flex-col items-start gap-0.5 rounded-lg border px-3 py-2.5 text-left text-sm transition-colors",
                            activeVendor
                              ? "border-primary bg-primary/5"
                              : "border-border hover:bg-muted/50"
                          )}
                        >
                          <span className="flex w-full items-center justify-between gap-2">
                            <span className="font-medium">
                              {vendor === "nvidia"
                                ? "NVIDIA"
                                : vendor === "amd"
                                  ? "AMD"
                                  : "Intel"}
                            </span>
                            {index === 0 ? (
                              <span className="text-[10px] font-medium tracking-wide text-primary uppercase">
                                Recommended
                              </span>
                            ) : null}
                          </span>
                          <span className="text-xs text-muted-foreground">
                            {adapter.name}
                            {adapter.memoryTotal
                              ? ` · ${adapter.memoryTotal}`
                              : ""}
                          </span>
                        </button>
                      )
                    })}
                  </div>
                  {gpuError ? (
                    <OnboardingErrorAlert
                      title="Could not save GPU"
                      description={gpuError}
                    />
                  ) : null}
                </div>
              ) : null}

              {stageStep === "blueprint" ? (
                <div className="flex min-h-0 flex-1 flex-col gap-3">
                  <p className="shrink-0 text-center text-sm text-muted-foreground">
                    Official Blueprints only. Start with a recommended pick.
                    <br />
                    You can install more later from the library.
                  </p>
                  {catalog.length === 0 ? (
                    <div className="mx-auto flex w-full max-w-lg flex-col items-center gap-3">
                      <OnboardingErrorAlert
                        title={
                          blueprintsError
                            ? "Could not load Blueprints"
                            : "No Blueprints found"
                        }
                        description={
                          blueprintsError ??
                          "No Official Blueprints are available right now. Try again, or restart the app."
                        }
                      />
                      <Button
                        type="button"
                        variant="outline"
                        disabled={catalogRetrying || stageBusy}
                        onClick={() => void retryCatalog()}
                      >
                        {catalogRetrying ? "Retrying…" : "Retry"}
                      </Button>
                    </div>
                  ) : null}
                  <div className="relative min-h-0 flex-1">
                    <ScrollArea
                      className="absolute inset-0"
                      scrollFade
                      scrollbarGutter
                    >
                      <div className="space-y-5 pb-2">
                        {recommended.length > 0 ? (
                          <BlueprintGridSection
                            title="Recommended"
                            items={recommended}
                            selectedId={blueprintId}
                            onSelect={setBlueprintId}
                            blurbFor={recommendedBlurb}
                          />
                        ) : null}
                        {rest.length > 0 ? (
                          <BlueprintGridSection
                            title="More Official"
                            items={rest}
                            selectedId={blueprintId}
                            onSelect={setBlueprintId}
                          />
                        ) : null}
                      </div>
                    </ScrollArea>
                  </div>
                </div>
              ) : null}

              {stageStep === "hf" ? (
                <div className="flex flex-col gap-3">
                  <p className="text-center text-sm text-muted-foreground">
                    Optional — a Hugging Face token helps avoid download
                    throttling. You can skip this and add one later in Settings.
                  </p>
                  <Input
                    type="password"
                    autoComplete="off"
                    spellCheck={false}
                    placeholder="hf_…"
                    value={hfToken}
                    onChange={(e) => setHfToken(e.target.value)}
                    aria-label="Hugging Face access token"
                  />
                  <button
                    type="button"
                    className="text-left text-xs text-primary underline-offset-2 hover:underline"
                    onClick={() => void openExternalUrl(HF_TOKENS_URL)}
                  >
                    Create a read-only token on Hugging Face
                  </button>
                  {hfError ? (
                    <OnboardingErrorAlert
                      title="Could not save token"
                      description={hfError}
                    />
                  ) : null}
                </div>
              ) : null}

              {stageStep === "install" ? (
                <div className="flex flex-col items-center">
                  <OnboardingInstallProgress
                    snapshot={downloadSnapshot}
                    blueprintId={blueprintId}
                    comfyReady={isComfyReady(runtimes)}
                    speedBps={downloadSpeedBps}
                    runtimeMessage={runtimeMessage}
                    error={displayInstallError}
                    onRetry={retryInstall}
                    hideRetry
                  />
                </div>
              ) : null}
            </div>
          </div>

          <footer className="shrink-0 border-t border-border/50 py-4">
            <div className="grid min-h-9 grid-cols-[1fr_auto_1fr] items-center gap-3">
              <div className="flex min-w-0 items-center justify-start">
                {footerBack}
              </div>
              <p className="text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">
                Setup · {STEP_LABEL[stageStep]}
              </p>
              <div className="flex min-w-0 items-center justify-end">
                {footerPrimary}
              </div>
            </div>
          </footer>
        </div>
      </div>
    </div>
  )
}

function BlueprintGridSection({
  title,
  items,
  selectedId,
  onSelect,
  blurbFor,
}: {
  title: string
  items: Blueprint[]
  selectedId: string | null
  onSelect: (id: string) => void
  blurbFor?: (id: string) => string | null
}) {
  return (
    <section className="flex flex-col gap-3">
      <p className="text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">
        {title}
      </p>
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
        {items.map((bp) => (
          <BlueprintChoice
            key={bp.id}
            bp={bp}
            description={blurbFor?.(bp.id) ?? bp.description}
            selected={selectedId === bp.id}
            onSelect={() => onSelect(bp.id)}
          />
        ))}
      </div>
    </section>
  )
}

function BlueprintChoice({
  bp,
  description,
  selected,
  onSelect,
}: {
  bp: Blueprint
  description: string
  selected: boolean
  onSelect: () => void
}) {
  return (
    <button
      type="button"
      onClick={onSelect}
      className={cn(
        "group flex flex-col overflow-hidden rounded-xl border bg-card text-left transition-colors",
        selected
          ? "border-primary ring-1 ring-primary/40"
          : "border-border hover:border-white/20"
      )}
    >
      <span className="relative aspect-[4/3] w-full overflow-hidden bg-muted">
        {bp.thumbnailPath ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={gallerySrc(bp.thumbnailPath)}
            alt=""
            className="absolute inset-0 size-full object-cover transition-transform duration-300 group-hover:scale-[1.02]"
          />
        ) : (
          <span className="absolute inset-0 flex items-center justify-center bg-gradient-to-br from-zinc-800 to-zinc-950">
            <ImageIcon
              className="size-8 text-muted-foreground opacity-40"
              aria-hidden
            />
          </span>
        )}
      </span>
      <span className="flex flex-col gap-0.5 p-2.5">
        <span className="line-clamp-1 text-sm font-medium">{bp.name}</span>
        {description ? (
          <span className="line-clamp-2 text-xs text-muted-foreground">
            {description}
          </span>
        ) : null}
      </span>
    </button>
  )
}
