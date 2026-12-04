import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { withErrorText } from "@/test/mocks/host-error"
import type { HostFns } from "@/test/mocks/host"
import { blueprintSession } from "@/lib/blueprint-session/state"
import { studioRefs } from "../studio-refs"

const host = vi.hoisted(() => ({
  parseGalleryRecipe: vi.fn<HostFns["parseGalleryRecipe"]>(() => null),
  deleteGalleryItems: vi.fn(async () => {}),
  setGalleryFavorite: vi.fn(async () => {}),
  exportGalleryItems: vi.fn<HostFns["exportGalleryItems"]>(async () => null),
  saveGalleryItemAs: vi.fn<HostFns["saveGalleryItemAs"]>(async () => null),
  startGalleryDrag: vi.fn<HostFns["startGalleryDrag"]>(async () => {}),
  revealGalleryItem: vi.fn(async () => ""),
  copyGalleryImageToClipboard: vi.fn(async () => {}),
  listGallery: vi.fn<HostFns["listGallery"]>(async () => ({
    items: [],
    next: null,
  })),
  upscaleGalleryImage: vi.fn<HostFns["upscaleGalleryImage"]>(async () =>
    makeJob({ id: "up1", kind: "upscale" })
  ),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("./session-persist", () => ({
  flushPersistImageSession: vi.fn(),
  schedulePersistImageSession: vi.fn(),
}))

const toastManager = vi.hoisted(() => ({ add: vi.fn(), close: vi.fn() }))
vi.mock("@/components/ui/toast", () => ({ toastManager }))

import { notify, notifyInfo, notifySuccess } from "@/lib/notify"
import { UNDO_DELETE_MS, isDeletePending } from "@/lib/undo-delete"
import { notifyHostError } from "@/lib/host-error"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeGalleryRecipe, makeJob } from "@/test/fixtures"

const item = (id: string, createdAt = 0) =>
  ({
    id,
    path: `${id}.png`,
    jobId: null,
    thumbnailPath: null,
    metadataJson: "{}",
    createdAt,
    favorite: false,
  }) as never

/** Click Undo on the most recent toast. */
function clickUndo() {
  toastManager.add.mock.calls.at(-1)![0].actionProps.onClick()
}

const ids = (store: ReturnType<typeof createTestStudioStore>) =>
  store.getState().gallery.map((g) => g.id)

beforeEach(() => {
  vi.clearAllMocks()
  blueprintSession.pendingRecipe = null
  studioRefs.livePreviewSrc = "x"
  studioRefs.pendingPreviewSrc = "y"
})

describe("gallery delete with undo", () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  // Newest first, like the host lists them.
  const three = () => [item("a", 3), item("b", 2), item("c", 1)]

  it("hides at once, selects the next image, and commits after the Undo window", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: three(), selectedGalleryId: "b" })

    store.getState().handleDeleteGalleryItem("b")
    expect(ids(store)).toEqual(["a", "c"])
    expect(store.getState().selectedGalleryId).toBe("c")
    expect(toastManager.add).toHaveBeenCalledWith(
      expect.objectContaining({ title: "Image deleted" })
    )
    expect(host.deleteGalleryItems).not.toHaveBeenCalled()

    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    expect(host.deleteGalleryItems).toHaveBeenCalledWith(["b"])
    expect(ids(store)).toEqual(["a", "c"])
  })

  it("selects the previous image when the last one is deleted", () => {
    const store = createTestStudioStore()
    store.setState({ gallery: three(), selectedGalleryId: "c" })
    store.getState().handleDeleteGalleryItem("c")
    expect(store.getState().selectedGalleryId).toBe("b")

    store.setState({ gallery: [item("solo")], selectedGalleryId: "solo" })
    store.getState().handleDeleteGalleryItem("solo")
    expect(store.getState().selectedGalleryId).toBeNull()
  })

  it("picks the next image from the same tab, skipping other categories", () => {
    const store = createTestStudioStore()
    const video = { ...(item("v", 2) as object), path: "clip-video.mp4" }
    store.setState({
      gallery: [item("a", 3), video as never, item("c", 1)],
      selectedGalleryId: "a",
    })
    store.getState().handleDeleteGalleryItem("a")
    expect(store.getState().selectedGalleryId).toBe("c")
  })

  it("Undo puts the image back in place, reselects it, and never deletes", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: three(), selectedGalleryId: "b" })

    store.getState().handleDeleteGalleryItem("b")
    // A late host event for the hidden image must not bring it back early.
    store.getState().patchGalleryItem(item("b", 2))
    store.getState().ingestGalleryItem(item("b", 2))
    expect(ids(store)).toEqual(["a", "c"])

    clickUndo()
    expect(ids(store)).toEqual(["a", "b", "c"])
    expect(store.getState().selectedGalleryId).toBe("b")
    expect(isDeletePending("gallery:b")).toBe(false)

    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS * 2)
    expect(host.deleteGalleryItems).not.toHaveBeenCalled()
  })

  it("Undo keeps a selection the user made in the meantime", () => {
    const store = createTestStudioStore()
    store.setState({ gallery: three(), selectedGalleryId: "b" })
    store.getState().handleDeleteGalleryItem("b")
    store.getState().selectGalleryItem("a")
    clickUndo()
    expect(ids(store)).toEqual(["a", "b", "c"])
    expect(store.getState().selectedGalleryId).toBe("a")
  })

  it("a failed delete restores the image and shows an error toast", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: three(), selectedGalleryId: "a" })
    host.deleteGalleryItems.mockRejectedValueOnce(new Error("locked"))

    store.getState().handleDeleteGalleryItem("a")
    expect(store.getState().selectedGalleryId).toBe("b")
    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)

    expect(ids(store)).toEqual(["a", "b", "c"])
    expect(store.getState().selectedGalleryId).toBe("a")
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("locked"),
      "Delete failed"
    )
  })

  it("ignores unknown ids", () => {
    const store = createTestStudioStore()
    store.setState({ gallery: three() })
    store.getState().handleDeleteGalleryItem("nope")
    expect(ids(store)).toEqual(["a", "b", "c"])
    expect(toastManager.add).not.toHaveBeenCalled()
  })

  it("removeGalleryItem (host delete event) moves selection to the neighbor", () => {
    const store = createTestStudioStore()
    store.setState({ gallery: three(), selectedGalleryId: "a" })
    store.getState().removeGalleryItem("c")
    expect(store.getState().selectedGalleryId).toBe("a")
    store.getState().removeGalleryItem("a")
    expect(ids(store)).toEqual(["b"])
    expect(store.getState().selectedGalleryId).toBe("b")
    store.getState().removeGalleryItem("missing")
    expect(ids(store)).toEqual(["b"])
  })
})

