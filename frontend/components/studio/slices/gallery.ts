import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import {
  GALLERY_PAGE_SIZE,
  copyGalleryImageToClipboard,
  deleteGalleryItems,
  exportGalleryItems,
  findReuseImages,
  listGallery,
  parseGalleryRecipe,
  rescanGalleryFolder,
  revealGalleryItem,
  saveGalleryItemAs,
  setGalleryFavorite,
  startGalleryDrag,
  upscaleGalleryImage,
  type GalleryItem,
  type MediaCategory,
  type PageCursor,
  type ReuseImages,
  type UpscaleRequest,
} from "@/lib/host"
import {
  NO_GALLERY_FILTER,
  isGalleryFiltered,
  toHostFilter,
  type GalleryView,
} from "@/lib/gallery-filter"
import {
  GALLERY_TABS,
  NO_GALLERY_PAGING,
  galleryTabFor,
  listGalleryFirstPages,
  mergeNewestFirst,
  pagingAfter,
  type GalleryPaging,
} from "@/lib/gallery-pages"
import {
  gpuLaneHolder,
  planGenerateLane,
  readGenerateLane,
} from "@/lib/generate-lane"
import { notifyHostError } from "@/lib/host-error"
import {
  applyReuseAllSettings,
  goneRecipeLoras,
  lockedSeed,
  lorasFromRecipe,
  seedLockedNote,
  upscaleFromRecipe,
} from "@/lib/blueprint-helpers"
import { goneLorasNote } from "@/lib/retired-loras"
import {
  NO_REUSE_IMAGES,
  namesReusePictures,
  planReusePictures,
} from "@/lib/reuse-pictures"
import { normalizeControlValues } from "@/lib/control-values"
import { aspectIdFromSize, syncSizeControls } from "@/lib/image-size"
import { fitControlSizeToBlueprint } from "@/components/studio/bootstrap/fit-size"
import { layoutBoxesOf } from "@/lib/layout"
import { defaultsFromBlueprintDetail } from "@/lib/blueprint-session/defaults"
import { blueprintSession } from "@/lib/blueprint-session/state"
import { notify, notifyDismiss, notifyInfo, notifySuccess } from "@/lib/notify"
import { isDeletePending, scheduleUndoableDelete } from "@/lib/undo-delete"
import { MEDIA_TABS } from "../studio-tabs"
import type { StudioStore } from "../studio-store-types"
import {
  selectCanStepStage,
  selectRailGalleryTab,
  selectStageItem,
  selectStageStep,
} from "../selectors/select-catalog"
import {
  applySet,
  computeActiveDetail,
  computeActiveSelectedId,
  computeTabBlueprints,
} from "./helpers"
import { flushPersistImageSession } from "./session-persist"

/** One toast for reuse-from-image results, so a new one replaces the last. */
const REUSE_TOAST_ID = "reuse"
/** One toast for failed older-page loads, so retries on scroll don't stack them. */
const LOAD_MORE_TOAST_ID = "gallery-load-more"
/** One toast for failed searches, so typing through an error doesn't stack them. */
const FILTER_TOAST_ID = "gallery-filter"
/** One toast for a rescan's result, so pressing it twice shows only the latest. */
const RESCAN_TOAST_ID = "gallery-rescan"
/** One toast for a "Made from" image that isn't there, so clicking again doesn't stack. */
const SOURCE_TOAST_ID = "gallery-source"

function galleryDeleteKey(id: string) {
  return `gallery:${id}`
}

/** Each bulk delete gets its own Undo toast. */
let bulkDeleteSeq = 0

/**
 * Goes up with each Reuse all settings (and each start from a gallery image),
 * so the pictures a reuse looks up land only while it is still the latest.
 */
let reuseSeq = 0

function plural(n: number, one: string) {
  return n === 1 ? `1 ${one}` : `${n} ${one}s`
}

/**
 * The image that takes `from`'s place in its tab's grid (the rail only shows one
 * category) once every id in `removed` is gone: the first one after it that stays,
 * else the nearest one before it.
 */
function neighborId(
  gallery: GalleryItem[],
  from: GalleryItem,
  removed: ReadonlySet<string> = new Set([from.id])
): string | null {
  const grid = gallery.filter(
    (x) => x.id === from.id || x.category === from.category
  )
  const at = grid.findIndex((x) => x.id === from.id)
  const stays = (x: GalleryItem) => !removed.has(x.id)
  const after = grid.slice(at + 1).find(stays)
  const before = grid.slice(0, at).findLast(stays)
  return (after ?? before)?.id ?? null
}

