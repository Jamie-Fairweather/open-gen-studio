import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import { cancelJob, gallerySrc, generateImages } from "@/lib/host"
import { SIDE_LENGTH_DEFAULT, sizeFromAspectAndSide } from "@/lib/image-size"
import { notifyHostError } from "@/lib/host-error"
import { notify, notifyInfo } from "@/lib/notify"
import { isInstalled, resolveUpscaleModelId } from "@/lib/blueprint-helpers"
import {
  buildGenerateValues,
  clampBatchCount,
  describeMissingModels,
  findMissingModels,
  gpuLaneHolder,
  planGenerateLane,
  planGenerateSubmit,
  readGenerateLane,
  type BuildGenerateValuesInput,
  type GenerateStatus,
  type GenerateStep,
} from "@/lib/generate-lane"
import type { StudioStore } from "../studio-store-types"
import { studioRefs } from "../studio-refs"
import {
  applySet,
  computeActiveSelectedId,
  computeActiveDetail,
  computeDetailState,
  computeTabBlueprints,
} from "./helpers"
import {
  flushPersistImageSession,
  schedulePersistImageSession,
} from "./session-persist"

/**
 * Prompt, size, live preview, and Generate for the studio store. Whether a
 * generate is running, paused or waiting is read from `jobQueue` (see
 * `selectGenerateLane`), never stored here.
 */
export type GenerationSlice = {
  prompt: string
  aspectId: string
  sideLength: number
  controlValues: Record<string, unknown>
  /**
   * Images one Generate queues (1 to `GENERATE_BATCH_MAX`): one job each, with
   * increasing seeds. Above 1, Generate opens the variations grid.
   */
  batchCount: number
  /** Stage follows live preview when true; gallery selection wins when false. */
  followLive: boolean
  livePreviewSrc: string | null
  pendingPreviewSrc: string | null
  genStep: GenerateStep | null
  /** Latest stage line a generate Job reported (upscale, queue, run…). */
  genStatus: GenerateStatus | null
  applySize: (nextAspectId: string, nextSideLength: number) => void
  clearLivePreview: () => void
  queueLivePreview: (path: string) => void
  promotePendingPreview: (loaded: string) => void
  enterFollowLive: () => void
  handleGenerate: () => Promise<void>
  /**
   * Cancel the generate Job holding the GPU lane (running or paused). Generates
   * only waiting their turn are left alone; the queue rail cancels those.
   */
  cancelGenerate: () => Promise<void>
  /** Forget the step and stage line of a Job that paused or finished. */
  dropGenProgress: (jobId: string) => void
  /**
   * Put a prompt from the prompt library in the prompt bar. Its negative replaces the
   * current one only when it has one, so a prompt saved without a negative never wipes
   * the one being used.
   */
  applyLibraryPrompt: (entry: { prompt: string; negative: string }) => void
  setPrompt: Dispatch<SetStateAction<string>>
  setControlValues: Dispatch<SetStateAction<Record<string, unknown>>>
  /** Set the batch count; out-of-range values are clamped. */
  setBatchCount: Dispatch<SetStateAction<number>>
  setGenStep: Dispatch<SetStateAction<GenerateStep | null>>
  setGenStatus: Dispatch<SetStateAction<GenerateStatus | null>>
  setAspectId: Dispatch<SetStateAction<string>>
  setSideLength: Dispatch<SetStateAction<number>>
}

/** Zustand slice: prompt, size, live preview, and Generate. */
export const createGenerationSlice: StateCreator<
  StudioStore,
  [],
  [],
  GenerationSlice