describe("createGallerySlice", () => {
  it("ingest/patch/delete/reveal/copy/reuse cover branches", async () => {
    const store = createTestStudioStore()
    const s = store.getState()

    s.setGallery([item("g1")])
    s.setGalleryLoaded(true)
    s.setSelectedGalleryId("g1")
    s.selectGalleryItem("g1")
    expect(store.getState().followLive).toBe(false)

    store.setState({ followLive: true, gallery: [] })
    s.ingestGalleryItem(item("g2"))
    expect(store.getState().selectedGalleryId).toBe("g2")
    s.ingestGalleryItem(item("g2"))
    store.setState({ followLive: false })
    s.ingestGalleryItem(item("g3"))

    s.patchGalleryItem(item("g2"))
    s.patchGalleryItem(item("g4"))

    store.setState({ followLive: true, selectedGalleryId: "g5" })
    await s.handleRevealGalleryItem()
    expect(host.revealGalleryItem).toHaveBeenCalledWith(null)
    store.setState({ followLive: false, selectedGalleryId: "g5" })
    host.revealGalleryItem.mockRejectedValueOnce(new Error("reveal"))
    await s.handleRevealGalleryItem()
    host.revealGalleryItem.mockRejectedValueOnce("r")
    await s.handleRevealGalleryItem()
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("r"),
      "Couldn't show the file"
    )

    await s.handleCopyGalleryImage("g5")
    host.copyGalleryImageToClipboard.mockRejectedValueOnce(new Error("c"))
    await s.handleCopyGalleryImage("g5")
    host.copyGalleryImageToClipboard.mockRejectedValueOnce("plain-copy")
    await s.handleCopyGalleryImage("g5")

    s.handleReuseGalleryPrompt(item("g5"))
    expect(notifyInfo).toHaveBeenCalled()
    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({ prompt: "hello" })
    )
    s.handleReuseGalleryPrompt(item("g5"))
    expect(store.getState().prompt).toBe("hello")

    s.handleReuseGallerySettings(item("g5"))
    expect(notifyInfo).toHaveBeenCalled()

    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        category: "image",
        blueprintId: "bp1",
        blueprintName: "BP",
        values: { width: 512, height: 512, seed: 1 },
      })
    )
    store.setState({
      blueprintsLoaded: true,
      blueprints: [
        {
          id: "bp1",
          category: "image",
          modelsReady: 1,
          modelCount: 1,
        } as never,
      ],
      selectedId: "bp1",
      detail: {
        id: "bp1",
        arch: "flux",
        controls: [{ id: "seed" }],
      } as never,
      loraPacks: [],
    })
    store.getState().handleReuseGallerySettings(item("g5"))
    expect(notifySuccess).toHaveBeenCalled()

    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        prompt: "p",
        category: "image",
        values: { width: 512, height: 512 },
      })
    )
    store.setState({
      detail: {
        id: "bp1",
        controls: [],
      } as never,
    })
    store.getState().handleReuseGallerySettings(item("g5"))

    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        prompt: "p",
        category: "image",
        blueprintId: "bp1",
        blueprintName: "BP",
        values: { width: 512, height: 512, seed: 1 },
      })
    )
    store.setState({
      blueprintsLoaded: true,
      blueprints: [
        {
          id: "bp1",
          category: "image",
          modelsReady: 1,
          modelCount: 1,
        } as never,
      ],
      selectedId: "bp1",
      detail: {
        id: "bp1",
        arch: "flux",
        controls: [{ id: "seed", default: 0 }],
      } as never,
      loraPacks: [],
    })
    store.getState().handleReuseGallerySettings(item("g5"))
    expect(notifySuccess).toHaveBeenCalled()

    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        category: "image",
        blueprintId: "other",
        values: {},
      })
    )
    store.setState((st) => ({
      blueprints: [
        ...st.blueprints,
        { id: "other", category: "image", modelsReady: 1, modelCount: 1 },
      ] as never,
    }))
    store.getState().handleReuseGallerySettings(item("g5"))
    expect(blueprintSession.pendingRecipe).toMatchObject({
      blueprintId: "other",
    })
    expect(store.getState().selectedId).toBe("other")

    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        category: "image",
        values: { width: "x", height: "y" },
      })
    )
    store.getState().handleReuseGallerySettings(item("g5"))
  })
})