/** Put a row back in the newest-first order the host lists the gallery in. */
function insertByCreatedAt(
  gallery: GalleryItem[],
  item: GalleryItem
): GalleryItem[] {
  const at = gallery.findIndex((x) => x.createdAt < item.createdAt)
  return at < 0
    ? [...gallery, item]
    : [...gallery.slice(0, at), item, ...gallery.slice(at)]
}

/** What a rescan of the gallery folder says about the images it added back. */
function rescanDescription(added: number, withMetadata: number): string {
  if (withMetadata === added) {
    return added === 1
      ? "With its prompt and settings."
      : "With their prompts and settings."
  }
  const bare = added - withMetadata
  if (withMetadata === 0) {
    return added === 1
      ? "Its prompt wasn't saved in the file, so it shows without one."
      : "Their prompts weren't saved in the files, so they show without them."
  }
  return `${plural(bare, "image")} had no prompt saved in the file and ${bare === 1 ? "shows" : "show"} without one.`
}

/** Gallery list, selection, and reuse-from-result actions for the studio store. */
export type GallerySlice = {
  /**
   * The pages loaded so far of the rows `galleryFilter` keeps, every tab's together,
   * newest first; each tab's older rows come in with `loadMoreGallery`. A freshly
   * generated image is listed even when the filter would hide it, so the stage can
   * show it.
   */
  gallery: GalleryItem[]
  /** What the gallery is narrowed to: prompt search, Blueprint, dates, favourites. */
  galleryFilter: GalleryView
  /**
   * Narrow the gallery: loads the first page of every tab the host finds for `filter`
   * and swaps them in. A call made while another is loading wins; the older answer is
   * dropped. Passing the current filter loads the gallery again.
   */
  setGalleryFilter: (filter: GalleryView) => Promise<void>
  /** True after the initial host gallery list has been applied (may be empty). */
  galleryLoaded: boolean
  /** Each tab's paging: where its next host page starts, and how many rows are left. */
  galleryPaging: GalleryPaging
  selectedGalleryId: string | null
  setGallery: Dispatch<SetStateAction<GalleryItem[]>>
  setGalleryLoaded: Dispatch<SetStateAction<boolean>>
  setGalleryPaging: Dispatch<SetStateAction<GalleryPaging>>
  /**
   * Add the next host page of `category`'s rows (by default the gallery the active
   * studio tab shows). Calls made while that tab's page is loading share it. Resolves
   * false when there is nothing more or the load failed.
   */
  loadMoreGallery: (category?: MediaCategory) => Promise<boolean>
  /**
   * Load pages (the active tab's first, then the others) until row `id` is in
   * `gallery`; false when it is not in the host gallery.
   */
  loadGalleryUntil: (id: string) => Promise<boolean>
  /**
   * List the images in the gallery folder that have no gallery row again (deleted,
   * then put back from the Recycle Bin), reload the gallery and say how many came back.
   */
  handleRescanGalleryFolder: () => Promise<void>
  setSelectedGalleryId: Dispatch<SetStateAction<string | null>>
  /** Select a real gallery item and leave follow-live stage mode. */
  selectGalleryItem: (id: string | null) => void
  /**
   * Insert result and drop live preview in one update so Live never overlaps it. A
   * picture Chat made only joins the rail: the stage, its selection and its live
   * preview belong to Image mode's own jobs.
   */
  ingestGalleryItem: (item: GalleryItem) => void
  /** Patch an existing row (e.g. async thumb backfill) without touching live preview. */
  patchGalleryItem: (item: GalleryItem) => void
  /** Drop a row from the list; if it was selected, select its neighbor. */
  removeGalleryItem: (id: string) => void
  /** Hide an image now and delete it after the Undo toast (image goes to the trash). */
  handleDeleteGalleryItem: (id: string) => void
  /** Hide several images now and delete them together after one Undo toast. */
  handleDeleteGalleryItems: (ids: string[]) => void
  /**
   * Star or unstar images. Shows at once; puts the old state back if the host fails.
   * Under a favourites-only filter, unstarred rows stay listed until the filter reloads.
   */
  handleFavoriteGalleryItems: (
    ids: string[],
    favorite: boolean
  ) => Promise<void>
  /** Ask for a folder and copy the images into it at full resolution. */
  handleExportGalleryItems: (ids: string[]) => Promise<void>
  /** Ask where to save one image (name and folder) and write a full-resolution copy there. */
  handleSaveGalleryItemAs: (id: string) => Promise<void>
  /** Drag images out of the app as files; call from `dragstart` while the button is down. */
  handleDragOutGalleryItems: (ids: string[]) => Promise<void>
  /**
   * Show gallery image `id` in the file manager. Without one, the image on stage;
   * the gallery folder while Live shows.
   */
  handleRevealGalleryItem: (id?: string | null) => Promise<void>
  /**
   * Show the next (1) or previous (-1) image on stage, in gallery order with Live
   * first. Stepping past the last loaded image loads older pages.
   */
  stepStage: (delta: 1 | -1) => Promise<void>
  /**
   * Show gallery image `id` on stage (and in the viewer, when it is open): the image
   * another was upscaled or varied from. Older pages load until it is found; when it
   * was deleted, or the gallery search hides it, a toast says so.
   */
  handleShowGallerySource: (id: string) => Promise<void>
  handleCopyGalleryImage: (id: string) => Promise<void>
  /** Put a gallery image's prompt in the prompt bar, and nothing else. */
  handleReuseGalleryPrompt: (item: GalleryItem) => void
  /**
   * Reuse every setting a gallery image was made with: its Blueprint, prompt,
   * controls, LoRAs, Refine, size and layout boxes, and the pictures it was
   * made from with how it used them (the start image in Edit, Vary, inpaint or
   * outpaint mode, the control image, the style reference). A picture that is
   * gone, or a mode the Blueprint can't run, is said in the toast; an image made
   * without them clears the current ones.
   */
  handleReuseGallerySettings: (item: GalleryItem) => void
  /** Send a gallery image to Image to Prompt (a stable callback for every tile). */
  handleGalleryImageToPrompt: (item: GalleryItem) => void
  /**
   * Vary a gallery image (a stable callback for every tile): the next Generate
   * starts from it, with its prompt when it has one and the size matched to its
   * shape. The active Blueprint stays; Generate when ready.
   */
  handleVaryGalleryImage: (item: GalleryItem) => void
  /**
   * Inpaint or outpaint a gallery image: start from it as Vary does, then open
   * the mask editor over it. When it is already the start image, its mask and
   * outpaint are kept to edit on.
   */
  handleInpaintGalleryImage: (item: GalleryItem) => void
  /**
   * Edit a gallery image in one step: it becomes the start image and the prompt
   * bar switches to Edit mode, so the prompt says what to change (the prompt is
   * left as it is). With `blueprintId`, that (edit-capable) Blueprint is picked
   * first, for when the active one can't edit.
   */
  handleEditGalleryImage: (item: GalleryItem, blueprintId?: string) => void
  /** The gallery image the Upscale dialog is open for; null while it is closed. */
  upscaleTarget: GalleryItem | null
  /** Open the Upscale dialog for a gallery image (a stable callback for every tile). */
  openUpscaleDialog: (item: GalleryItem) => void
  closeUpscaleDialog: () => void
  /**
   * Close the Upscale dialog and queue an Upscale job for `item`. Like Generate, an
   * idle lane follows the job live, so the bigger image lands on stage; a busy one
   * keeps browsing.
   */
  handleUpscaleGalleryImage: (
    item: GalleryItem,
    request: UpscaleRequest
  ) => Promise<void>
}

