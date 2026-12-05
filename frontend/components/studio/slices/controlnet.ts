import type { StateCreator } from "zustand"
import {
  CONTROLNET_MODELS_DIR,
  CONTROLNET_STRENGTH_DEFAULT,
  CONTROL_TYPE_DEFAULT,
  clampControlStrength,
  controlNetFamily,
  controlNetModelNames,
  controlNetModelsDir,
  type ControlImage,
  type ControlType,
} from "@/lib/controlnet"
import type { RecipeArch } from "@/lib/arch"
import { selectActiveArch } from "../selectors/select-catalog"
import {
  addPendingUpscaleId as addPendingId,
  dropPendingUpscaleId as dropPendingId,
  notifyUninstallSummary,
  startCatalogInstall,
} from "@/lib/catalog-install"
import {
  discardTempToolImage,
  ensureDownload,
  installComfyui,
  isTauri,
  listControlModels,
  listCustomNodes,
  listModelFiles,
  openModelsDir,
  saveTempToolImage,
  uninstallCatalogRow,
  type ControlModelInfo,
  type CustomNodeInfo,
  type GalleryItem,
} from "@/lib/host"
import { imageFileProblem } from "@/lib/host/raw-image"
import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifyInfo, notifySuccess } from "@/lib/notify"
import type { StudioStore } from "../studio-store-types"
import { pasteClipboardImage } from "./paste-image"

/** One toast for control-image problems, so a new one replaces the last. */
const CONTROL_IMAGE_TOAST_ID = "control-image"
/** Said when a control image is added in the browser preview. */
const CONTROL_DESKTOP_ONLY = "ControlNet needs the desktop app."

const catalogHost = {
  ensureDownload,
  installRuntime: installComfyui,
}

/**
 * ControlNet for the studio store: the control image that steers the next
 * Generate, what it shows, the ControlNet model and its strength, the catalog
 * of ControlNet and style reference models to install with one click, and the
 * custom nodes those install on first use. Kept for this session only: an
 * upload it names is deleted at launch.
 */
export type ControlNetSlice = {
  /** The image the next Generate is steered by, or null for none. */
  controlImage: ControlImage | null
  /** What the control image shows (edges are traced from any picture). */
  controlType: ControlType
  /**
   * The control image is a photo: make its depth map, pose or line art first
   * (the preprocessors install on first use). Only depth, pose and line art.
   */
  controlPreprocess: boolean
  /**
   * The ControlNet model file the user picked by hand (in the active arch's
   * ControlNet models folder: `controlnet`, or `model_patches` for Z-Image);
   * empty when they didn't. What a Generate uses is `selectControlModel`: this
   * while it fits the Blueprint's family, else the family's default.
   */
  controlModelPick: string
  /**
   * The ControlNet family of the Blueprint `controlModelPick` was made on: the
   * user's own file (one the catalog doesn't know) is used on that family only.
   */
  controlModelPickFamily: RecipeArch | null
  /** How strongly the control image steers (`CONTROLNET_STRENGTH_MIN` to `_MAX`). */
  controlStrength: number
  /**
   * The ControlNet model files installed in `controlNetModelsDir`, from the last
   * listing; null until the first one lands.
   */
  controlNetModels: string[] | null
  /**
   * The models folder `controlNetModels` was listed from (the active arch's,
   * `controlNetModelsDir`); null until the first listing lands. A Blueprint
   * whose arch reads another folder lists again.
   */
  controlNetModelsDir: string | null
  /**
   * The ControlNet and style reference models the app installs with one click,
   * from the last listing; null until the first one lands.
   */
  controlModelsCatalog: ControlModelInfo[] | null
  /** Catalog ids clicked for install before the download queue shows them. */
  pendingControlModelIds: string[]
  /**
   * The custom nodes ControlNet and style reference install on first use (the
   * preprocessors, IP-Adapter) and whether each is on disk; null until listed.
   */
  customNodes: CustomNodeInfo[] | null
  /**
   * Steer with `image`, or with nothing (null). An upload it replaces is
   * deleted, unless a queued job still reads it; a gallery image never is.
   */
  setControlImage: (image: ControlImage | null) => void
  setControlType: (type: ControlType) => void
  setControlPreprocess: (preprocess: boolean) => void
  /** Pick ControlNet model file `model` by hand, for the active Blueprint's family. */
  setControlModel: (model: string) => void
  /** Set the strength; out-of-range values are clamped. */
  setControlStrength: (strength: number) => void
  /**
   * Save a dropped or picked image file and steer with it. Refuses (with a
   * toast) anything but a PNG, JPEG or WebP image of a sane size.
   */
  handleControlImageFile: (file: File) => Promise<void>
  /**
   * Save the image on the clipboard (Paste, or Ctrl+V on the frame) and steer
   * with it. Says so when there is none.
   */
  handleControlImagePaste: () => Promise<void>
  /**
   * Steer the next Generate with a gallery image (a stable callback for every
   * tile and the viewer): on the Image tab, with the ControlNet panel open.
   */
  handleUseAsControlImage: (item: GalleryItem) => void
  /**
   * List the ControlNet models installed in the active arch's ControlNet
   * folder (the shared `controlnet` one when no Blueprint takes one). Nothing
   * is picked here: with no hand pick that fits, `selectControlModel` uses the
   * family's catalog default.
   */
  loadControlNetModels: () => Promise<void>
  /** List the catalog's ControlNet and style reference models again. */
  loadControlModels: () => Promise<void>
  /**
   * Install catalog row `id`: the Hugging Face token and gated-terms dialogs
   * come first when its files need them (a row with `acceptance`), and a
   * confirm there resumes it. The lists reload when its job ends; a failure
   * shows a toast.
   */
  beginControlModelInstall: (id: string) => Promise<void>
  /**
   * Queue the download of catalog row `id` without the token and terms gates
   * (they already passed). A failure shows a toast.
   */
  startControlModelInstall: (id: string) => Promise<void>
  /**
   * Catalog row `id` changed on disk (its download job ended, however it ended,
   * or Storage uninstalled it): it is no longer pending, and both lists load again.
   */
  refreshControlModels: (id: string) => Promise<void>
  /** Uninstall catalog row `id`, say what happened, and list both again. */
  beginControlModelUninstall: (id: string) => Promise<void>
  /** List the custom nodes again; a failure keeps the last list (with a toast). */
  loadCustomNodes: () => Promise<void>
  /** Queue the install of custom node `id` (a Retry from Downloads); a failure shows a toast. */
  beginCustomNodeInstall: (id: string) => Promise<void>
  /**
   * Uninstall custom node `id` and say what happened (refused while a queued
   * job runs it). The list reloads on `custom-nodes://updated`, and here too.
   */
  beginCustomNodeUninstall: (id: string) => Promise<void>
  /** Open the shared models folder, where ControlNet files go in `controlnet`. */
  openControlNetModelsFolder: () => Promise<void>
}