> = (set, get) => {
  studioRefs.aspectId = "1:1"
  studioRefs.sideLength = SIDE_LENGTH_DEFAULT

  return {
    prompt: "",
    aspectId: "1:1",
    sideLength: SIDE_LENGTH_DEFAULT,
    controlValues: {},
    batchCount: 1,
    followLive: true,
    livePreviewSrc: null,
    pendingPreviewSrc: null,
    genStep: null,
    genStatus: null,

    applySize: (nextAspectId, nextSideLength) => {
      const { width, height } = sizeFromAspectAndSide(
        nextAspectId,
        nextSideLength
      )
      studioRefs.aspectId = nextAspectId
      studioRefs.sideLength = nextSideLength
      set((s) => ({
        aspectId: nextAspectId,
        sideLength: nextSideLength,
        controlValues: { ...s.controlValues, width, height },
      }))
      // The size slider calls this on every tick: debounce the write.
      schedulePersistImageSession()
    },

    clearLivePreview: () => {
      studioRefs.livePreviewSrc = null
      studioRefs.pendingPreviewSrc = null
      set({
        livePreviewSrc: null,
        pendingPreviewSrc: null,
        genStep: null,
        genStatus: null,
      })
    },

    queueLivePreview: (path) => {
      const next = `${gallerySrc(path)}?t=${Date.now()}`
      // Crossfade buffer only while the stage is following live; browsing
      // updates the ghost thumb immediately.
      if (!get().followLive || !studioRefs.livePreviewSrc) {
        studioRefs.livePreviewSrc = next
        studioRefs.pendingPreviewSrc = null
        set({ livePreviewSrc: next, pendingPreviewSrc: null })
        return
      }
      studioRefs.pendingPreviewSrc = next
      set({ pendingPreviewSrc: next })
    },

    promotePendingPreview: (loaded) => {
      studioRefs.livePreviewSrc = loaded
      set({ livePreviewSrc: loaded })
      if (studioRefs.pendingPreviewSrc === loaded) {
        studioRefs.pendingPreviewSrc = null
        set({ pendingPreviewSrc: null })
      }
    },

    enterFollowLive: () => {
      set({ followLive: true })
      flushPersistImageSession()
    },

    handleGenerate: async () => {
      const state = get()
      const tabBlueprints = computeTabBlueprints(
        state.blueprints,
        state.studioTab
      )
      const activeSelectedId = computeActiveSelectedId(
        tabBlueprints,
        state.selectedId
      )
      const selected =
        tabBlueprints.find((bp) => bp.id === activeSelectedId) ?? null
      const activeDetail = computeActiveDetail(state.detail, activeSelectedId)
      const payloadInput: BuildGenerateValuesInput = {
        prompt: state.prompt,
        controlValues: state.controlValues,
        activeDetail,
        activeArch: activeDetail?.arch ?? null,
        loraStack: state.loraStack,
        loraPacks: state.loraPacks,
        studioTab: state.studioTab,
        upscaleEnabled: state.upscaleEnabled,
        // Same model the Refine menu shows, even when the stored id is stale.
        upscaleModelId: resolveUpscaleModelId(
          state.upscaleModels,
          state.upscaleModelId
        ),
        usduEnabled: state.usduEnabled,
        usduScale: state.usduScale,
        usduSteps: state.usduSteps,
        usduDenoise: state.usduDenoise,
      }
      const submit = planGenerateSubmit({
        catalogReady: state.blueprintsLoaded,
        blueprintId: selected?.id ?? null,
        installed: selected ? isInstalled(selected) : false,
        modelsReady: selected?.modelsReady,
        modelCount: selected?.modelCount,
        detailState: computeDetailState(
          state.detail,
          state.detailLoad,
          activeSelectedId
        ),
        prompt: state.prompt,
        missingModels: findMissingModels({
          ...payloadInput,
          upscaleModels: state.upscaleModels,
        }),
      })
      if (submit.action === "wait-catalog") {
        notifyInfo(
          "Loading blueprints",
          "Almost ready - try Generate again in a moment.",
          "generate"
        )
        return
      }
      if (submit.action === "pick-blueprint") {
        state.setPickerOpen(true)
        return
      }
      if (submit.action === "install-first") {
        state.setPickerOpen(true)
        notifyInfo(
          "Install models first",
          "Install this blueprint’s models before generating.",
          "generate"
        )
        return
      }
      // The controls still hold another Blueprint's steps/CFG/size/LoRAs
      // until this one's detail lands: never send that mix.
      if (submit.action === "wait-detail") {
        notifyInfo(
          "Loading blueprint",
          "Its settings are still loading - try Generate again in a moment.",
          "generate"
        )
        return
      }
      if (submit.action === "retry-detail") {
        state.retryDetailLoad()
        notifyInfo(
          "Loading blueprint again",
          "Its settings didn't load last time - try Generate again in a moment.",
          "generate"
        )
        return
      }
      // Queueing now would only fail once the job's turn comes: offer the install.
      if (submit.action === "install-models-first") {
        const { missing } = submit
        notify({
          id: "generate",
          title: "Install first",
          description: describeMissingModels(missing),
          type: "info",
          action: {
            label: "Install",
            onClick: () => void get().beginMissingModelsInstall(missing),
          },
        })
        return
      }
      if (submit.action === "need-prompt") {
        notifyInfo("Prompt required", "Enter a prompt first.", "generate")
        return
      }

      // The lane is read from the GPU queue; the job shows up there (and
      // moves the lane on) through `jobs://queue`, so a failed submit leaves
      // nothing to undo, and a Job that fails fast leaves nothing behind.
      const lane = planGenerateLane({
        generating: readGenerateLane(state.jobQueue).state !== "idle",
        laneHeld: gpuLaneHolder(state.jobQueue) !== undefined,
      })
      // Generate re-enters follow-live; Add to queue leaves browse alone.
      const batchCount = clampBatchCount(state.batchCount)
      if (lane.followLive) {
        // A batch is watched as a grid; one image as itself.
        set({
          followLive: true,
          stageView: batchCount > 1 ? "grid" : "single",
        })
      }
      // Only reset stage preview/step when starting a fresh lane — queueing
      // while something holds the lane must not blank the live preview.
      if (lane.action === "start-lane") {
        state.clearLivePreview()
      }
      try {
        const values = buildGenerateValues(payloadInput)
        const jobs = await generateImages(
          submit.blueprintId,
          values,
          batchCount
        )
        if (jobs[0]) get().acknowledgeQueuedJob(jobs[0].id)
      } catch (e) {
        notifyHostError(e, "Generation failed")
      }
    },

    cancelGenerate: async () => {
      const { jobId } = readGenerateLane(get().jobQueue)
      if (!jobId) return
      try {
        await cancelJob(jobId)
      } catch (e) {
        notifyHostError(e, "Couldn't cancel the image")
      }
    },

    dropGenProgress: (jobId) =>
      set((s) => ({
        genStep: s.genStep?.jobId === jobId ? null : s.genStep,
        genStatus: s.genStatus?.jobId === jobId ? null : s.genStatus,
      })),

    applyLibraryPrompt: ({ prompt, negative }) => {
      set((s) => ({
        prompt,
        controlValues: negative
          ? { ...s.controlValues, negative }
          : s.controlValues,
      }))
      schedulePersistImageSession()
    },

    setPrompt: (next) => {
      set((s) => ({ prompt: applySet(s.prompt, next) }))
      schedulePersistImageSession()
    },

    setControlValues: (next) => {
      set((s) => ({ controlValues: applySet(s.controlValues, next) }))
      schedulePersistImageSession()
    },

    setBatchCount: (next) => {
      set((s) => ({
        batchCount: clampBatchCount(applySet(s.batchCount, next)),
      }))
      schedulePersistImageSession()
    },

    setGenStep: (next) => set((s) => ({ genStep: applySet(s.genStep, next) })),

    setGenStatus: (next) =>
      set((s) => ({ genStatus: applySet(s.genStatus, next) })),

    setAspectId: (next) => {
      set((s) => {
        const aspectId = applySet(s.aspectId, next)
        studioRefs.aspectId = aspectId
        return { aspectId }
      })
      schedulePersistImageSession()
    },

    setSideLength: (next) => {
      set((s) => {
        const sideLength = applySet(s.sideLength, next)
        studioRefs.sideLength = sideLength
        return { sideLength }
      })
      schedulePersistImageSession()
    },
  }
}