describe("reuse all settings", () => {
  const bp = (id: string, category = "image") =>
    ({ id, name: id, category, modelsReady: 1, modelCount: 1 }) as never

  it("asks before reusing an image whose Blueprint is gone, and offers the prompt only", () => {
    const store = createTestStudioStore()
    store.setState({
      blueprints: [bp("bp1")],
      selectedId: "bp1",
      controlValues: { steps: 8 },
    })
    blueprintSession.preferredBlueprintId = "bp1"
    host.parseGalleryRecipe.mockReturnValue(
      makeGalleryRecipe({
        blueprintId: "deleted",
        blueprintName: "Deleted Pack",
        prompt: "a fox",
        values: { steps: 40, cfg: 9, width: 768, height: 768 },
      })
    )

    // Catalog not read yet: can't tell whether it exists, so wait.
    store.getState().handleReuseGallerySettings(item("g1"))
    expect(notifyInfo).toHaveBeenCalledWith(
      "Loading blueprints",
      expect.any(String),
      "reuse"
    )
    expect(notify).not.toHaveBeenCalled()

    store.setState({ blueprintsLoaded: true })
    store.getState().handleReuseGallerySettings(item("g1"))

    // Nothing lands on the active Blueprint, and the missing id is not picked.
    expect(store.getState()).toMatchObject({
      selectedId: "bp1",
      controlValues: { steps: 8 },
      prompt: "",
    })
    expect(blueprintSession.pendingRecipe).toBeNull()
    expect(blueprintSession.preferredBlueprintId).toBe("bp1")
    expect(notifySuccess).not.toHaveBeenCalled()
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({
        type: "warning",
        title: "Blueprint not found",
        action: expect.objectContaining({ label: "Reuse prompt only" }),
      })
    )

    vi.mocked(notify).mock.calls[0]![0].action!.onClick()
    expect(store.getState().prompt).toBe("a fox")
    expect(store.getState().controlValues).toEqual({ steps: 8 })
    host.parseGalleryRecipe.mockReset()
    host.parseGalleryRecipe.mockReturnValue(null)
  })

  it("resolves the Blueprint on the recipe's tab, not the tab still showing", () => {
    const store = createTestStudioStore()
    store.setState({
      // The route change to /video has not landed yet.
      studioTab: "image",
      blueprintsLoaded: true,
      blueprints: [bp("img1"), bp("vid1", "video")],
      selectedId: "vid1",
      detail: {
        id: "vid1",
        arch: "flux",
        controls: [{ id: "seed" }, { id: "steps", default: 20 }],
      } as never,
    })
    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        category: "video",
        blueprintId: "vid1",
        blueprintName: "Vid",
        values: { seed: 1234 },
      })
    )

    store.getState().handleReuseGallerySettings(item("g1"))

    // Applied straight onto the loaded video Blueprint; no re-pick.
    expect(store.getState().controlValues).toEqual({ seed: 1234, steps: 20 })
    expect(store.getState().detailReloadToken).toBe(0)
    expect(blueprintSession.pendingRecipe).toBeNull()
    expect(notifySuccess).toHaveBeenCalledWith(
      "Settings loaded",
      expect.stringContaining("Seed 1234 is now locked"),
      "reuse"
    )
  })
})

