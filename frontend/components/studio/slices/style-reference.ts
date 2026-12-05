import type { StateCreator } from "zustand"
import {
  STYLE_STRENGTH_DEFAULT,
  clampStyleStrength,
  type StyleImage,
  type StyleReference,
} from "@/lib/style-reference"
import { discardTempToolImage, isTauri, saveTempToolImage } from "@/lib/host"
import { imageFileProblem } from "@/lib/host/raw-image"
import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifyInfo } from "@/lib/notify"
import type { StudioStore } from "../studio-store-types"
import { pasteClipboardImage } from "./paste-image"

/** One toast for style-picture problems, so a new one replaces the last. */
const STYLE_IMAGE_TOAST_ID = "style-image"
/** Said when a style picture is added in the browser preview. */
const STYLE_DESKTOP_ONLY = "A style reference needs the desktop app."

/**
 * Style reference for the studio store: the picture whose look the next
 * Generate takes, and how strongly. Kept for this session only: an upload it
 * names is deleted at launch. Its models are rows of the ControlNet slice's
 * catalog.
 */
export type StyleReferenceSlice = {
  /** The picture whose look the next Generate takes, or null for none. */
  styleImage: StyleImage | null
  /** How strongly its look is followed (`STYLE_STRENGTH_MIN` to `_MAX`). */
  styleStrength: number
  /**
   * The way picked to run it, where the arch offers more than one (Flux.1:
   * Flux Redux or USO); null, or one the active arch doesn't run, means the
   * arch's first (`styleReferenceOf`).
   */
  styleMethod: StyleReference | null
  /**
   * Take the look of `image`, or of nothing (null). An upload it replaces is
   * deleted, unless a queued job still reads it; a gallery image never is.
   */
  setStyleImage: (image: StyleImage | null) => void
  /** Set the strength; out-of-range values are clamped. */
  setStyleStrength: (strength: number) => void
  /** Pick the way it runs (null: the arch's first). */
  setStyleMethod: (method: StyleReference | null) => void
  /**
   * Save a dropped or picked image file and take its look. Refuses (with a
   * toast) anything but a PNG, JPEG or WebP image of a sane size.
   */
  handleStyleImageFile: (file: File) => Promise<void>
  /**
   * Save the image on the clipboard (Paste, or Ctrl+V on the frame) and take
   * its look. Says so when there is none.
   */
  handleStyleImagePaste: () => Promise<void>
}

/** Zustand slice: the style reference picture, its strength and the way it runs. */
export const createStyleReferenceSlice: StateCreator<
  StudioStore,
  [],
  [],
  StyleReferenceSlice
> = (set, get) => ({
  styleImage: null,
  styleStrength: STYLE_STRENGTH_DEFAULT,
  styleMethod: null,

  setStyleImage: (image) => {
    const was = get().styleImage
    set({ styleImage: image })
    // Only an upload is ours to delete; the host also keeps one a queued job reads.
    if (was && was.sourceId === null && was.path !== image?.path) {
      discardTempToolImage(was.path).catch(() => {})
    }
  },

  setStyleStrength: (strength) =>
    set({ styleStrength: clampStyleStrength(strength) }),

  setStyleMethod: (styleMethod) => set({ styleMethod }),

  handleStyleImageFile: async (file) => {
    if (!isTauri()) {
      notifyInfo("Desktop app only", STYLE_DESKTOP_ONLY, STYLE_IMAGE_TOAST_ID)
      return
    }
    const problem = imageFileProblem(file)
    if (problem) {
      notifyError(problem, "Can't use that picture", STYLE_IMAGE_TOAST_ID)
      return
    }
    try {
      const path = await saveTempToolImage(
        new Uint8Array(await file.arrayBuffer())
      )
      get().setStyleImage({ path, sourceId: null })
    } catch (e) {
      notifyHostError(e, "Can't use that picture", { id: STYLE_IMAGE_TOAST_ID })
    }
  },

  handleStyleImagePaste: async () => {
    const path = await pasteClipboardImage({
      title: "Can't use that picture",
      id: STYLE_IMAGE_TOAST_ID,
      desktopOnly: STYLE_DESKTOP_ONLY,
    })
    if (path) get().setStyleImage({ path, sourceId: null })
  },
})