type SliceArgs = Parameters<StateCreator<StudioStore, [], [], GallerySlice>>

/** Gallery paging and filter actions. Each store keeps its own in-flight requests. */
function createGalleryPaging(
  set: SliceArgs[0],
  get: SliceArgs[1]
): Pick<
  GallerySlice,
  "loadMoreGallery" | "loadGalleryUntil" | "setGalleryFilter"
> {
  // Each tab's page being fetched, so overlapping callers wait on one request.
  const loadingMore = new Map<MediaCategory, Promise<boolean>>()
  // Bumped by every filter change; an answer for an older one is dropped.
  let filterSeq = 0

  const fetchNextPage = async (
    category: MediaCategory,
    cursor: PageCursor
  ): Promise<boolean> => {
    const filter = get().galleryFilter
    try {
      const page = await listGallery(
        cursor,
        GALLERY_PAGE_SIZE,
        toHostFilter(filter, category)
      )
      // A fresh first page (or another filter) landed meanwhile: this one belongs
      // to the old list.
      if (
        get().galleryPaging[category].next !== cursor ||
        get().galleryFilter !== filter
      ) {
        return false
      }
      set((s) => {
        const known = new Set(s.gallery.map((x) => x.id))
        // Rows waiting out their Undo window stay hidden, as on every other path.
        const older = page.items.filter(
          (x) => !known.has(x.id) && !isDeletePending(galleryDeleteKey(x.id))
        )
        return {
          gallery:
            older.length > 0 ? mergeNewestFirst(s.gallery, older) : s.gallery,
          galleryPaging: {
            ...s.galleryPaging,
            [category]: pagingAfter(s.galleryPaging[category], page, cursor),
          },
        }
      })
      return true
    } catch (e) {
      // Keep the cursor so scrolling again retries; one toast, not one per try.
      notifyHostError(e, "Couldn't load older images", {
        id: LOAD_MORE_TOAST_ID,
      })
      return false
    }
  }

  return {
    loadMoreGallery: (category) => {
      const tab = category ?? galleryTabFor(get().studioTab) ?? "image"
      const loading = loadingMore.get(tab)
      if (loading) return loading
      const cursor = get().galleryPaging[tab].next
      if (!cursor) return Promise.resolve(false)
      const next = fetchNextPage(tab, cursor).finally(() => {
        loadingMore.delete(tab)
      })
      loadingMore.set(tab, next)
      return next
    },

    loadGalleryUntil: async (id) => {
      const first = galleryTabFor(get().studioTab) ?? "image"
      const tabs = [first, ...GALLERY_TABS.filter((t) => t !== first)]
      const listed = () => get().gallery.some((x) => x.id === id)
      for (const tab of tabs) {
        while (!listed() && get().galleryPaging[tab].next) {
          if (!(await get().loadMoreGallery(tab))) return false
        }
        if (listed()) return true
      }
      return listed()
    },

    setGalleryFilter: async (filter) => {
      const seq = ++filterSeq
      // Stop paging the old list: its cursors mean nothing under the new filter.
      set({ galleryFilter: filter, galleryPaging: NO_GALLERY_PAGING })
      try {
        const first = await listGalleryFirstPages(filter)
        if (seq !== filterSeq) return
        const items = first.items.filter(
          (x) => !isDeletePending(galleryDeleteKey(x.id))
        )
        const s = get()
        // The image on stage is filtered out: show the top match on this tab
        // instead (a live preview, if any, keeps showing over it). With no match
        // it stays selected, so clearing the filter brings it back.
        const kept = items.some((x) => x.id === s.selectedGalleryId)
        const tab = selectRailGalleryTab(s)
        const top = kept ? null : items.find((x) => x.category === tab)
        set({
          gallery: items,
          galleryPaging: first.paging,
          ...(top ? { selectedGalleryId: top.id } : {}),
        })
        if (top) flushPersistImageSession()
      } catch (e) {
        if (seq !== filterSeq) return
        notifyHostError(e, "Couldn't search the gallery", {
          id: FILTER_TOAST_ID,
        })
      }
    },
  }
}

