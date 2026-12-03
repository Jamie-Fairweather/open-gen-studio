import {
  onDownloadManager,
  onDownloadProgress,
  type DownloadProgress,
} from "@/lib/host"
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
      return p.error ? `Download failed: ${p.error}` : "Download failed"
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
  const speedTracker = createDownloadSpeedTracker((bps) => {
    getStore().setDownloadSpeedBps(bps)
  })

  void onDownloadManager((snap) => {
    getStore().setDownloadSnapshot(snap)
    const runtimePending =
      snap.active?.kind === "runtime" ||
      snap.queued.some((j) => j.kind === "runtime")
    if (!runtimePending) {
      const failedRuntime = [...snap.history]
        .reverse()
        .find((j) => j.kind === "runtime" && j.status === "error")
      if (failedRuntime) {
        // Closing mid-extract can miss runtimes://progress; clear busy from the job.
        getStore().setRuntimeBusy(false)
        if (failedRuntime.error) {
          getStore().setRuntimeMessage(failedRuntime.error)
        }
      }
    }
    // No warm-start here: snapshots arrive every ~800 ms during any download, and a start
    // from them would undo the user's Stop. Install "done" (runtimes://progress) warms it.
  }).then((u) => {
    handles.unlistenDownloadManager = u
  })

  void onDownloadProgress((p) => {
    speedTracker.update(p)
    // The download manager runs one job at a time; only the ComfyUI install's own files
    // belong on the ComfyUI card, not LoRA / Blueprint / upscaler downloads.
    if (getStore().downloadSnapshot.active?.kind !== "runtime") return
    getStore().setRuntimeMessage(
      runtimeDownloadMessage(p, speedTracker.getEmaSpeed())
    )
  }).then((u) => {
    handles.unlistenDownload = u
  })
}