describe("gallery paging", () => {
  const cursor = (seq: number) => ({ at: seq, seq })
  type Page = Awaited<ReturnType<HostFns["listGallery"]>>

  it("appends the next page, skipping rows it already has, then stops", async () => {
    const store = createTestStudioStore()
    store.setState({
      gallery: [item("n1", 3), item("n2", 2)],
      galleryNext: cursor(2),
    })
    host.listGallery.mockResolvedValueOnce({
      items: [item("n2", 2), item("n3", 1)],
      next: null,
    })

    await expect(store.getState().loadMoreGallery()).resolves.toBe(true)
    expect(host.listGallery).toHaveBeenCalledWith(cursor(2), 200, null)
    expect(ids(store)).toEqual(["n1", "n2", "n3"])
    expect(store.getState().galleryNext).toBeNull()

    // Nothing left: no host call.
    await expect(store.getState().loadMoreGallery()).resolves.toBe(false)
    expect(host.listGallery).toHaveBeenCalledTimes(1)
  })

  it("shares one request between overlapping calls", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("n1", 2)], galleryNext: cursor(1) })
    let resolve!: (page: Page) => void
    host.listGallery.mockReturnValueOnce(new Promise((r) => (resolve = r)))

    const first = store.getState().loadMoreGallery()
    const second = store.getState().loadMoreGallery()
    expect(second).toBe(first)
    resolve({ items: [item("n2", 1)], next: null })
    await first
    expect(host.listGallery).toHaveBeenCalledTimes(1)
    expect(ids(store)).toEqual(["n1", "n2"])
  })

  it("keeps the cursor and shows one toast when a page fails", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("n1")], galleryNext: cursor(1) })
    host.listGallery.mockRejectedValueOnce(new Error("disk"))

    await expect(store.getState().loadMoreGallery()).resolves.toBe(false)
    expect(store.getState().galleryNext).toEqual(cursor(1))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("disk"),
      "Couldn't load older images",
      { id: "gallery-load-more" }
    )
  })

  it("drops a page that belongs to a list replaced while it loaded", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("n1")], galleryNext: cursor(1) })
    let resolve!: (page: Page) => void
    host.listGallery.mockReturnValueOnce(new Promise((r) => (resolve = r)))

    const loading = store.getState().loadMoreGallery()
    store.setState({ gallery: [item("z")], galleryNext: cursor(9) })
    resolve({ items: [item("old")], next: null })
    await expect(loading).resolves.toBe(false)
    expect(ids(store)).toEqual(["z"])
    expect(store.getState().galleryNext).toEqual(cursor(9))
  })

  it("loads pages until a row turns up, or reports it missing", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("n1", 3)], galleryNext: cursor(3) })
    host.listGallery
      .mockResolvedValueOnce({ items: [item("n2", 2)], next: cursor(2) })
      .mockResolvedValueOnce({ items: [item("n3", 1)], next: null })

    await expect(store.getState().loadGalleryUntil("n2")).resolves.toBe(true)
    expect(host.listGallery).toHaveBeenCalledTimes(1)
    await expect(store.getState().loadGalleryUntil("gone")).resolves.toBe(false)
    expect(ids(store)).toEqual(["n1", "n2", "n3"])
  })

  it("sends a tile's image to Image to Prompt", () => {
    const store = createTestStudioStore()
    const open = vi.fn()
    store.setState({ openImageToPrompt: open })
    store.getState().handleGalleryImageToPrompt(item("n1"))
    expect(open).toHaveBeenCalledWith({ imagePath: "n1.png" })
  })
})

