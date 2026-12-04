import {
  onDownloadManager,
  onDownloadProgress,
  type DownloadProgress,
} from "@/lib/host"
import { unfinishedJobs } from "@/lib/download-snapshot"
import { explainError } from "@/lib/explain-error"
import { MIN_ETA_SPEED_BPS } from "@/lib/download-thresholds"
import { formatBytes, formatEta } from "@/lib/format"
import { createDownloadSpeedTracker } from "@/components/studio/bootstrap/download-speed"
import type {
  GetStore,
  HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/**
 * ComfyUI card text for one runtime download event. Only `done` says complete; a pause,
 * cancel or failure says so instead.
 */
export function runtimeDownloadMessage(
  p: Pick<DownloadProgress, "status" | "downloaded" | "total" | "error">,
  emaSpeedBps: number
): string {
  switch (p.status) {
    case "done":
      return "Download complete"
    case "paused":
      return "Download paused"
    case "cancelled":
      return "Download cancelled"
    case "failed":
      // The host's text in plain words; the raw text stays in the app log.
      return p.error
        ? `Download failed: ${explainError(p.error).message}`
        : "Download failed"
    case "downloading":
      break
  }
  const total = p.total ? ` / ${formatBytes(p.total)}` : ""
  const pct =
    p.total && p.total > 0
      ? ` (${Math.min(100, Math.round((p.downloaded / p.total) * 100))}%)`
      : ""
  let etaSuffix = ""
  if (
    p.total != null &&
    p.total > p.downloaded &&
    emaSpeedBps > MIN_ETA_SPEED_BPS
  ) {
    const remain = p.total - p.downloaded
    etaSuffix = ` · ${formatBytes(emaSpeedBps)}/s · ETA ${formatEta(remain / emaSpeedBps)}`
  }
  return `Downloading… ${formatBytes(p.downloaded)}${total}${pct}${etaSuffix}`
}

/** Bind download-manager and download-progress host events; writes snapshot, speed, and runtime message into the store. */
export function registerDownloadListeners(
  handles: HostListenerHandles,
  getStore: GetStore
) {
  const speedTracker = createDownloadSpeedTracker(
    (bps) => getStore().setDownloadSpeedBps(bps),
    (stalled) => getStore().setDownloadStalled(stalled)
  )
  // Progress events stop when bytes do; the clock is what notices a stall.
  const ticker = setInterval(() => speedTracker.tick(), 1_000)
  handles.add(Promise.resolve(() => clearInterval(ticker)))

  handles.add(
    onDownloadManager((snap) => {
      getStore().setDownloadSnapshot(snap)
      const runtimePending = unfinishedJobs(snap).some(
        (j) => j.kind === "runtime"
      )
      if (!runtimePending) {
        // History is newest first: only the latest ComfyUI install says how it stands.
        const lastRuntime = snap.history.find((j) => j.kind === "runtime")
        const failedRuntime =
          lastRuntime?.status === "error" ? lastRuntime : null
        if (failedRuntime) {
          // Closing mid-extract can miss runtimes://progress; clear busy from the job.
          getStore().setRuntimeBusy(false)
          if (failedRuntime.error) {
            getStore().setRuntimeMessage(
              explainError(failedRuntime.error, "ComfyUI install failed")
                .message
            )
          }
        }
      }
      // No warm-start here: snapshots arrive every ~800 ms during any download, and a start
      // from them would undo the user's Stop. Install "done" (runtimes://progress) warms it.
    })
  )

  handles.add(
    onDownloadProgress((p) => {
      speedTracker.update(p)
      // The download manager runs one job at a time; only the ComfyUI install's own files
      // belong on the ComfyUI card, not LoRA / Blueprint / upscaler downloads.
      if (getStore().downloadSnapshot.active?.kind !== "runtime") return
      getStore().setRuntimeMessage(
        runtimeDownloadMessage(p, speedTracker.getEmaSpeed())
      )
    })
  )
}
