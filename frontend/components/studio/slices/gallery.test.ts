import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type { HostFns } from "@/test/mocks/host"
import { blueprintSession } from "@/lib/blueprint-session/state"
import { studioRefs } from "../studio-refs"

const host = vi.hoisted(() => ({
  parseGalleryRecipe: vi.fn<HostFns["parseGalleryRecipe"]>(() => null),
  deleteGalleryItem: vi.fn(async () => {}),
  revealGalleryItem: vi.fn(async () => ""),
  copyGalleryImageToClipboard: vi.fn(async () => {}),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("./session-persist", () => ({
  flushPersistImageSession: vi.fn(),
  schedulePersistImageSession: vi.fn(),
}))

const toastManager = vi.hoisted(() => ({ add: vi.fn(), close: vi.fn() }))
vi.mock("@/components/ui/toast", () => ({ toastManager }))

import { notifyError, notifyInfo, notifySuccess } from "@/lib/notify"
import { UNDO_DELETE_MS, isDeletePending } from "@/lib/undo-delete"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeGalleryRecipe } from "@/test/fixtures"

const item = (id: string, createdAt = 0) =>
  ({
    id,
    path: `${id}.png`,
    jobId: null,
    thumbnailPath: null,
    metadataJson: "{}",
    createdAt,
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
    expect(host.deleteGalleryItem).not.toHaveBeenCalled()

    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    expect(host.deleteGalleryItem).toHaveBeenCalledWith("b")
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
    expect(host.deleteGalleryItem).not.toHaveBeenCalled()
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
    host.deleteGalleryItem.mockRejectedValueOnce(new Error("locked"))

    store.getState().handleDeleteGalleryItem("a")
    expect(store.getState().selectedGalleryId).toBe("b")
    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)

    expect(ids(store)).toEqual(["a", "b", "c"])
    expect(store.getState().selectedGalleryId).toBe("a")
    expect(notifyError).toHaveBeenCalledWith("locked", "Delete failed")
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
    expect(notifyError).toHaveBeenCalled()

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
    store.getState().handleReuseGallerySettings(item("g5"))
    expect(blueprintSession.pendingRecipe).toBeTruthy()

    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        category: "image",
        values: { width: "x", height: "y" },
      })
    )
    store.getState().handleReuseGallerySettings(item("g5"))
  })
})