describe("upscale a gallery image", () => {
  const request = { modelId: "4x-ultrasharp", usdu: false }

  it("opens and closes the Upscale dialog for one image", () => {
    const store = createTestStudioStore()
    store.getState().openUpscaleDialog(item("u1"))
    expect(store.getState().upscaleTarget?.id).toBe("u1")
    store.getState().closeUpscaleDialog()
    expect(store.getState().upscaleTarget).toBeNull()
  })

  it("queues the job and follows it live when the lane is free", async () => {
    const store = createTestStudioStore()
    const clearLivePreview = vi.fn()
    store.setState({
      upscaleTarget: item("u1"),
      followLive: false,
      jobQueue: [],
      clearLivePreview,
    })
    await store.getState().handleUpscaleGalleryImage(item("u1"), request)
    expect(host.upscaleGalleryImage).toHaveBeenCalledWith("u1", request)
    expect(store.getState().upscaleTarget).toBeNull()
    expect(store.getState().followLive).toBe(true)
    expect(store.getState().stageView).toBe("single")
    expect(clearLivePreview).toHaveBeenCalled()
    expect(store.getState().lastQueuedJobId).toBe("up1")
  })

  it("keeps browsing when another job holds the lane", async () => {
    const store = createTestStudioStore()
    const clearLivePreview = vi.fn()
    store.setState({
      followLive: false,
      clearLivePreview,
      jobQueue: [
        {
          jobId: "g",
          kind: "generate",
          label: "G",
          status: "running",
          stopping: null,
          prompt: null,
          meta: null,
          batch: null,
        },
      ],
    })
    await store.getState().handleUpscaleGalleryImage(item("u1"), request)
    expect(host.upscaleGalleryImage).toHaveBeenCalled()
    expect(store.getState().followLive).toBe(false)
    expect(clearLivePreview).not.toHaveBeenCalled()
  })

  it("says why when the host refuses, and leaves the stage alone", async () => {
    const store = createTestStudioStore()
    store.setState({ followLive: false, jobQueue: [] })
    host.upscaleGalleryImage.mockRejectedValueOnce(
      new Error("Upscale model '4x UltraSharp' is not installed")
    )
    await store.getState().handleUpscaleGalleryImage(item("u1"), request)
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't upscale the image"
    )
    expect(store.getState().followLive).toBe(false)
  })
})

describe("the image on stage", () => {
  /** A row on the Video tab (the host mock files anything with "video" in its path there). */
  const video = (id: string, createdAt: number) =>
    ({ ...(item(id, createdAt) as object), path: `${id}-video.mp4` }) as never

  // Newest first, like the host lists them; "v" is a video, so not on the Image tab.
  const rows = () => [item("a", 4), video("v", 3), item("b", 2), item("c", 1)]

  it("reveals the image a finished generate left on stage, while still following live", async () => {
    const store = createTestStudioStore()
    store.setState({ studioTab: "image", gallery: [], followLive: true })
    store.getState().ingestGalleryItem(item("new"))
    // Still following live, but the generate has landed: its file is on stage.
    expect(store.getState().followLive).toBe(true)
    await store.getState().handleRevealGalleryItem()
    expect(host.revealGalleryItem).toHaveBeenCalledWith("new")
  })

  it("opens the folder while the live preview is on stage", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: rows(),
      selectedGalleryId: "a",
      followLive: true,
      livePreviewSrc: "asset://live.png",
    })
    await store.getState().handleRevealGalleryItem()
    expect(host.revealGalleryItem).toHaveBeenCalledWith(null)
  })

  it("steps through this tab's images, from Live, and back to Live", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: rows(),
      selectedGalleryId: null,
      followLive: true,
      livePreviewSrc: "asset://live.png",
    })
    const step = (delta: 1 | -1) => store.getState().stepStage(delta)

    await step(-1)
    expect(store.getState().followLive).toBe(true)
    await step(1)
    expect(store.getState()).toMatchObject({
      followLive: false,
      selectedGalleryId: "a",
    })
    await step(1)
    // The video is on another tab: skipped.
    expect(store.getState().selectedGalleryId).toBe("b")
    await step(1)
    await step(1)
    expect(store.getState().selectedGalleryId).toBe("c")
    await step(-1)
    await step(-1)
    expect(store.getState().selectedGalleryId).toBe("a")
    await step(-1)
    expect(store.getState().followLive).toBe(true)
  })

  it("loads older pages to step past the last loaded image", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("a", 9)],
      galleryNext: { at: 9, seq: 9 },
      selectedGalleryId: "a",
      followLive: false,
    })
    host.listGallery
      .mockResolvedValueOnce({
        items: [video("v", 8)],
        next: { at: 8, seq: 8 },
      })
      .mockResolvedValueOnce({ items: [item("b", 7)], next: null })
    await store.getState().stepStage(1)
    expect(host.listGallery).toHaveBeenCalledTimes(2)
    expect(store.getState().selectedGalleryId).toBe("b")

    // Nothing more anywhere: stays put without asking the host again.
    await store.getState().stepStage(1)
    expect(store.getState().selectedGalleryId).toBe("b")
    expect(host.listGallery).toHaveBeenCalledTimes(2)
  })

  it("does not step, or load pages, when the stage shows nothing", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("a")],
      galleryNext: { at: 1, seq: 1 },
      selectedGalleryId: null,
      followLive: true,
      livePreviewSrc: null,
      pendingPreviewSrc: null,
    })
    await store.getState().stepStage(1)
    expect(store.getState().selectedGalleryId).toBeNull()
    expect(host.listGallery).not.toHaveBeenCalled()
  })
})