/**
 * Start the next Generate from a gallery image (Vary, and inpaint on top): on
 * the Image tab, with its prompt when it has one and the size matched to its
 * shape. False for anything but an image. `keepPrompt` leaves the prompt alone
 * (an edit's prompt says what to change, not what the picture shows).
 */
function startFromGalleryImage(
  get: () => StudioStore,
  item: GalleryItem,
  { keepPrompt = false }: { keepPrompt?: boolean } = {}
): boolean {
  if (item.category !== "image") return false
  const state = get()
  state.navigateTab("image")
  const recipe = parseGalleryRecipe(item)
  // Its own size says its shape at once; without one, the prompt bar matches
  // it when the picture loads.
  const width = Number(recipe?.values.width)
  const height = Number(recipe?.values.height)
  const known = width > 0 && height > 0
  // A Reuse all settings still looking up its pictures must not land on this.
  reuseSeq++
  state.setStartImage({ path: item.path, sourceId: item.id, fitted: known })
  if (known) state.applySize(aspectIdFromSize(width, height), state.sideLength)
  if (recipe?.prompt && !keepPrompt) state.setPrompt(recipe.prompt)
  return true
}

/** Zustand slice: gallery list, selection, ingest, and reuse from a result. */
export const createGallerySlice: StateCreator<
  StudioStore,
  [],
  [],
  GallerySlice
