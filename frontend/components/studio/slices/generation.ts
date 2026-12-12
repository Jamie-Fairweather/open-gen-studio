import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import {
  cancelJob,
  discardTempToolImage,
  gallerySrc,
  generateImages,
  isTauri,
  saveTempToolImage,
} from "@/lib/host"
import { imageFileProblem } from "@/lib/host/raw-image"
import {
  SIDE_LENGTH_DEFAULT,
  aspectIdFromSize,
  sizeFromAspectAndSide,
} from "@/lib/image-size"
import { notifyHostError } from "@/lib/host-error"
import { notify, notifyError, notifyInfo } from "@/lib/notify"
import {
  IMG2IMG_DENOISE_DEFAULT,
  IMG2IMG_DENOISE_MAX,
  clampVaryStrength,
  flowNeeds,
  varyMode,
  varyRequest,
  type StartImage,
} from "@/lib/vary"
import {
  clampOutpaint,
  outpaintGrows,
  outpaintedSize,
  type InpaintEdit,
} from "@/lib/inpaint"
import { isInstalled, resolveUpscaleModelId } from "@/lib/blueprint-helpers"
import { needsControlNetModel } from "@/lib/controlnet"
import { missingStyleModels } from "@/lib/style-reference"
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
import { selectControlModel } from "../selectors/select-catalog"
import type { StudioStore } from "../studio-store-types"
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
import { pasteClipboardImage } from "./paste-image"

/** One toast for start-image problems, so a new one replaces the last. */
const START_IMAGE_TOAST_ID = "start-image"
/** Said when a start image is added in the browser preview. */
const START_IMAGE_DESKTOP_ONLY = "Starting from an image needs the desktop app."

/**
 * Prompt, size, start image (Vary), live preview, and Generate for the studio store. Whether a
 * generate is running, paused or waiting is read from `jobQueue` (see
 * `selectGenerateLane`), never stored here.
 */
export type GenerationSlice = {
  prompt: string
  aspectId: string
  sideLength: number
  /**
   * The aspect and size are the user's: picked on the size picker (or fitted
   * to their start image), restored from the saved session, or reused from an
   * image. Then switching Blueprint keeps them. Until then (a fresh install,
   * nothing saved) each Blueprint brings its own default size.
   */
  sizeChosen: boolean
  controlValues: Record<string, unknown>
  /**
   * Images one Generate queues (1 to `GENERATE_BATCH_MAX`): one job each, each with its
   * own random seed (or the next seeds after a fixed one). Above 1, Generate opens the
   * variations grid.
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
  /**
   * The image the next Generate starts from (a Vary), or null to start from
   * noise; with its inpaint mask and outpaint, if any. Saved with the session,
   * so it (and a dropped image's upload) is still there after a restart.
   */
  startImage: StartImage | null
  /** How much of the start image a Vary redraws (`IMG2IMG_DENOISE_MIN` to 1). */
  varyStrength: number
  /**
   * Start from `image`, or from noise again (null). A dropped image or a mask
   * the Studio lets go of is deleted, unless a queued job still reads it.
   */
  setStartImage: (image: StartImage | null) => void
  /** Set the Vary strength; out-of-range values are clamped. */
  setVaryStrength: (strength: number) => void
  /**
   * Edit mode: the start image is changed as the prompt says ("make the sky
   * purple") instead of varied. Only a Blueprint that can edit uses it
   * (`editSupported`); on any other the image is varied. Saved with the session.
   */
  editMode: boolean
  /** Turn Edit mode on or off. */
  setEditMode: (on: boolean) => void
  /** The inpaint mask editor is open over the start image. */
  inpaintEditorOpen: boolean
  /** Open or close the mask editor; it only opens with a start image set. */
  setInpaintEditorOpen: (open: boolean) => void
  /**
   * Keep what the mask editor hands back on the start image: save a newly
   * painted mask, and set the outpaint. The first mask or outpaint sets the
   * strength to 100% (its area is painted afresh), and the size's shape follows
   * the grown canvas, so the outpaint isn't cropped.
   */
  applyInpaint: (edit: InpaintEdit) => Promise<void>
  /**
   * The start image's pixels are known: match the size's aspect to it once, so
   * the Vary isn't cropped. Later calls (or another image's size) do nothing.
   */
  fitSizeToStartImage: (path: string, width: number, height: number) => void
  /**
   * Save a dropped or picked image file and start from it. Refuses (with a
   * toast) anything but a PNG, JPEG or WebP image of a sane size.
   */
  handleStartImageFile: (file: File) => Promise<void>
  /**
   * Save the image on the clipboard (Paste, or Ctrl+V on the Vary control or
   * in the prompt box) and start from it. Says so when there is none.
   */
  handleStartImagePaste: () => Promise<void>
  setGenStep: Dispatch<SetStateAction<GenerateStep | null>>
  setGenStatus: Dispatch<SetStateAction<GenerateStatus | null>>
  setAspectId: Dispatch<SetStateAction<string>>
  setSideLength: Dispatch<SetStateAction<number>>
  /** Mark the aspect and size as the user's (see `sizeChosen`). */
  setSizeChosen: (next: boolean) => void
}