describe("gallery search and filters", () => {
  type Page = Awaited<ReturnType<HostFns["listGallery"]>>
  const cursor = (seq: number) => ({ at: seq, seq })

  it("loads the first matching page and pages on under the same filter", async () => {
    const store = createTestStudioStore()
    store.setState({
      gallery: [item("a", 3), item("b", 2)],
      galleryNext: cursor(2),
      selectedGalleryId: "m1",
    })
    host.listGallery
      .mockResolvedValueOnce({ items: [item("m1", 3)], next: cursor(3) })
      .mockResolvedValueOnce({ items: [item("m2", 1)], next: null })

    const filter = { query: " castle ", favoritesOnly: true }
    const sent = {
      query: "castle",
      blueprintId: null,
      since: null,
      until: null,
      favoritesOnly: true,
    }
    await store.getState().setGalleryFilter(filter)
    expect(host.listGallery).toHaveBeenLastCalledWith(null, 200, sent)
    expect(ids(store)).toEqual(["m1"])
    expect(store.getState().galleryFilter).toBe(filter)

    await store.getState().loadMoreGallery()
    expect(host.listGallery).toHaveBeenLastCalledWith(cursor(3), 200, sent)
    expect(ids(store)).toEqual(["m1", "m2"])
  })

  it("sends no filter when nothing is narrowed (blank search included)", async () => {
    const store = createTestStudioStore()
    await store.getState().setGalleryFilter({ query: "   " })
    expect(host.listGallery).toHaveBeenLastCalledWith(null, 200, null)
  })

  it("keeps only the newest filter's answer when typing outruns the host", async () => {
    const store = createTestStudioStore()
    let slow!: (page: Page) => void
    host.listGallery
      .mockReturnValueOnce(new Promise((r) => (slow = r)))
      .mockResolvedValueOnce({ items: [item("cat", 1)], next: null })

    const first = store.getState().setGalleryFilter({ query: "ca" })
    await store.getState().setGalleryFilter({ query: "cat" })
    slow({ items: [item("car", 2)], next: cursor(2) })
    await first
    expect(ids(store)).toEqual(["cat"])
    expect(store.getState().galleryNext).toBeNull()
  })

  it("stops paging the old list as soon as the filter changes", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("a", 2)], galleryNext: cursor(2) })
    host.listGallery.mockReturnValueOnce(new Promise(() => {}))
    const filtering = store.getState().setGalleryFilter({ favoritesOnly: true })
    await expect(store.getState().loadMoreGallery()).resolves.toBe(false)
    expect(host.listGallery).toHaveBeenCalledTimes(1)
    // The new filter's first page is still on its way; paging didn't wait for it.
    const settled = await Promise.race([
      filtering.then(() => true),
      Promise.resolve(false),
    ])
    expect(settled).toBe(false)
  })

  it("drops an older page that lands after the filter changed", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("a", 2)], galleryNext: cursor(2) })
    let older!: (page: Page) => void
    host.listGallery
      .mockReturnValueOnce(new Promise((r) => (older = r)))
      .mockResolvedValueOnce({ items: [item("f", 1)], next: cursor(1) })

    const paging = store.getState().loadMoreGallery()
    await store.getState().setGalleryFilter({ favoritesOnly: true })
    older({ items: [item("old", 1)], next: null })
    await expect(paging).resolves.toBe(false)
    expect(ids(store)).toEqual(["f"])
    expect(store.getState().galleryNext).toEqual(cursor(1))
  })

  it("moves the stage to the top match when its image is filtered out", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("a", 3)], selectedGalleryId: "a" })
    const video = { ...(item("v", 5) as object), path: "clip-video.mp4" }
    host.listGallery.mockResolvedValueOnce({
      items: [video as never, item("m", 4)],
      next: null,
    })
    await store.getState().setGalleryFilter({ query: "m" })
    // The top match on this (image) tab, not the video above it.
    expect(store.getState().selectedGalleryId).toBe("m")

    // No match at all: the selection stays for when the filter is cleared.
    host.listGallery.mockResolvedValueOnce({ items: [], next: null })
    await store.getState().setGalleryFilter({ query: "zzz" })
    expect(store.getState().selectedGalleryId).toBe("m")
  })

  it("keeps rows waiting out their Undo window hidden from results", async () => {
    vi.useFakeTimers()
    try {
      const store = createTestStudioStore()
      store.setState({ gallery: [item("a", 2), item("b", 1)] })
      store.getState().handleDeleteGalleryItem("a")
      host.listGallery.mockResolvedValueOnce({
        items: [item("a", 2), item("b", 1)],
        next: null,
      })
      await store.getState().setGalleryFilter({ query: "x" })
      expect(ids(store)).toEqual(["b"])
      // Let the delete finish so no other test sees it pending.
      await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    } finally {
      vi.useRealTimers()
    }
  })

  it("says so when the search fails", async () => {
    const store = createTestStudioStore()
    host.listGallery.mockRejectedValueOnce(new Error("db locked"))
    await store.getState().setGalleryFilter({ query: "x" })
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't search the gallery",
      { id: "gallery-filter" }
    )
  })

  it("a freshly generated image shows even under a filter; a rewrite of a hidden one does not", () => {
    const store = createTestStudioStore()
    store.setState({
      gallery: [item("m", 1)],
      galleryFilter: { favoritesOnly: true },
      followLive: true,
    })
    store.getState().patchGalleryItem(item("hidden", 0))
    expect(ids(store)).toEqual(["m"])
    store.getState().ingestGalleryItem(item("new", 2))
    expect(ids(store)).toEqual(["new", "m"])
    expect(store.getState().selectedGalleryId).toBe("new")
  })
})

