import type { StateCreator } from "zustand"
import {
  cancelJob,
  discardTempToolImage,
  isTauri,
  removeBackground,
  segmentationModel,
  selectMaskByName,
  type ControlModelInfo,
  type GalleryItem,
  type JobProgress,
} from "@/lib/host"
import {
  gpuLaneHolder,
  planGenerateLane,
  readGenerateLane,
} from "@/lib/generate-lane"
import { isChatJob } from "@/lib/chat/job-origin"
import { notifyHostError } from "@/lib/host-error"
import { notify, notifyInfo } from "@/lib/notify"
import type { StudioStore } from "../studio-store-types"

/** One toast for Remove background, so a new one replaces the last. */
const REMOVE_BACKGROUND_TOAST_ID = "remove-background"
/** What Select by name says while its job waits its turn. */
const WAITING = "Waiting in queue…"

/** A Select by name job the mask editor is waiting on. */
export type SelectMaskRun = {
  /** The job, null until the host answered the request. */
  jobId: string | null
  /** The picture it masks: the start image's path when it was asked. */
  imagePath: string
  /** What it looks for, as typed. */
  query: string
  /** The job's latest status line (waiting, starting ComfyUI, selecting…). */
  status: string
}

/** A mask Select by name made, for the mask editor to add to its strokes. */
export type SelectedMask = {
  /** The mask's upload (grey PNG, white is selected). Deleted once taken. */
  path: string
  /** The picture it was made for; the editor drops it for any other picture. */
  imagePath: string
  query: string
}

/**
 * What the last Select by name said: it found nothing (a plain answer, worded by
 * the host), or its job failed (a host error, shown through `explainError`).
 */
export type SelectMaskNote = {
  kind: "not-found" | "error"
  message: string
}

/**
 * Select by name in the mask editor and Remove background on gallery images,
 * both run by the WeVisOne-VL catalog model (installed from its Download button
 * the first time either is used).
 */
export type SegmentSlice = {
  /** The Select by name job running for the mask editor; null when none is. */
  selectMask: SelectMaskRun | null
  /** Why the last Select by name found nothing or failed; null after a new try. */
  selectMaskNote: SelectMaskNote | null
  /** A mask waiting for the editor to take it; null when there is none. */
  selectedMask: SelectedMask | null
  /**
   * Select what `query` names in the start image: queues a Select by name job,
   * whose mask lands in `selectedMask`. Does nothing while one runs, without a
   * start image, or for an empty phrase; says so when the model isn't installed.
   */
  handleSelectByName: (query: string) => Promise<void>
  /**
   * Route a `select-mask` job's progress (from `jobs://progress`) to the editor. A job
   * Chat queued is ignored: its mask is never taken or deleted here.
   */
  handleSelectMaskProgress: (p: JobProgress) => void
  /** The editor took `selectedMask` (or can't use it): forget it and delete its upload. */
  takeSelectedMask: () => void
  /**
   * The editor closed: cancel a Select by name still running, and drop its mask
   * and error, so nothing lands on the next picture.
   */
  resetSelectByName: () => void
  /**
   * Queue a Remove background job for a gallery image (a stable callback for every
   * tile and the viewer). Like Upscale, an idle lane follows it live, so the
   * cut-out lands on stage. Without the model installed it offers the download.
   */
  handleRemoveBackground: (item: GalleryItem) => Promise<void>
}

/** True for a progress stage that ends the job. */
function isFinal(stage: JobProgress["stage"]): boolean {
  return stage === "done" || stage === "error" || stage === "cancelled"
}

/** Zustand slice: Select by name and Remove background. */
export const createSegmentSlice: StateCreator<
  StudioStore,
  [],
  [],
  SegmentSlice