/** Zustand slice: prompt, size, live preview, and Generate. */
export const createGenerationSlice: StateCreator<
  StudioStore,
  [],
  [],
  GenerationSlice
> = (set, get) => {
  return {
    prompt: "",
    aspectId: "1:1",
    sideLength: SIDE_LENGTH_DEFAULT,
    sizeChosen: false,
    controlValues: {},
    batchCount: 1,
    startImage: null,
    varyStrength: IMG2IMG_DENOISE_DEFAULT,
    editMode: false,
    inpaintEditorOpen: false,
    followLive: true,
    livePreviewSrc: null,
    pendingPreviewSrc: null,
    genStep: null,
    genStatus: null,

    applySize: (nextAspectId, nextSideLength) => {
      // On the loaded Blueprint's grid, within its caps (#468).
      const { width, height } = sizeFromAspectAndSide(
        nextAspectId,
        nextSideLength,
        get().detail?.sizeCaps
      )
      set((s) => ({
        aspectId: nextAspectId,
        sideLength: nextSideLength,
        sizeChosen: true,
        controlValues: { ...s.controlValues, width, height },
      }))
      // The size slider calls this on every tick: debounce the write.
      schedulePersistImageSession()
    },

    clearLivePreview: () => {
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
      if (!get().followLive || !get().livePreviewSrc) {
        set({ livePreviewSrc: next, pendingPreviewSrc: null })
        return
      }
      set({ pendingPreviewSrc: next })
    },

    promotePendingPreview: (loaded) => {
      set((s) => ({
        livePreviewSrc: loaded,
        ...(s.pendingPreviewSrc === loaded ? { pendingPreviewSrc: null } : {}),
      }))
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
        startImage: state.startImage,
        varyStrength: state.varyStrength,
        editMode: state.editMode,
        controlImage: state.controlImage,
        controlType: state.controlType,
        // Never a file made for another family than this Blueprint's.
        controlModel: selectControlModel(state),
        controlStrength: state.controlStrength,
        controlPreprocess: state.controlPreprocess,
        styleImage: state.styleImage,
        styleStrength: state.styleStrength,
        styleMethod: state.styleMethod,
        layoutBoxes: state.layoutBoxes,
      }
      const vary = varyRequest(payloadInput)
      const needs = flowNeeds(activeDetail?.flowType, vary)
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
        needsStartImage: needs === "start-image",
        // An edit's prompt is the instruction: it is still required.
        hasStartImage: vary !== null && !vary.edit,
        needsMask: needs === "mask",
        needsControlNetModel: needsControlNetModel(payloadInput),
        missingStyleModels: missingStyleModels(
          payloadInput,
          state.controlModelsCatalog
        ),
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
            // Each install shows its own failure.
            onClick: () =>
              get()
                .beginMissingModelsInstall(missing)
                .catch(() => {}),
          },
        })
        return
      }
      if (submit.action === "need-start-image") {
        notifyInfo(
          "Pick an image first",
          "This blueprint starts from an image. Drop one on the prompt bar, or use Vary on a gallery image.",
          "generate"
        )
        return
      }
      if (submit.action === "need-mask") {
        set({ inpaintEditorOpen: true })
        notifyInfo(
          "Paint where to change",
          "This blueprint repaints part of an image. Paint over that part, or extend the canvas, then Generate.",
          "generate"
        )
        return
      }
      if (submit.action === "need-controlnet-model") {
        // The ControlNet panel, with its model list, is in the Advanced rail.
        state.setAdvancedOpen(true)
        notifyInfo(
          "Pick a ControlNet model",
          "Pick the model that reads your control image in Advanced > ControlNet, or remove the image.",
          "generate"
        )
        return
      }
      if (submit.action === "install-style-models-first") {
        const { row } = submit
        // The Style reference panel shows the download's progress.
        state.setAdvancedOpen(true)
        notify({
          id: "generate",
          title: "Download the style models first",
          description: `The style reference needs ${row.name}.`,
          type: "info",
          action: {
            label: "Download",
            // The install shows its own failure.
            onClick: () =>
              get()
                .beginControlModelInstall(row.id)
                .catch(() => {}),
          },
        })
        return
      }
      if (submit.action === "need-prompt") {
        notifyInfo(
          "Prompt required",
          vary?.edit
            ? "Say what to change first, like “make the sky purple”."
            : "Enter a prompt first.",
          "generate"
        )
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

    setStartImage: (image) => {
      const was = get().startImage
      set({
        startImage: image,
        // The editor paints over the start image: nothing to paint over.
        ...(image ? {} : { inpaintEditorOpen: false }),
      })
      // Only a dropped image or a painted mask is ours to delete; the host also
      // keeps one a queued Vary still reads. Deleting is best effort: an upload
      // left behind is swept at the next launch.
      if (was && was.sourceId === null && was.path !== image?.path) {
        discardTempToolImage(was.path).catch(() => {})
      }
      if (was?.maskPath && was.maskPath !== image?.maskPath) {
        discardTempToolImage(was.maskPath).catch(() => {})
      }
      // A Select by name on the old picture has nothing to land on now.
      if (was && was.path !== image?.path) get().resetSelectByName()
      schedulePersistImageSession()
    },

    setVaryStrength: (strength) => {
      set({ varyStrength: clampVaryStrength(strength) })
      schedulePersistImageSession()
    },

    setEditMode: (on) => {
      set({ editMode: on })
      schedulePersistImageSession()
    },

    setInpaintEditorOpen: (open) => {
      const next = open && get().startImage !== null
      set({ inpaintEditorOpen: next })
      // A Select by name for the editor that closed must not land on the next one.
      if (!next) get().resetSelectByName()
    },

    applyInpaint: async ({ mask, outpaint, imageSize }) => {
      const before = get().startImage
      if (!before) return
      let maskPath = before.maskPath ?? null
      if (mask === null) maskPath = null
      if (mask) {
        try {
          maskPath = await saveTempToolImage(mask)
        } catch (e) {
          notifyHostError(e, "Couldn't save the mask", {
            id: START_IMAGE_TOAST_ID,
          })
          return
        }
      }
      const current = get().startImage
      // The start image changed while the mask saved: the mask was painted over
      // another picture.
      if (!current || current.path !== before.path) {
        if (mask && maskPath) discardTempToolImage(maskPath).catch(() => {})
        return
      }
      const grown = outpaintGrows(outpaint) ? clampOutpaint(outpaint) : null
      const next: StartImage = { ...current, maskPath, outpaint: grown }
      const sameGrowth =
        JSON.stringify(grown) ===
        JSON.stringify(
          outpaintGrows(current.outpaint)
            ? clampOutpaint(current.outpaint)
            : null
        )
      get().setStartImage(next)
      // A first mask or outpaint paints its area afresh.
      if (varyMode(current) === "vary" && varyMode(next) !== "vary") {
        get().setVaryStrength(IMG2IMG_DENOISE_MAX)
      }
      // Generate at the grown canvas's shape, so the new border isn't cropped
      // off (and at the image's own shape again once the outpaint is gone).
      if (imageSize && !sameGrowth) {
        const size = outpaintedSize(imageSize.width, imageSize.height, grown)
        get().applySize(
          aspectIdFromSize(size.width, size.height),
          get().sideLength
        )
      }
    },

    fitSizeToStartImage: (path, width, height) => {
      const { startImage, sideLength } = get()
      if (!startImage || startImage.path !== path || startImage.fitted) return
      if (!(width > 0) || !(height > 0)) return
      set({ startImage: { ...startImage, fitted: true } })
      get().applySize(aspectIdFromSize(width, height), sideLength)
    },

    handleStartImageFile: async (file) => {
      if (!isTauri()) {
        notifyInfo(
          "Desktop app only",
          START_IMAGE_DESKTOP_ONLY,
          START_IMAGE_TOAST_ID
        )
        return
      }
      // HEIC, AVIF, a non-image or a huge file: say so now, not after the queue.
      const problem = imageFileProblem(file)
      if (problem) {
        notifyError(
          problem,
          "Can't start from that image",
          START_IMAGE_TOAST_ID
        )
        return
      }
      try {
        const path = await saveTempToolImage(
          new Uint8Array(await file.arrayBuffer())
        )
        get().setStartImage({ path, sourceId: null, fitted: false })
      } catch (e) {
        notifyHostError(e, "Can't start from that image", {
          id: START_IMAGE_TOAST_ID,
        })
      }
    },

    handleStartImagePaste: async () => {
      const path = await pasteClipboardImage({
        title: "Can't start from that image",
        id: START_IMAGE_TOAST_ID,
        desktopOnly: START_IMAGE_DESKTOP_ONLY,
      })
      if (path) get().setStartImage({ path, sourceId: null, fitted: false })
    },

    setGenStep: (next) => set((s) => ({ genStep: applySet(s.genStep, next) })),

    setGenStatus: (next) =>
      set((s) => ({ genStatus: applySet(s.genStatus, next) })),

    setAspectId: (next) => {
      set((s) => ({ aspectId: applySet(s.aspectId, next) }))
      schedulePersistImageSession()
    },

    setSideLength: (next) => {
      set((s) => ({ sideLength: applySet(s.sideLength, next) }))
      schedulePersistImageSession()
    },

    setSizeChosen: (next) => set({ sizeChosen: next }),
  }
}