describe("favourites", () => {
  const fav = (store: ReturnType<typeof createTestStudioStore>) =>
    store
      .getState()
      .gallery.filter((g) => g.favorite)
      .map((g) => g.id)

  it("stars at once and tells the host", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("a"), item("b"), item("c")] })
    const pending = store
      .getState()
      .handleFavoriteGalleryItems(["a", "c"], true)
    expect(fav(store)).toEqual(["a", "c"])
    await pending
    expect(host.setGalleryFavorite).toHaveBeenCalledWith(["a", "c"], true)

    await store.getState().handleFavoriteGalleryItems(["a"], false)
    expect(fav(store)).toEqual(["c"])
  })

  it("puts the stars back when the host fails", async () => {
    const store = createTestStudioStore()
    store.setState({
      gallery: [
        { ...(item("a") as object), favorite: true } as never,
        item("b"),
      ],
    })
    host.setGalleryFavorite.mockRejectedValueOnce(new Error("locked"))
    await store.getState().handleFavoriteGalleryItems(["a", "b"], false)
    expect(fav(store)).toEqual(["a"])
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't remove from favourites"
    )
  })

  it("a thumbnail backfill read before a star doesn't unstar the row", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("a"), item("b")] })
    await store.getState().handleFavoriteGalleryItems(["a"], true)
    // The backfill carries the row as listed: unstarred, now with its thumbnail.
    store.getState().patchGalleryItem({
      ...(item("a") as object),
      thumbnailPath: "a.jpg",
    } as never)
    expect(fav(store)).toEqual(["a"])
    expect(store.getState().gallery[0]?.thumbnailPath).toBe("a.jpg")
  })
})

