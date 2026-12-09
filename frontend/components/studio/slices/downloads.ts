import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import {
  cancelDownload as hostCancelDownload,
  clearDownloadHistory as hostClearDownloadHistory,
  pauseDownload as hostPauseDownload,
  resumeDownload as hostResumeDownload,
  type DownloadJobView,
  type DownloadSnapshot,
  type DownloadSpec,
} from "@/lib/host"
import { nextPendingUpscaleIds } from "@/lib/catalog-install"
import type { StudioStore } from "../studio-store-types"
import { applySet } from "./helpers"

export const EMPTY_DOWNLOAD_SNAPSHOT: DownloadSnapshot = {
  active: null,
  paused: [],
  queued: [],
  history: [],
}

/** Download queue snapshot and transfer-speed state for the studio store. */
export type DownloadsSlice = {
  downloadSnapshot: DownloadSnapshot
  /** Smoothed transfer rate (bytes/sec) for the active download. */
  downloadSpeedBps: number
  /** No bytes have arrived for a while: show "stalled" instead of a stale speed and ETA. */
  downloadStalled: boolean
  setDownloadSnapshot: Dispatch<SetStateAction<DownloadSnapshot>>
  setDownloadSpeedBps: (bps: number) => void
  setDownloadStalled: (stalled: boolean) => void
  pauseDownload: (jobId: string) => Promise<void>
  resumeDownload: (jobId: string) => Promise<void>
  cancelDownload: (jobId: string) => Promise<void>
  /**
   * Install Catalog row `row` the way its own card's Install does (Blueprint, LoRA,
   * upscaler, ControlNet or Select by name model, …), so the Hugging Face token, CivitAI
   * key and licence dialogs still ask first. Each card's action shows its own failure.
   */
  installCatalogRow: (row: DownloadSpec) => Promise<void>
  /** Start a failed or cancelled download again, the way its card's Install would. */
  retryDownload: (job: DownloadJobView) => Promise<void>
  /** Drop every finished download from history. */
  clearDownloadHistory: () => Promise<void>
}

/** Zustand slice: download snapshot, speed, and pause/resume/cancel. */
export const createDownloadsSlice: StateCreator<
  StudioStore,
  [],
  [],
  DownloadsSlice
> = (set, get) => ({
  downloadSnapshot: EMPTY_DOWNLOAD_SNAPSHOT,
  downloadSpeedBps: 0,
  downloadStalled: false,

  setDownloadSnapshot: (next) =>
    set((s) => {
      const downloadSnapshot = applySet(s.downloadSnapshot, next)
      return {
        downloadSnapshot,
        pendingUpscaleIds: nextPendingUpscaleIds(
          s.pendingUpscaleIds,
          downloadSnapshot
        ),
      }
    }),

  setDownloadSpeedBps: (bps) => set({ downloadSpeedBps: bps }),
  setDownloadStalled: (stalled) => set({ downloadStalled: stalled }),

  pauseDownload: hostPauseDownload,
  resumeDownload: hostResumeDownload,
  cancelDownload: hostCancelDownload,

  installCatalogRow: async (row) => {
    const s = get()
    // Through the same actions as each card's Install, so token and terms gates still ask.
    switch (row.kind) {
      case "blueprint":
        return s.handleInstallBlueprint(row.id)
      case "lora":
        return s.beginLoraInstall(row.id, row.arch)
      case "upscale":
        return s.beginUpscaleInstall(row.id)
      case "control-model":
        return s.beginControlModelInstall(row.id)
      case "custom-node":
        return s.beginCustomNodeInstall(row.id)
      case "prompt-tools":
        return s.beginPromptToolsInstall(row.provider)
      case "runtime":
        return s.handleInstallComfy()
    }
  },

  // The job carries the Catalog row it installs.
  retryDownload: (job) => get().installCatalogRow(job.spec),

  clearDownloadHistory: hostClearDownloadHistory,
})