> = (set, get) => ({
  gallery: [],
  galleryFilter: NO_GALLERY_FILTER,
  galleryLoaded: false,
  galleryPaging: NO_GALLERY_PAGING,
  selectedGalleryId: null,
  upscaleTarget: null,

  setGallery: (next) => set((s) => ({ gallery: applySet(s.gallery, next) })),

  setGalleryLoaded: (next) =>
    set((s) => ({ galleryLoaded: applySet(s.galleryLoaded, next) })),

  setGalleryPaging: (next) =>
    set((s) => ({ galleryPaging: applySet(s.galleryPaging, next) })),

  ...createGalleryPaging(set, get),

  setSelectedGalleryId: (next) =>
    set((s) => ({ selectedGalleryId: applySet(s.selectedGalleryId, next) })),

  selectGalleryItem: (id) => {
    set({ selectedGalleryId: id, followLive: false })
    flushPersistImageSession()
  },

  ingestGalleryItem: (item) => {
    // A late host event (e.g. thumb backfill) must not resurrect an image
    // that is waiting out its Undo window.
    if (isDeletePending(galleryDeleteKey(item.id))) return
    const fromChat = parseGalleryRecipe(item)?.chat != null
    set((s) => {
      const gallery = s.gallery.some((x) => x.id === item.id)
        ? s.gallery
        : [item, ...s.gallery]
      // Following live means following Image mode's generate, never a chat step.
      if (fromChat) return { gallery }
      return {
        gallery,
        selectedGalleryId: s.followLive ? item.id : s.selectedGalleryId,
        livePreviewSrc: null,
        pendingPreviewSrc: null,
        genStep: null,
      }
    })
    if (!fromChat && get().followLive) flushPersistImageSession()
  },

  patchGalleryItem: (item) => {
    if (isDeletePending(galleryDeleteKey(item.id))) return
    // Only a listed row: one the current filter hides must not come back this way.
    if (!get().gallery.some((x) => x.id === item.id)) return
    // Keep the listed star: only this screen changes it, and a thumbnail backfill
    // carries the row as it was read, before any star made since.
    set((s) => ({
      gallery: s.gallery.map((x) =>
        x.id === item.id ? { ...item, favorite: x.favorite } : x
      ),
    }))
  },

  removeGalleryItem: (id) => {
    const { gallery, selectedGalleryId } = get()
    const removed = gallery.find((item) => item.id === id)
    if (!removed) return
    const next = gallery.filter((item) => item.id !== id)
    if (selectedGalleryId !== id) {
      set({ gallery: next })
      return
    }
    set({ gallery: next, selectedGalleryId: neighborId(gallery, removed) })
    flushPersistImageSession()
  },

  handleDeleteGalleryItem: (id) => {
    const item = get().gallery.find((x) => x.id === id)
    if (!item) return
    const wasSelected = get().selectedGalleryId === id
    // Hide now and move selection on; the host delete waits out the Undo window.
    get().removeGalleryItem(id)
    const movedTo = get().selectedGalleryId
    scheduleUndoableDelete({
      key: galleryDeleteKey(id),
      title: "Image deleted",
      commit: () => deleteGalleryItems([id]),
      restore: () => {
        const s = get()
        if (s.gallery.some((x) => x.id === id)) return
        // Take selection back only if the user has not moved on since.
        const reselect = wasSelected && s.selectedGalleryId === movedTo
        set({
          gallery: insertByCreatedAt(s.gallery, item),
          ...(reselect ? { selectedGalleryId: id } : {}),
        })
        if (reselect) flushPersistImageSession()
      },
    })
  },

  handleDeleteGalleryItems: (ids) => {
    const removed = new Set(ids)
    const { gallery, selectedGalleryId } = get()
    const items = gallery.filter((x) => removed.has(x.id))
    if (items.length === 0) return
    if (items.length === 1) {
      get().handleDeleteGalleryItem(items[0]!.id)
      return
    }
    const selected = items.find((x) => x.id === selectedGalleryId)
    // Hide them all now; selection moves to the nearest image that stays.
    set({
      gallery: gallery.filter((x) => !removed.has(x.id)),
      ...(selected
        ? { selectedGalleryId: neighborId(gallery, selected, removed) }
        : {}),
    })
    if (selected) flushPersistImageSession()
    const movedTo = get().selectedGalleryId
    scheduleUndoableDelete({
      key: `gallery-batch:${++bulkDeleteSeq}`,
      members: items.map((x) => galleryDeleteKey(x.id)),
      title: `${plural(items.length, "image")} deleted`,
      commit: () => deleteGalleryItems(items.map((x) => x.id)),
      restore: () => {
        const s = get()
        let restored = s.gallery
        for (const item of items) {
          if (!restored.some((x) => x.id === item.id)) {
            restored = insertByCreatedAt(restored, item)
          }
        }
        // Take selection back only if the user has not moved on since.
        const reselect = selected && s.selectedGalleryId === movedTo
        set({
          gallery: restored,
          ...(reselect ? { selectedGalleryId: selected.id } : {}),
        })
        if (reselect) flushPersistImageSession()
      },
    })
  },

  handleFavoriteGalleryItems: async (ids, favorite) => {
    const wanted = new Set(ids)
    const was = new Map(
      get()
        .gallery.filter((x) => wanted.has(x.id))
        .map((x) => [x.id, x.favorite])
    )
    const mark = (to: (x: GalleryItem) => boolean) =>
      set((s) => ({
        gallery: s.gallery.map((x) =>
          wanted.has(x.id) && x.favorite !== to(x)
            ? { ...x, favorite: to(x) }
            : x
        ),
      }))
    mark(() => favorite)
    try {
      await setGalleryFavorite(ids, favorite)
    } catch (e) {
      // Put back what this call changed, unless a later toggle changed it again.
      mark((x) =>
        x.favorite === favorite ? (was.get(x.id) ?? x.favorite) : x.favorite
      )
      notifyHostError(
        e,
        favorite
          ? "Couldn't add to favourites"
          : "Couldn't remove from favourites"
      )
    }
  },

  handleExportGalleryItems: async (ids) => {
    if (ids.length === 0) return
    try {
      const result = await exportGalleryItems(ids)
      if (!result) return
      if (result.failed.length === 0) {
        notifySuccess(
          `Exported ${plural(result.exported, "image")}`,
          result.folder
        )
        return
      }
      notify({
        type: "warning",
        title: `Exported ${result.exported} of ${plural(ids.length, "image")}`,
        description: `${plural(result.failed.length, "image")} could not be copied: ${result.failed[0]}`,
      })
    } catch (e) {
      notifyHostError(e, "Export failed")
    }
  },

  handleSaveGalleryItemAs: async (id) => {
    try {
      const path = await saveGalleryItemAs(id)
      if (path) notifySuccess("Image saved", path)
    } catch (e) {
      notifyHostError(e, "Couldn't save the image")
    }
  },

  handleDragOutGalleryItems: async (ids) => {
    if (ids.length === 0) return
    try {
      await startGalleryDrag(ids)
    } catch (e) {
      notifyHostError(
        e,
        ids.length === 1
          ? "Couldn't drag the image out"
          : "Couldn't drag the images out"
      )
    }
  },

  handleRevealGalleryItem: async (asked) => {
    // Else what the stage shows, so the file just generated (still followed
    // live) is the one selected in Explorer.
    const id = asked ?? selectStageItem(get())?.id ?? null
    try {
      await revealGalleryItem(id)
    } catch (e) {
      notifyHostError(e, "Couldn't show the file")
    }
  },

  stepStage: async (delta) => {
    let step = selectStageStep(get(), delta)
    while (!step && selectCanStepStage(get(), delta)) {
      // A page may hold only other tabs' images: keep going until one lands here.
      if (!(await get().loadMoreGallery())) return
      step = selectStageStep(get(), delta)
    }
    if (!step) return
    if (step.kind === "live") get().enterFollowLive()
    else get().selectGalleryItem(step.id)
  },

  handleShowGallerySource: async (id) => {
    if (await get().loadGalleryUntil(id)) {
      get().selectGalleryItem(id)
      return
    }
    // A page that failed to load has said so already, and keeps its cursor.
    const s = get()
    if (Object.values(s.galleryPaging).some((tab) => tab.next)) return
    notifyInfo(
      "Source image not found",
      isGalleryFiltered(s.galleryFilter)
        ? "It isn't in the gallery, or the gallery search hides it. Clear the search and try again."
        : "It isn't in the gallery any more.",
      SOURCE_TOAST_ID
    )
  },

  handleRescanGalleryFolder: async () => {
    try {
      const { added, withMetadata } = await rescanGalleryFolder()
      if (added === 0) {
        notifyInfo(
          "Nothing to add",
          "Every image in the gallery folder is already in the gallery.",
          RESCAN_TOAST_ID
        )
        return
      }
      await get().setGalleryFilter(get().galleryFilter)
      notifySuccess(
        `Added ${plural(added, "image")} back to the gallery`,
        rescanDescription(added, withMetadata),
        RESCAN_TOAST_ID
      )
    } catch (e) {
      notifyHostError(e, "Couldn't rescan the gallery folder")
    }
  },

  handleCopyGalleryImage: async (id) => {
    try {
      await copyGalleryImageToClipboard(id)
      notifySuccess("Copied to clipboard")
    } catch (e) {
      notifyHostError(e, "Couldn't copy the image")
    }
  },

  handleReuseGalleryPrompt: (item) => {
    const recipe = parseGalleryRecipe(item)
    if (!recipe?.prompt) {
      notifyInfo(
        "No prompt",
        "This image has no reusable prompt.",
        REUSE_TOAST_ID
      )
      return
    }
    set({ selectedGalleryId: item.id, followLive: false })
    get().setPrompt(recipe.prompt)
    notifySuccess("Prompt loaded", "From gallery image")
  },

  handleReuseGallerySettings: (item) => {
    const recipe = parseGalleryRecipe(item)
    if (!recipe) {
      notifyInfo(
        "No settings",
        "This image has no reusable settings.",
        REUSE_TOAST_ID
      )
      return
    }

    // Only kinds with a studio tab can take settings: Video and Audio have no
    // tab (or route) until they can generate.
    const tab = MEDIA_TABS.find((t) => t.id === recipe.category)
    if (!tab) {
      notifyInfo(
        "Can't reuse these settings",
        "Only image settings can be reused for now.",
        REUSE_TOAST_ID
      )
      return
    }

    const state = get()
    if (recipe.blueprintId && !state.blueprintsLoaded) {
      notifyInfo(
        "Loading blueprints",
        "Almost ready - try again in a moment.",
        REUSE_TOAST_ID
      )
      return
    }
    // Its Blueprint is gone: its steps/CFG/LoRAs/size would land on whatever
    // Blueprint is active instead. Ask before reusing just the prompt.
    if (
      recipe.blueprintId &&
      !state.blueprints.some((bp) => bp.id === recipe.blueprintId)
    ) {
      const name = recipe.blueprintName || "Its Blueprint"
      notify({
        id: REUSE_TOAST_ID,
        type: "warning",
        title: "Blueprint not found",
        description: `${name} isn't installed, so its settings can't be reused.`,
        ...(recipe.prompt
          ? {
              action: {
                label: "Reuse prompt only",
                onClick: () => {
                  notifyDismiss(REUSE_TOAST_ID)
                  get().handleReuseGalleryPrompt(item)
                },
              },
            }
          : {}),
      })
      return
    }

    state.navigateTab(tab.id)
    set({ selectedGalleryId: item.id, followLive: false })

    if (recipe.prompt) {
      state.setPrompt(recipe.prompt)
    }
    // The layout boxes it was made with, or none: they are the Studio's, not
    // one Blueprint's, so they land now.
    state.setLayoutBoxes(layoutBoxesOf(recipe.values))

    // Reusing reproduces the image: its own size, which Blueprint switches
    // after this keep.
    const width = Number(recipe.values.width)
    const height = Number(recipe.values.height)
    if (Number.isFinite(width) && Number.isFinite(height)) {
      const synced = syncSizeControls(width, height)
      state.setAspectId(synced.aspectId)
      state.setSideLength(synced.sideLength)
      state.setSizeChosen(true)
    }

    // The route change above lands later, so `studioTab` may still be the old
    // tab: resolve the active Blueprint on the recipe's own tab.
    const tabBlueprints = computeTabBlueprints(
      state.blueprints,
      recipe.category
    )
    const activeSelectedId = computeActiveSelectedId(
      tabBlueprints,
      state.selectedId
    )
    const activeDetail = computeActiveDetail(state.detail, activeSelectedId)
    const activeArch = activeDetail?.arch ?? null

    const applyUpscale = (arch?: string | null) => {
      const up = upscaleFromRecipe(recipe, arch)
      state.setUpscaleEnabled(up.enabled)
      state.setUpscaleModelId(up.modelId)
      state.setUsduEnabled(up.usduEnabled)
      state.setUsduScale(up.usduScale)
      state.setUsduSteps(up.usduSteps)
      state.setUsduDenoise(up.usduDenoise)
    }

    if (recipe.blueprintId) {
      if (
        recipe.blueprintId === activeSelectedId &&
        activeDetail?.id === recipe.blueprintId
      ) {
        // Its own size, unless it is over what this Blueprint makes well now
        // (#468): then shrunk, with the "Size changed" notice.
        state.setControlValues(
          fitControlSizeToBlueprint(
            get(),
            activeDetail,
            normalizeControlValues(
              activeDetail.controls,
              applyReuseAllSettings(
                defaultsFromBlueprintDetail(activeDetail),
                recipe
              )
            )
          )
        )
        state.setLoraStack(lorasFromRecipe(recipe, state.loraPacks))
        applyUpscale(activeDetail.arch)
      } else {
        // Pick first: a pick drops any recipe still waiting from before.
        state.selectBlueprint(recipe.blueprintId)
        blueprintSession.pendingRecipe = recipe
      }
    } else {
      const next = normalizeControlValues(
        activeDetail?.controls ?? [],
        applyReuseAllSettings(get().controlValues, recipe)
      )
      state.setControlValues(
        activeDetail
          ? fitControlSizeToBlueprint(get(), activeDetail, next)
          : next
      )
      state.setLoraStack(lorasFromRecipe(recipe, state.loraPacks))
      applyUpscale(activeArch)
    }

    const from = recipe.blueprintName
      ? `From ${recipe.blueprintName}.`
      : "From gallery image."
    const seed = lockedSeed(recipe.values.seed)
    // A LoRA the image used that the library no longer lists (an update retired it, or
    // the user deleted it) is left out of the stack: say so, never drop it silently.
    const gone = goneLorasNote(goneRecipeLoras(recipe, state.loraPacks))
    const lines = [from, seed === null ? "" : seedLockedNote(seed), gone]
    const say = (notes: string[]) => {
      const description = [...lines, ...notes].filter(Boolean).join(" ")
      if (notes.length > 0) {
        notifyInfo("Settings loaded", description, REUSE_TOAST_ID)
      } else {
        notifySuccess("Settings loaded", description, REUSE_TOAST_ID)
      }
    }

    // The pictures it was made from, and how it used them. The Blueprint it
    // lands on says which modes can run; its row is enough before its detail.
    const targetId = recipe.blueprintId || activeSelectedId
    const target =
      (activeDetail?.id === targetId ? activeDetail : null) ??
      state.blueprints.find((bp) => bp.id === targetId) ??
      activeDetail
    const reuse = ++reuseSeq
    const restore = (found: ReuseImages): string[] => {
      const plan = planReusePictures({
        values: recipe.values,
        found,
        target,
        fitted: width > 0 && height > 0,
      })
      const s = get()
      s.setStartImage(plan.startImage)
      s.setEditMode(plan.editMode)
      if (plan.varyStrength !== null) s.setVaryStrength(plan.varyStrength)
      s.setControlImage(plan.controlImage)
      if (plan.control) {
        s.setControlType(plan.control.controlType)
        s.setControlStrength(plan.control.strength)
        s.setControlPreprocess(plan.control.preprocess)
      }
      s.setStyleImage(plan.styleImage)
      if (plan.style) {
        s.setStyleStrength(plan.style.strength)
        s.setStyleMethod(plan.style.method)
      }
      return plan.notes
    }

    say([])
    // Made from noise alone: clear any start image, mode, control image and
    // style reference now, so it is reproduced whole.
    if (!namesReusePictures(recipe.values)) {
      restore(NO_REUSE_IMAGES)
      return
    }
    findReuseImages(item.id).then(
      (found) => {
        // A later reuse wins.
        if (reuse !== reuseSeq) return
        const notes = restore(found)
        if (notes.length > 0) say(notes)
      },
      (e: unknown) => {
        if (reuse !== reuseSeq) return
        // Never leave the last image's pictures under this image's mode.
        restore(NO_REUSE_IMAGES)
        notifyHostError(e, "Couldn't find the pictures it was made from", {
          id: REUSE_TOAST_ID,
        })
      }
    )
  },

  handleGalleryImageToPrompt: (item) => {
    get().openImageToPrompt({ imagePath: item.path })
  },

  handleVaryGalleryImage: (item) => {
    if (!startFromGalleryImage(get, item)) return
    // Vary was asked for: Edit is picked in the prompt bar.
    get().setEditMode(false)
    notifySuccess(
      "Varying this image",
      "Set how much to change in the prompt bar, then Generate.",
      REUSE_TOAST_ID
    )
  },

  handleInpaintGalleryImage: (item) => {
    const current = get().startImage
    if (
      item.category === "image" &&
      current?.sourceId === item.id &&
      current.path === item.path
    ) {
      // Already the start image: keep its mask, outpaint and size to edit on.
      get().navigateTab("image")
    } else if (!startFromGalleryImage(get, item)) return
    // An edit takes no mask.
    get().setEditMode(false)
    get().setInpaintEditorOpen(true)
  },

  handleEditGalleryImage: (item, blueprintId) => {
    if (item.category !== "image") return
    // Pick first, on the Image tab: the Blueprint's detail (and with it Edit
    // mode) loads in the background, and the start image and mode stay.
    if (blueprintId && blueprintId !== get().selectedId) {
      get().navigateTab("image")
      get().selectBlueprint(blueprintId)
    }
    if (!startFromGalleryImage(get, item, { keepPrompt: true })) return
    get().setEditMode(true)
    notifySuccess(
      "Editing this image",
      "Say what to change in the prompt, then Generate.",
      REUSE_TOAST_ID
    )
  },

  openUpscaleDialog: (item) => set({ upscaleTarget: item }),

  closeUpscaleDialog: () => set({ upscaleTarget: null }),

  handleUpscaleGalleryImage: async (item, request) => {
    set({ upscaleTarget: null })
    const queue = get().jobQueue
    const lane = planGenerateLane({
      generating: readGenerateLane(queue).state !== "idle",
      laneHeld: gpuLaneHolder(queue) !== undefined,
    })
    try {
      const job = await upscaleGalleryImage(item.id, request)
      if (lane.followLive) set({ followLive: true, stageView: "single" })
      // Only a fresh lane drops the stage preview; one queued behind keeps it.
      if (lane.action === "start-lane") get().clearLivePreview()
      get().acknowledgeQueuedJob(job.id)
    } catch (e) {
      notifyHostError(e, "Couldn't upscale the image")
    }
  },
})