describe("bulk delete with undo", () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  const five = () => [
    item("a", 5),
    item("b", 4),
    item("c", 3),
    item("d", 2),
    item("e", 1),
  ]

  it("hides them all, shows one toast, and deletes them in one call", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: five(), selectedGalleryId: "b" })

    store.getState().handleDeleteGalleryItems(["b", "c", "missing"])
    expect(ids(store)).toEqual(["a", "d", "e"])
    // The first image after the selection that stays.
    expect(store.getState().selectedGalleryId).toBe("d")
    expect(toastManager.add).toHaveBeenCalledTimes(1)
    expect(toastManager.add).toHaveBeenCalledWith(
      expect.objectContaining({ title: "2 images deleted" })
    )
    // Late host events must not bring them back during the Undo window.
    store.getState().ingestGalleryItem(item("c", 3))
    expect(ids(store)).toEqual(["a", "d", "e"])

    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    expect(host.deleteGalleryItems).toHaveBeenCalledTimes(1)
    expect(host.deleteGalleryItems).toHaveBeenCalledWith(["b", "c"])
  })

  it("selects the nearest image before when nothing after it stays", () => {
    const store = createTestStudioStore()
    store.setState({ gallery: five(), selectedGalleryId: "d" })
    store.getState().handleDeleteGalleryItems(["d", "e"])
    expect(store.getState().selectedGalleryId).toBe("c")
  })

  it("Undo puts every image back in order and reselects", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: five(), selectedGalleryId: "c" })
    store.getState().handleDeleteGalleryItems(["e", "a", "c"])
    expect(ids(store)).toEqual(["b", "d"])

    clickUndo()
    expect(ids(store)).toEqual(["a", "b", "c", "d", "e"])
    expect(store.getState().selectedGalleryId).toBe("c")
    expect(isDeletePending("gallery:a")).toBe(false)
    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS * 2)
    expect(host.deleteGalleryItems).not.toHaveBeenCalled()
  })

  it("a failed delete puts them all back", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: five() })
    host.deleteGalleryItems.mockRejectedValueOnce(new Error("locked"))
    store.getState().handleDeleteGalleryItems(["a", "b"])
    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    expect(ids(store)).toEqual(["a", "b", "c", "d", "e"])
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("locked"),
      "Delete failed"
    )
  })

  it("one image uses the single delete and its toast", () => {
    const store = createTestStudioStore()
    store.setState({ gallery: five() })
    store.getState().handleDeleteGalleryItems(["c"])
    expect(toastManager.add).toHaveBeenCalledWith(
      expect.objectContaining({ title: "Image deleted" })
    )
    store.getState().handleDeleteGalleryItems([])
    expect(toastManager.add).toHaveBeenCalledTimes(1)
  })
})

describe("export", () => {
  it("reports what was copied, and where", async () => {
    const store = createTestStudioStore()
    host.exportGalleryItems.mockResolvedValueOnce({
      folder: "D:/out",
      exported: 2,
      failed: [],
    })
    await store.getState().handleExportGalleryItems(["a", "b"])
    expect(host.exportGalleryItems).toHaveBeenCalledWith(["a", "b"])
    expect(notifySuccess).toHaveBeenCalledWith("Exported 2 images", "D:/out")
  })

  it("warns about images that could not be copied", async () => {
    const store = createTestStudioStore()
    host.exportGalleryItems.mockResolvedValueOnce({
      folder: "D:/out",
      exported: 1,
      failed: ["gallery path missing"],
    })
    await store.getState().handleExportGalleryItems(["a", "b"])
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({
        type: "warning",
        title: "Exported 1 of 2 images",
        description: "1 image could not be copied: gallery path missing",
      })
    )
  })

  it("does nothing when the picker is cancelled, and reports failures", async () => {
    const store = createTestStudioStore()
    await store.getState().handleExportGalleryItems(["a"])
    expect(notifySuccess).not.toHaveBeenCalled()
    await store.getState().handleExportGalleryItems([])
    expect(host.exportGalleryItems).toHaveBeenCalledTimes(1)
    host.exportGalleryItems.mockRejectedValueOnce(new Error("denied"))
    await store.getState().handleExportGalleryItems(["a"])
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Export failed"
    )
  })
})

describe("save as", () => {
  it("says where the copy went, and nothing when the dialog is cancelled", async () => {
    const store = createTestStudioStore()
    await store.getState().handleSaveGalleryItemAs("a")
    expect(host.saveGalleryItemAs).toHaveBeenCalledWith("a")
    expect(notifySuccess).not.toHaveBeenCalled()

    host.saveGalleryItemAs.mockResolvedValueOnce("C:/Pictures/fox.png")
    await store.getState().handleSaveGalleryItemAs("a")
    expect(notifySuccess).toHaveBeenCalledWith(
      "Image saved",
      "C:/Pictures/fox.png"
    )
  })

  it("reports a failed save", async () => {
    const store = createTestStudioStore()
    host.saveGalleryItemAs.mockRejectedValueOnce(new Error("disk full"))
    await store.getState().handleSaveGalleryItemAs("a")
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't save the image"
    )
  })
})

describe("drag-out", () => {
  it("hands the images to the host drag", async () => {
    const store = createTestStudioStore()
    await store.getState().handleDragOutGalleryItems(["a", "b"])
    expect(host.startGalleryDrag).toHaveBeenCalledWith(["a", "b"])
    await store.getState().handleDragOutGalleryItems([])
    expect(host.startGalleryDrag).toHaveBeenCalledTimes(1)
  })

  it("reports a drag that could not start", async () => {
    const store = createTestStudioStore()
    host.startGalleryDrag.mockRejectedValueOnce(new Error("missing"))
    await store.getState().handleDragOutGalleryItems(["a"])
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't drag the image out"
    )
  })
})