/** Zustand slice: the ControlNet control image, type, model and strength, and the model catalog. */
export const createControlNetSlice: StateCreator<
  StudioStore,
  [],
  [],
  ControlNetSlice
> = (set, get) => ({
  controlImage: null,
  controlType: CONTROL_TYPE_DEFAULT,
  controlPreprocess: false,
  controlModelPick: "",
  controlModelPickFamily: null,
  controlStrength: CONTROLNET_STRENGTH_DEFAULT,
  controlNetModels: null,
  controlNetModelsDir: null,
  controlModelsCatalog: null,
  pendingControlModelIds: [],
  customNodes: null,

  setControlImage: (image) => {
    const was = get().controlImage
    set({ controlImage: image })
    // Only an upload is ours to delete; the host also keeps one a queued job reads.
    if (was && !was.sourceId && was.path !== image?.path) {
      void discardTempToolImage(was.path).catch(() => {})
    }
  },

  setControlType: (controlType) => set({ controlType }),

  setControlPreprocess: (controlPreprocess) => set({ controlPreprocess }),

  setControlModel: (controlModelPick) =>
    set({
      controlModelPick,
      controlModelPickFamily: controlNetFamily(selectActiveArch(get())),
    }),

  setControlStrength: (strength) =>
    set({ controlStrength: clampControlStrength(strength) }),

  handleControlImageFile: async (file) => {
    if (!isTauri()) {
      notifyInfo(
        "Desktop app only",
        CONTROL_DESKTOP_ONLY,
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
      get().setControlImage({ path, sourceId: null })
    } catch (e) {
      notifyHostError(e, "Can't use that control image", {
        id: CONTROL_IMAGE_TOAST_ID,
      })
    }
  },

  handleControlImagePaste: async () => {
    const path = await pasteClipboardImage({
      title: "Can't use that control image",
      id: CONTROL_IMAGE_TOAST_ID,
      desktopOnly: CONTROL_DESKTOP_ONLY,
    })
    if (path) get().setControlImage({ path, sourceId: null })
  },

  handleUseAsControlImage: (item) => {
    if (item.category !== "image") return
    const state = get()
    state.navigateTab("image")
    state.setControlImage({ path: item.path, sourceId: item.id })
    // The ControlNet panel (what it shows, the model) is in the Advanced rail.
    state.setAdvancedOpen(true)
    notifySuccess(
      "Steering with this image",
      "Pick what it shows and the model in Advanced > ControlNet, then Generate.",
      CONTROL_IMAGE_TOAST_ID
    )
  },

  loadControlNetModels: async () => {
    const dir =
      controlNetModelsDir(selectActiveArch(get())) ?? CONTROLNET_MODELS_DIR
    if (!isTauri()) {
      set({ controlNetModels: [], controlNetModelsDir: dir })
      return
    }
    try {
      const models = controlNetModelNames(await listModelFiles(), dir)
      set({ controlNetModels: models, controlNetModelsDir: dir })
    } catch (e) {
      // Keep the last list of this folder; with none yet (or only another
      // folder's), stop "looking" (the toast says why). The Advanced rail
      // looks again only when the folder differs, so name it.
      const was = get()
      set({
        controlNetModels:
          was.controlNetModelsDir === dir ? (was.controlNetModels ?? []) : [],
        controlNetModelsDir: dir,
      })
      notifyHostError(e, "Couldn't list the ControlNet models", {
        id: CONTROL_IMAGE_TOAST_ID,
      })
    }
  },

  loadControlModels: async () => {
    if (!isTauri()) {
      set({ controlModelsCatalog: [] })
      return
    }
    try {
      set({ controlModelsCatalog: await listControlModels() })
    } catch (e) {
      set({ controlModelsCatalog: get().controlModelsCatalog ?? [] })
      notifyHostError(e, "Couldn't list the ControlNet downloads", {
        id: CONTROL_IMAGE_TOAST_ID,
      })
    }
  },

  beginControlModelInstall: async (id) => {
    // Busy while the gates check: the Hugging Face access check can take a moment.
    set((s) => ({
      pendingControlModelIds: addPendingId(s.pendingControlModelIds, id),
    }))
    const go = await get().checkInstallGates({ kind: "control-model", id })
    if (!go) {
      // A dialog opened (its confirm resumes the install) or the check failed.
      set((s) => ({
        pendingControlModelIds: dropPendingId(s.pendingControlModelIds, id),
      }))
      return
    }
    await get().startControlModelInstall(id)
  },

  startControlModelInstall: async (id) => {
    set((s) => ({
      pendingControlModelIds: addPendingId(s.pendingControlModelIds, id),
    }))
    try {
      const result = await startCatalogInstall(
        { kind: "control-model", id },
        catalogHost
      )
      // Already installed: no job will clear it, so list again now.
      if (result.status === "ready" || !result.jobId) {
        set((s) => ({
          pendingControlModelIds: dropPendingId(s.pendingControlModelIds, id),
        }))
        await get().loadControlModels()
      }
    } catch (e) {
      set((s) => ({
        pendingControlModelIds: dropPendingId(s.pendingControlModelIds, id),
      }))
      notifyHostError(e, "ControlNet model install failed")
    }
  },

  refreshControlModels: async (id) => {
    set((s) => ({
      pendingControlModelIds: dropPendingId(s.pendingControlModelIds, id),
    }))
    // Each load shows its own failure.
    await Promise.all([get().loadControlModels(), get().loadControlNetModels()])
  },

  beginControlModelUninstall: async (id) => {
    const name =
      get().controlModelsCatalog?.find((m) => m.id === id)?.name ?? id
    try {
      const summary = await uninstallCatalogRow({ kind: "control-model", id })
      notifyUninstallSummary(name, summary)
    } catch (e) {
      notifyHostError(e, `Couldn't uninstall ${name}`)
    }
    // Whatever went, both lists say so now. Each load shows its own failure.
    await Promise.all([get().loadControlModels(), get().loadControlNetModels()])
  },

  loadCustomNodes: async () => {
    if (!isTauri()) {
      set({ customNodes: [] })
      return
    }
    try {
      set({ customNodes: await listCustomNodes() })
    } catch (e) {
      set({ customNodes: get().customNodes ?? [] })
      notifyHostError(e, "Couldn't check the ControlNet add-ons", {
        id: CONTROL_IMAGE_TOAST_ID,
      })
    }
  },

  beginCustomNodeInstall: async (id) => {
    try {
      await startCatalogInstall({ kind: "custom-node", id }, catalogHost)
    } catch (e) {
      const name = get().customNodes?.find((n) => n.id === id)?.name ?? id
      notifyHostError(e, `Couldn't install ${name}`)
    }
  },

  beginCustomNodeUninstall: async (id) => {
    const name = get().customNodes?.find((n) => n.id === id)?.name ?? id
    try {
      const summary = await uninstallCatalogRow({ kind: "custom-node", id })
      notifyUninstallSummary(name, summary)
    } catch (e) {
      notifyHostError(e, `Couldn't uninstall ${name}`)
    }
    // Whatever went, the panels say so now. The load shows its own failure.
    await get().loadCustomNodes()
  },

  openControlNetModelsFolder: async () => {
    try {
      await openModelsDir()
    } catch (e) {
      notifyHostError(e, "Couldn't open the models folder")
    }
  },
})
