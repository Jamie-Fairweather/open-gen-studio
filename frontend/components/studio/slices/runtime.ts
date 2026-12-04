import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import { startCatalogInstall } from "@/lib/catalog-install"
import { getDataDirMoveActive } from "@/lib/data-dir-move"
import { unfinishedJobs, type UnfinishedLists } from "@/lib/download-snapshot"
import {
  detectGpu,
  ensureDownload,
  installComfyui,
  listDownloads,
  listSettings,
  runtimePinsStatus,
  startComfyui,
  stopComfyui,
  type GpuInfo,
  type RuntimeInstall,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import {
  notifyDismiss,
  notifyError,
  notifyInfo,
  notifyProgress,
  notifySuccess,
  RUNTIME_TOAST_ID,
} from "@/lib/notify"
import type { StudioStore } from "../studio-store-types"
import { applySet, SETTING_GPU_VENDOR } from "./helpers"

async function comfyInstallVersion(
  runtimes: RuntimeInstall[]
): Promise<string> {
  const fromRow = runtimes.find((r) => r.engine === "comfyui")?.version?.trim()
  if (fromRow) return fromRow
  try {
    return (await runtimePinsStatus()).comfy.expected
  } catch {
    return ""
  }
}

/**
 * Installed + idle — safe to warm at app launch or right after a runtime install (not
 * mid-install / already up). A start that already failed, or a ComfyUI that crashed (both leave
 * `lastStartError`), waits for the user's "Start again" or the next job.
 */
export function canAutoStartComfy(
  runtimes: RuntimeInstall[],
  downloadSnapshot?: UnfinishedLists<{ kind: string }>
): boolean {
  const comfy = runtimes.find((r) => r.engine === "comfyui")
  if (!comfy?.installPath?.trim()) return false
  if (comfy.installState !== "installed") return false
  if (comfy.status !== "stopped") return false
  if (comfy.lastStartError) return false
  // A paused reinstall still owns the ComfyUI folder.
  if (
    downloadSnapshot &&
    unfinishedJobs(downloadSnapshot).some((j) => j.kind === "runtime")
  ) {
    return false
  }
  return true
}

/** First wait before an automatic start may run again after a failed start. */
export const AUTO_START_BACKOFF_BASE_MS = 5_000
/** Longest wait between automatic start attempts. */
export const AUTO_START_BACKOFF_MAX_MS = 5 * 60_000

/** How long automatic starts wait after `failures` failed starts in a row: doubles, capped. */
export function autoStartBackoffMs(failures: number): number {
  if (failures <= 0) return 0
  return Math.min(
    AUTO_START_BACKOFF_MAX_MS,
    AUTO_START_BACKOFF_BASE_MS * 2 ** (failures - 1)
  )
}

/** ComfyUI install/start/stop and GPU status for the studio store. */
export type RuntimeSlice = {
  runtimes: RuntimeInstall[]
  gpu: GpuInfo | null
  runtimeBusy: boolean
  runtimeMessage: string | null
  comfyHealthy: boolean
  /** The user pressed Stop; no automatic start runs until they start ComfyUI themselves. */
  comfyStoppedByUser: boolean
  /**
   * ComfyUI died on its own after it was running (the host's `exited` event). Its row then
   * holds the reason in `lastStartError`, so this is what tells a crash from a failed start.
   * Cleared as soon as ComfyUI starts again.
   */
  comfyCrashed: boolean
  setRuntimes: Dispatch<SetStateAction<RuntimeInstall[]>>
  setGpu: Dispatch<SetStateAction<GpuInfo | null>>
  setRuntimeBusy: Dispatch<SetStateAction<boolean>>
  setRuntimeMessage: Dispatch<SetStateAction<string | null>>
  setComfyHealthy: Dispatch<SetStateAction<boolean>>
  setComfyCrashed: Dispatch<SetStateAction<boolean>>
  handleInstallComfy: () => Promise<void>
  /**
   * Start ComfyUI. Single-flight: a call while a start is in progress joins it. `auto` is a
   * warm start (no spinner toast) that respects a user Stop and backs off after failed starts.
   */
  handleStartComfy: (opts?: { auto?: boolean }) => Promise<void>
  handleStopComfy: () => Promise<void>
  /** Stop ComfyUI, then start it again (Settings, after a launch option changed). */
  handleRestartComfy: () => Promise<void>
  /**
   * Warm ComfyUI when installed and idle. Called only at app launch and when a runtime install
   * finishes, never from download snapshots, so a stopped ComfyUI stays stopped.
   */
  maybeAutoStartComfy: () => void
}

/** Zustand slice: ComfyUI install/start/stop and GPU vendor gate. */
export const createRuntimeSlice: StateCreator<
  StudioStore,
  [],
  [],
  RuntimeSlice
> = (set, get) => {
  // Per store: the start call in progress, and the failure backoff for automatic starts.
  let startInFlight: Promise<void> | null = null
  let startFailures = 0
  let autoStartRetryAt = 0

  const runStart = async (auto: boolean) => {
    const s = get()
    s.setRuntimeBusy(true)
    s.setRuntimeMessage("Starting runtime…")
    if (!auto) {
      notifyProgress(RUNTIME_TOAST_ID, "Starting runtime")
    }
    try {
      await startComfyui()
      // Launched: later failures count from zero again.
      startFailures = 0
      autoStartRetryAt = 0
    } catch (e) {
      startFailures += 1
      autoStartRetryAt = Date.now() + autoStartBackoffMs(startFailures)
      s.setRuntimeBusy(false)
      s.setComfyHealthy(false)
      // Same id as the spinner: replaces it (or the last failure) instead of stacking toasts.
      notifyHostError(e, "Failed to start runtime", { id: RUNTIME_TOAST_ID })
    }
  }

  return {
    runtimes: [],
    gpu: null,
    runtimeBusy: false,
    runtimeMessage: null,
    comfyHealthy: false,
    comfyStoppedByUser: false,
    comfyCrashed: false,

    setRuntimes: (next) =>
      set((s) => ({ runtimes: applySet(s.runtimes, next) })),
    setGpu: (next) => set((s) => ({ gpu: applySet(s.gpu, next) })),
    setRuntimeBusy: (next) =>
      set((s) => ({ runtimeBusy: applySet(s.runtimeBusy, next) })),
    setRuntimeMessage: (next) =>
      set((s) => ({ runtimeMessage: applySet(s.runtimeMessage, next) })),
    setComfyHealthy: (next) =>
      set((s) => ({ comfyHealthy: applySet(s.comfyHealthy, next) })),
    setComfyCrashed: (next) =>
      set((s) => ({ comfyCrashed: applySet(s.comfyCrashed, next) })),

    handleInstallComfy: async () => {
      const s = get()
      // Startup detection may have failed (or not answered yet): ask again rather than
      // skip the vendor gate. Still unknown, the host detects and refuses on its own.
      const gpu =
        s.gpu ??
        (await detectGpu().then(
          (info) => {
            s.setGpu(info)
            return info
          },
          () => null
        ))
      if (gpu?.needsVendorChoice) {
        const settings = await listSettings().catch(
          () => ({}) as Record<string, string>
        )
        if (!settings[SETTING_GPU_VENDOR]?.trim()) {
          s.setGpuVendorDialogOpen(true)
          const message =
            "Choose which GPU to use before installing the runtime"
          notifyError(message, "GPU required")
          throw new Error(message)
        }
      }
      s.setRuntimeBusy(true)
      s.setRuntimeMessage("Queued ComfyUI install…")
      const ver = await comfyInstallVersion(s.runtimes)
      notifyInfo(
        "Installing Runtime",
        ver ? `Installing ComfyUI ${ver}` : "Installing ComfyUI…",
        "runtime-install"
      )
      try {
        // Force reinstall so GPU vendor / portable pin changes replace the old build.
        await startCatalogInstall(
          { kind: "runtime", engine: "comfyui" },
          { ensureDownload, installRuntime: installComfyui }
        )
        // Don't rely only on the event race — pull the snapshot so First-run
        // sees the queued runtime job immediately.
        const snap = await listDownloads().catch(() => null)
        if (snap) s.setDownloadSnapshot(snap)
      } catch (e) {
        s.setRuntimeBusy(false)
        s.setRuntimeMessage(null)
        const message = e instanceof Error ? e.message : String(e)
        notifyHostError(message, "ComfyUI install failed")
        throw e instanceof Error ? e : new Error(message)
      }
    },

    handleStartComfy: (opts) => {
      const auto = opts?.auto === true
      if (!auto) {
        // The user's own Start lifts a remembered Stop and the failure backoff, even when
        // it joins a start already in progress.
        startFailures = 0
        autoStartRetryAt = 0
        set({ comfyStoppedByUser: false })
      }
      if (startInFlight) return startInFlight
      if (auto) {
        if (get().comfyStoppedByUser) return Promise.resolve()
        if (Date.now() < autoStartRetryAt) return Promise.resolve()
      }
      const run = runStart(auto).finally(() => {
        startInFlight = null
      })
      startInFlight = run
      return run
    },

    handleStopComfy: async () => {
      const s = get()
      // Remember the Stop before the call returns, so nothing warms ComfyUI up meanwhile.
      set({ comfyStoppedByUser: true })
      s.setRuntimeBusy(true)
      try {
        await stopComfyui()
        s.setComfyHealthy(false)
        s.setRuntimeMessage("ComfyUI stopped")
        // A start still waiting for health is abandoned; don't leave its spinner up.
        notifyDismiss(RUNTIME_TOAST_ID)
        notifySuccess("ComfyUI stopped")
      } catch (e) {
        notifyHostError(e, "Failed to stop ComfyUI")
      } finally {
        s.setRuntimeBusy(false)
      }
    },

    handleRestartComfy: async () => {
      await get().handleStopComfy()
      // A user start: it lifts the Stop just recorded.
      await get().handleStartComfy()
    },

    maybeAutoStartComfy: () => {
      const s = get()
      if (s.comfyStoppedByUser) return
      // Rust refuses anyway while the library moves; don't toast about it.
      if (getDataDirMoveActive()) return
      if (!canAutoStartComfy(s.runtimes, s.downloadSnapshot)) return
      // handleStartComfy shows its own failure.
      s.handleStartComfy({ auto: true }).catch(() => {})
    },
  }
}
