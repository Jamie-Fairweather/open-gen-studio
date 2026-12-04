import type { StateCreator } from "zustand"
import {
  CONTROLNET_STRENGTH_DEFAULT,
  CONTROL_TYPE_DEFAULT,
  clampControlStrength,
  controlNetModelNames,
  type ControlImage,
  type ControlType,
} from "@/lib/controlnet"
import {
  discardTempToolImage,
  isTauri,
  listModelFiles,
  openModelsDir,
  saveTempToolImage,
} from "@/lib/host"
import { imageFileProblem } from "@/lib/host/raw-image"
import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifyInfo } from "@/lib/notify"
import type { StudioStore } from "../studio-store-types"

/** One toast for control-image problems, so a new one replaces the last. */
const CONTROL_IMAGE_TOAST_ID = "control-image"

/**
 * ControlNet for the studio store: the control image that steers the next
 * Generate, what it shows, the ControlNet model and its strength. Kept for this
 * session only: an upload it names is deleted at launch.
 */
export type ControlNetSlice = {
  /** The image the next Generate is steered by, or null for none. */
  controlImage: ControlImage | null
  /** What the control image shows (edges are traced from any picture). */
  controlType: ControlType
  /** File name in the shared `controlnet` models folder; empty when none is picked. */
  controlModel: string
  /** How strongly the control image steers (`CONTROLNET_STRENGTH_MIN` to `_MAX`). */
  controlStrength: number
  /**
   * The ControlNet model files installed, from the last listing; null until the
   * first one lands.
   */
  controlNetModels: string[] | null
  /**
   * Steer with `image`, or with nothing (null). The upload it replaces is
   * deleted, unless a queued job still reads it.
   */
  setControlImage: (image: ControlImage | null) => void
  setControlType: (type: ControlType) => void
  setControlModel: (model: string) => void
  /** Set the strength; out-of-range values are clamped. */
  setControlStrength: (strength: number) => void
  /**
   * Save a dropped or picked image file and steer with it. Refuses (with a
   * toast) anything but a PNG, JPEG or WebP image of a sane size.
   */
  handleControlImageFile: (file: File) => Promise<void>
  /**
   * List the ControlNet models installed. With none picked (or the picked one
   * gone), the first one is picked.
   */
  loadControlNetModels: () => Promise<void>
  /** Open the shared models folder, where ControlNet files go in `controlnet`. */
  openControlNetModelsFolder: () => Promise<void>
}

/** Zustand slice: the ControlNet control image, type, model and strength. */
export const createControlNetSlice: StateCreator<
  StudioStore,
  [],
  [],
  ControlNetSlice
> = (set, get) => ({
  controlImage: null,
  controlType: CONTROL_TYPE_DEFAULT,
  controlModel: "",
  controlStrength: CONTROLNET_STRENGTH_DEFAULT,
  controlNetModels: null,

  setControlImage: (image) => {
    const was = get().controlImage
    set({ controlImage: image })
    // Every control image is an upload; the host also keeps one a queued job reads.
    if (was && was.path !== image?.path) {
      void discardTempToolImage(was.path).catch(() => {})
    }
  },

  setControlType: (controlType) => set({ controlType }),

  setControlModel: (controlModel) => set({ controlModel }),

  setControlStrength: (strength) =>
    set({ controlStrength: clampControlStrength(strength) }),

  handleControlImageFile: async (file) => {
    if (!isTauri()) {
      notifyInfo(
        "Desktop app only",
        "ControlNet needs the desktop app.",
        CONTROL_IMAGE_TOAST_ID
      )
      return
    }
    // HEIC, AVIF, a non-image or a huge file: say so now, not after the queue.
    const problem = imageFileProblem(file)
    if (problem) {
      notifyError(
        problem,
        "Can't use that control image",
        CONTROL_IMAGE_TOAST_ID
      )
      return
    }
    try {
      const path = await saveTempToolImage(
        new Uint8Array(await file.arrayBuffer())
      )
      get().setControlImage({ path })
    } catch (e) {
      notifyHostError(e, "Can't use that control image", {
        id: CONTROL_IMAGE_TOAST_ID,
      })
    }
  },

  loadControlNetModels: async () => {
    if (!isTauri()) {
      set({ controlNetModels: [] })
      return
    }
    try {
      const models = controlNetModelNames(await listModelFiles())
      const picked = get().controlModel
      set({
        controlNetModels: models,
        controlModel: models.includes(picked) ? picked : (models[0] ?? ""),
      })
    } catch (e) {
      // Keep the last list; with none yet, stop "looking" (the toast says why).
      set({ controlNetModels: get().controlNetModels ?? [] })
      notifyHostError(e, "Couldn't list the ControlNet models", {
        id: CONTROL_IMAGE_TOAST_ID,
      })
    }
  },

  openControlNetModelsFolder: async () => {
    try {
      await openModelsDir()
    } catch (e) {
      notifyHostError(e, "Couldn't open the models folder")
    }
  },
})