> = (set, get) => {
  // Final events for jobs no one has claimed yet: a run's event can beat the answer
  // to its request. Kept by job id until the request answers.
  const unclaimed = new Map<string, JobProgress>()

  /** Delete the mask an event carries that no editor will take. */
  const dropMask = (p: JobProgress) => {
    if (p.maskPath) discardTempToolImage(p.maskPath).catch(() => {})
  }

  /** Apply `p` to the running Select by name `run` (whose job it is). */
  const apply = (run: SelectMaskRun, p: JobProgress) => {
    if (p.stage === "done") {
      // Finding nothing is an answer: the job completes with no mask.
      set({
        selectMask: null,
        selectedMask: p.maskPath
          ? { path: p.maskPath, imagePath: run.imagePath, query: run.query }
          : null,
        selectMaskNote: p.maskPath
          ? null
          : {
              kind: "not-found",
              message: p.message || `Couldn't find "${run.query}".`,
            },
      })
      return
    }
    if (p.stage === "error") {
      set({
        selectMask: null,
        selectMaskNote: { kind: "error", message: p.message },
      })
      return
    }
    if (p.stage === "cancelled") {
      set({ selectMask: null })
      return
    }
    const status = p.stage === "paused" ? "Paused" : p.message
    if (status) set({ selectMask: { ...run, status } })
  }

  /** The model Select by name and Remove background run, listing it first if need be. */
  const loadModel = async (): Promise<ControlModelInfo | null> => {
    const listed = segmentationModel(get().controlModelsCatalog)
    if (listed) return listed
    await get().loadControlModels()
    return segmentationModel(get().controlModelsCatalog)
  }

  /** Offer to download `model`, which `feature` needs. */
  const offerDownload = (model: ControlModelInfo, feature: string) => {
    notify({
      id: REMOVE_BACKGROUND_TOAST_ID,
      title: "Download the model first",
      description: `${feature} needs ${model.name}, a one-time download.`,
      type: "info",
      action: {
        label: "Download",
        onClick: () => {
          // The install shows its own failure.
          get()
            .beginControlModelInstall(model.id)
            .catch(() => {})
        },
      },
    })
  }

  return {
    selectMask: null,
    selectMaskNote: null,
    selectedMask: null,

    handleSelectByName: async (rawQuery) => {
      const image = get().startImage
      const query = rawQuery.trim()
      if (!image || !query || get().selectMask) return
      // Not listed yet: the host says so if the model is missing.
      const model = segmentationModel(get().controlModelsCatalog)
      if (model && !model.ready) {
        offerDownload(model, "Select by name")
        return
      }
      const run: SelectMaskRun = {
        jobId: null,
        imagePath: image.path,
        query,
        status: WAITING,
      }
      set({ selectMask: run, selectMaskNote: null })
      let jobId: string
      try {
        jobId = (await selectMaskByName(image.path, query)).id
      } catch (e) {
        if (get().selectMask === run) set({ selectMask: null })
        notifyHostError(e, "Couldn't select by name")
        return
      }
      // Cancelled (or the editor closed) while the request was on its way.
      if (get().selectMask !== run) {
        cancelJob(jobId).catch(() => {})
        const early = unclaimed.get(jobId)
        if (early) dropMask(early)
        unclaimed.delete(jobId)
        return
      }
      const claimed = { ...run, jobId }
      set({ selectMask: claimed })
      const early = unclaimed.get(jobId)
      unclaimed.delete(jobId)
      // Anything else held is from a job the editor gave up on: nothing claims it now.
      for (const stale of unclaimed.values()) dropMask(stale)
      unclaimed.clear()
      if (early) apply(claimed, early)
    },

    handleSelectMaskProgress: (p) => {
      // A chat step's mask, which the chat's inpaint job reads next: never hold or
      // delete it. The listener already sends these to the chat; this backs it up.
      if (isChatJob(p)) return
      const run = get().selectMask
      if (run && run.jobId === p.jobId) {
        apply(run, p)
        return
      }
      if (!isFinal(p.stage)) return
      // A request still on its way may be about to claim this job.
      if (run && run.jobId === null) {
        unclaimed.set(p.jobId, p)
        return
      }
      // A job the editor gave up on: its mask has nowhere to go.
      dropMask(p)
    },

    takeSelectedMask: () => {
      const mask = get().selectedMask
      if (!mask) return
      set({ selectedMask: null })
      discardTempToolImage(mask.path).catch(() => {})
    },

    resetSelectByName: () => {
      const run = get().selectMask
      set({ selectMask: null, selectMaskNote: null })
      // A request still on its way cancels its job when it answers.
      if (run?.jobId) cancelJob(run.jobId).catch(() => {})
      get().takeSelectedMask()
    },

    handleRemoveBackground: async (item) => {
      if (!isTauri()) {
        notifyInfo(
          "Desktop app only",
          "Remove background needs the desktop app.",
          REMOVE_BACKGROUND_TOAST_ID
        )
        return
      }
      const model = await loadModel()
      if (model && !model.ready) {
        offerDownload(model, "Remove background")
        return
      }
      const queue = get().jobQueue
      const lane = planGenerateLane({
        generating: readGenerateLane(queue).state !== "idle",
        laneHeld: gpuLaneHolder(queue) !== undefined,
      })
      try {
        // With no model listed (an older host), the host says what is missing.
        const job = await removeBackground(item.id)
        if (lane.followLive) set({ followLive: true, stageView: "single" })
        // Only a fresh lane drops the stage preview; one queued behind keeps it.
        if (lane.action === "start-lane") get().clearLivePreview()
        get().acknowledgeQueuedJob(job.id)
      } catch (e) {
        notifyHostError(e, "Couldn't remove the background", {
          id: REMOVE_BACKGROUND_TOAST_ID,
        })
      }
    },
  }
}
