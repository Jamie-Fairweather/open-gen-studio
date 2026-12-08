import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { withErrorText } from "@/test/mocks/host-error"
import type { HostFns } from "@/test/mocks/host"
import { blueprintSession } from "@/lib/blueprint-session/state"

const host = vi.hoisted(() => ({
  parseGalleryRecipe: vi.fn<HostFns["parseGalleryRecipe"]>(() => null),
  deleteGalleryItems: vi.fn(async () => {}),
  setGalleryFavorite: vi.fn(async () => {}),
  exportGalleryItems: vi.fn<HostFns["exportGalleryItems"]>(async () => null),
  saveGalleryItemAs: vi.fn<HostFns["saveGalleryItemAs"]>(async () => null),
  startGalleryDrag: vi.fn<HostFns["startGalleryDrag"]>(async () => {}),
  revealGalleryItem: vi.fn(async () => ""),
  copyGalleryImageToClipboard: vi.fn(async () => {}),
  findReuseImages: vi.fn<HostFns["findReuseImages"]>(async () => ({
    startImage: null,
    maskPath: null,
    controlImage: null,
    styleImage: null,
  })),
  listGallery: vi.fn<HostFns["listGallery"]>(async () => ({
    items: [],
    next: null,
    total: 0,
  })),
  rescanGalleryFolder: vi.fn<HostFns["rescanGalleryFolder"]>(async () => ({
    added: 0,
    withMetadata: 0,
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
import { makeGalleryRecipe, makeJob, makeLoraPack } from "@/test/fixtures"
import { NO_GALLERY_PAGING } from "@/lib/gallery-pages"
import { RECIPE_ARCH_DEFAULTS } from "@/lib/generated/bindings"
import { selectTabGalleryCount } from "../selectors"
import type {
  GalleryItem,
  MediaCategory,
  PageCursor,
  ReuseImages,
} from "@/lib/host"
import { MASK_GONE, START_IMAGE_GONE } from "@/lib/reuse-pictures"

const item = (id: string, createdAt = 0, category: MediaCategory = "image") =>
  ({
    id,
    path: `${id}.png`,
    jobId: null,
    thumbnailPath: null,
    metadataJson: "{}",
    createdAt,
    favorite: false,
    category,
  }) as never

/** A row on the Video tab. */
const video = (id: string, createdAt = 0) => item(id, createdAt, "video")

/** The real metadata reader, for tests about what a stored row carries. */
const { parseGalleryRecipe: readStoredRecipe } =
  await vi.importActual<typeof import("@/lib/host/gallery")>(
    "@/lib/host/gallery"
  )

/** A picture a chat Edit saved: its message, the user's words and the blend record. */
const chatPicture = (id: string, createdAt = 0): GalleryItem => ({
  ...(item(id, createdAt) as GalleryItem),
  metadataJson: JSON.stringify({
    version: 1,
    blueprintId: "img1",
    blueprintName: "Img",
    category: "image",
    runtime: "comfyui",
    prompt: "a fox in a red leather raincoat",
    values: { seed: 1234, steps: 30 },
    sourceId: "g0",
    instruction: "make the raincoat red leather",
    keepUntouched: { applied: true, changedFraction: 0.14, originalId: "g0" },
    chat: { threadId: "t1", messageId: "m1" },
  }),
})

type Page = Awaited<ReturnType<HostFns["listGallery"]>>

/** A host page; `total` defaults to just these rows. */
const page = (
  items: GalleryItem[],
  next: PageCursor | null = null,
  total = items.length
): Page => ({ items, next, total })

/** Paging where only the Image tab has more to load. */
const imagePaging = (next: PageCursor | null, unloaded = 0) => ({
  ...NO_GALLERY_PAGING,
  image: { next, unloaded },
})

/**
 * Answer `list_gallery` for the Image tab with `answers` in order (a promise to
 * settle later, or an error to throw); every other tab, and the Image tab once they
 * run out, is empty.
 */
function imageAnswers(...answers: Array<Page | Promise<Page> | Error>) {
  host.listGallery.mockImplementation(async (_before, _limit, filter) => {
    if (filter?.category !== "image") return page([])
    const answer = answers.shift() ?? page([])
    if (answer instanceof Error) throw answer
    return answer
  })
}

/** The `list_gallery` calls made for the Image tab. */
const imageCalls = () =>
  host.listGallery.mock.calls.filter(([, , f]) => f?.category === "image")

/** What `list_gallery` is sent for the Image tab under no filter. */
const imageTab = {
  category: "image",
  query: null,
  blueprintId: null,
  since: null,
  until: null,
  favoritesOnly: false,
  chat: null,
}

/** Click Undo on the most recent toast. */
function clickUndo() {
  toastManager.add.mock.calls.at(-1)![0].actionProps.onClick()
}

const ids = (store: ReturnType<typeof createTestStudioStore>) =>
  store.getState().gallery.map((g) => g.id)

beforeEach(() => {
  vi.clearAllMocks()
  host.listGallery.mockImplementation(async () => page([]))
  blueprintSession.pendingRecipe = null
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
    store.setState({
      gallery: [item("a", 3), video("v", 2), item("c", 1)],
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

describe("new and updated images", () => {
  it("picking an image stops following live", () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("g1")], followLive: true })
    store.getState().selectGalleryItem("g1")
    expect(store.getState()).toMatchObject({
      selectedGalleryId: "g1",
      followLive: false,
    })
  })

  it("a new image goes on top once, and is shown while following live", () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("old", 1)], followLive: true })

    store.getState().ingestGalleryItem(item("g2", 2))
    expect(ids(store)).toEqual(["g2", "old"])
    expect(store.getState().selectedGalleryId).toBe("g2")

    // The same image again (a second host event) is not listed twice.
    store.getState().ingestGalleryItem(item("g2", 2))
    expect(ids(store)).toEqual(["g2", "old"])
  })

  it("a new image while browsing leaves the picked image on stage", () => {
    const store = createTestStudioStore()
    store.setState({
      gallery: [item("old", 1)],
      followLive: false,
      selectedGalleryId: "old",
    })
    store.getState().ingestGalleryItem(item("g3", 2))
    expect(ids(store)).toEqual(["g3", "old"])
    expect(store.getState().selectedGalleryId).toBe("old")
  })

  it("an update changes a listed image but never adds one", () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("g2")] })

    const thumbed: GalleryItem = {
      ...(item("g2") as GalleryItem),
      thumbnailPath: "g2.thumb.png",
    }
    store.getState().patchGalleryItem(thumbed)
    expect(store.getState().gallery[0]).toMatchObject({
      id: "g2",
      thumbnailPath: "g2.thumb.png",
    })

    store.getState().patchGalleryItem(item("g4"))
    expect(ids(store)).toEqual(["g2"])
  })

  it("a chat picture joins the rail but never takes the stage from Image mode", () => {
    host.parseGalleryRecipe.mockImplementation(readStoredRecipe)
    const store = createTestStudioStore()
    store.setState({
      gallery: [item("old", 1)],
      followLive: true,
      selectedGalleryId: "old",
      livePreviewSrc: "live.png",
      genStep: { jobId: "j1", step: 3, max: 8 },
    })

    store.getState().ingestGalleryItem(chatPicture("chat1", 2))
    expect(ids(store)).toEqual(["chat1", "old"])
    expect(store.getState()).toMatchObject({
      selectedGalleryId: "old",
      followLive: true,
      livePreviewSrc: "live.png",
      genStep: { jobId: "j1", step: 3, max: 8 },
    })

    // Image mode's own next picture still lands on stage.
    store.getState().ingestGalleryItem(item("g2", 3))
    expect(ids(store)).toEqual(["g2", "chat1", "old"])
    expect(store.getState().selectedGalleryId).toBe("g2")
    host.parseGalleryRecipe.mockReset()
    host.parseGalleryRecipe.mockReturnValue(null)
  })
})

describe("show in folder and copy", () => {
  it("shows the image on stage in its folder, and says when it can't", async () => {
    const store = createTestStudioStore()
    store.setState({
      gallery: [item("g5")],
      followLive: false,
      selectedGalleryId: "g5",
    })
    await store.getState().handleRevealGalleryItem()
    expect(host.revealGalleryItem).toHaveBeenCalledWith("g5")
    expect(notifyHostError).not.toHaveBeenCalled()
    // A tile's menu shows its own image, whatever is on stage.
    await store.getState().handleRevealGalleryItem("g9")
    expect(host.revealGalleryItem).toHaveBeenLastCalledWith("g9")

    host.revealGalleryItem.mockRejectedValueOnce(new Error("gone"))
    await store.getState().handleRevealGalleryItem()
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("gone"),
      "Couldn't show the file"
    )
  })

  it("copies an image to the clipboard, and says when it can't", async () => {
    const store = createTestStudioStore()
    await store.getState().handleCopyGalleryImage("g5")
    expect(host.copyGalleryImageToClipboard).toHaveBeenCalledWith("g5")
    expect(notifySuccess).toHaveBeenCalledWith("Copied to clipboard")

    host.copyGalleryImageToClipboard.mockRejectedValueOnce(new Error("busy"))
    await store.getState().handleCopyGalleryImage("g5")
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("busy"),
      "Couldn't copy the image"
    )
  })
})

describe("reuse prompt", () => {
  it("says when an image has no prompt, and changes nothing", () => {
    const store = createTestStudioStore()
    store.setState({ followLive: true })
    store.getState().handleReuseGalleryPrompt(item("g5"))
    expect(notifyInfo).toHaveBeenCalledWith(
      "No prompt",
      expect.any(String),
      "reuse"
    )
    expect(store.getState()).toMatchObject({ prompt: "", followLive: true })
  })

  it("loads the image's prompt and shows that image", () => {
    const store = createTestStudioStore()
    store.setState({ followLive: true })
    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({ prompt: "hello" })
    )
    store.getState().handleReuseGalleryPrompt(item("g5"))
    expect(store.getState()).toMatchObject({
      prompt: "hello",
      selectedGalleryId: "g5",
      followLive: false,
    })
    expect(notifySuccess).toHaveBeenCalledWith(
      "Prompt loaded",
      "From gallery image"
    )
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
      // Reused from History on Settings: the route change to /image has not landed yet.
      studioTab: "settings",
      blueprintsLoaded: true,
      blueprints: [bp("img1"), bp("vid1", "video")],
      selectedId: "img1",
      detail: {
        id: "img1",
        arch: "flux",
        controls: [{ id: "seed" }, { id: "steps", default: 20 }],
      } as never,
    })
    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        category: "image",
        blueprintId: "img1",
        blueprintName: "Img",
        values: { seed: 1234 },
      })
    )

    store.getState().handleReuseGallerySettings(item("g1"))

    // Applied straight onto the loaded image Blueprint; no re-pick.
    expect(store.getState().controlValues).toEqual({ seed: 1234, steps: 20 })
    expect(store.getState().detailReloadToken).toBe(0)
    expect(blueprintSession.pendingRecipe).toBeNull()
    expect(notifySuccess).toHaveBeenCalledWith(
      "Settings loaded",
      expect.stringContaining("Seed 1234 is now locked"),
      "reuse"
    )
  })

  it("on the loaded Blueprint, shrinks a picture bigger than it makes, and says so", () => {
    const store = createTestStudioStore()
    const size = { type: "number", nodeId: "1", min: 64, max: 16384 }
    store.setState({
      studioTab: "image",
      blueprintsLoaded: true,
      blueprints: [bp("animagine")],
      selectedId: "animagine",
      detail: {
        id: "animagine",
        name: "Animagine XL 4.0",
        arch: "sdxl",
        sizeCaps: RECIPE_ARCH_DEFAULTS.sdxl.sizeCaps,
        controls: [
          { id: "seed" },
          { ...size, id: "width", input: "width", default: 1024 },
          { ...size, id: "height", input: "height", default: 1024 },
        ],
      } as never,
    })
    // Made at 1536 x 1536 before the Blueprint had its caps (#468).
    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        category: "image",
        blueprintId: "animagine",
        blueprintName: "Animagine XL 4.0",
        values: { seed: 7, width: 1536, height: 1536 },
      })
    )

    store.getState().handleReuseGallerySettings(item("g1"))

    expect(store.getState().controlValues).toMatchObject({
      seed: 7,
      width: 1024,
      height: 1024,
    })
    expect(store.getState()).toMatchObject({
      aspectId: "1:1",
      sideLength: 1024,
    })
    expect(notifyInfo).toHaveBeenCalledWith(
      "Size changed",
      "Animagine XL 4.0 works up to about 1024 × 1024 pixels, so the size was set to 1024.",
      "size-limit"
    )
  })

  it("reuses a chat picture's Blueprint and settings, never its chat marker, words or blend", () => {
    host.parseGalleryRecipe.mockImplementation(readStoredRecipe)
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      blueprintsLoaded: true,
      blueprints: [bp("img1")],
      selectedId: "img1",
      detail: {
        id: "img1",
        arch: "flux",
        controls: [{ id: "seed" }, { id: "steps", default: 20 }],
      } as never,
    })

    store.getState().handleReuseGallerySettings(chatPicture("chat1"))

    // Generate sends the Blueprint and these values only, so nothing else can reach
    // the new job's params.
    expect(store.getState().controlValues).toEqual({ seed: 1234, steps: 30 })
    expect(store.getState().prompt).toBe("a fox in a red leather raincoat")
    for (const key of ["chat", "instruction", "keepUntouched"]) {
      expect(store.getState().controlValues).not.toHaveProperty(key)
    }
    host.parseGalleryRecipe.mockReset()
    host.parseGalleryRecipe.mockReturnValue(null)
  })

  it("reuses an image made with a retired LoRA without it, and says so", () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      blueprintsLoaded: true,
      blueprints: [bp("img1")],
      selectedId: "img1",
      loraPacks: [makeLoraPack({ id: "my-style" })],
      loraStack: [],
      detail: { id: "img1", arch: "flux", controls: [{ id: "seed" }] } as never,
    })
    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        category: "image",
        blueprintId: "img1",
        blueprintName: "Img",
        values: {
          loras: [
            { id: "lenovo-ultrareal", strength: 0.85 },
            { id: "my-style", strength: 0.6 },
          ],
        },
      })
    )

    store.getState().handleReuseGallerySettings(item("g1"))

    expect(store.getState().loraStack).toEqual([
      { id: "my-style", strength: 0.6 },
    ])
    expect(notifySuccess).toHaveBeenCalledWith(
      "Settings loaded",
      "From Img. The LoRA Lenovo UltraReal isn't available any more, so it was left out.",
      "reuse"
    )
  })

  it("restores the layout boxes the image was made with, and clears them for one made without", () => {
    const store = createTestStudioStore()
    const old = { x: 0, y: 0, width: 0.5, height: 0.5, label: "old" }
    store.setState({
      blueprintsLoaded: true,
      blueprints: [bp("flux3")],
      selectedId: "flux3",
      layoutBoxes: [old],
      detail: { id: "flux3", arch: "flux3", controls: [] } as never,
    })
    const car = { x: 0.1, y: 0.5, width: 0.4, height: 0.25, label: "a red car" }
    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        blueprintId: "flux3",
        values: { seed: 7, layout: { boxes: [car] } },
      })
    )
    store.getState().handleReuseGallerySettings(item("g1"))
    expect(store.getState().layoutBoxes).toEqual([car])
    // The boxes have their own control, not a stray control value.
    expect(store.getState().controlValues).not.toHaveProperty("layout")

    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({ blueprintId: "flux3", values: { seed: 8 } })
    )
    store.getState().handleReuseGallerySettings(item("g2"))
    expect(store.getState().layoutBoxes).toEqual([])
  })

  it("refuses a video or audio recipe, which has no tab to open", () => {
    const store = createTestStudioStore()
    const navigateTab = vi.fn()
    store.setState({
      navigateTab,
      blueprintsLoaded: true,
      blueprints: [bp("img1"), bp("vid1", "video")],
      selectedId: "img1",
      controlValues: { steps: 8 },
    })
    for (const category of ["video", "audio"] as const) {
      host.parseGalleryRecipe.mockReturnValueOnce(
        makeGalleryRecipe({
          category,
          blueprintId: "vid1",
          prompt: "a clip",
          values: { seed: 1234 },
        })
      )
      store.getState().handleReuseGallerySettings(item("g1", 0, category))
    }

    expect(navigateTab).not.toHaveBeenCalled()
    expect(notifyInfo).toHaveBeenCalledTimes(2)
    expect(notifyInfo).toHaveBeenCalledWith(
      "Can't reuse these settings",
      expect.any(String),
      "reuse"
    )
    expect(store.getState()).toMatchObject({
      selectedId: "img1",
      controlValues: { steps: 8 },
      prompt: "",
    })
    expect(notifySuccess).not.toHaveBeenCalled()
  })

  it("says when an image has no settings", () => {
    const store = createTestStudioStore()
    store.setState({ controlValues: { steps: 8 } })
    store.getState().handleReuseGallerySettings(item("g1"))
    expect(notifyInfo).toHaveBeenCalledWith(
      "No settings",
      expect.any(String),
      "reuse"
    )
    expect(store.getState().controlValues).toEqual({ steps: 8 })
  })

  it("picks the recipe's Blueprint first when another one is loaded, and keeps the recipe for it", () => {
    const store = createTestStudioStore()
    store.setState({
      blueprintsLoaded: true,
      blueprints: [bp("bp1"), bp("other")],
      selectedId: "bp1",
      detail: { id: "bp1", arch: "flux", controls: [] } as never,
    })
    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({ category: "image", blueprintId: "other", values: {} })
    )
    store.getState().handleReuseGallerySettings(item("g1"))
    expect(store.getState().selectedId).toBe("other")
    expect(blueprintSession.pendingRecipe).toMatchObject({
      blueprintId: "other",
    })
  })

  it("sets the prompt bar to the recipe's shape and area, and leaves it alone when the size is not a number", () => {
    const store = createTestStudioStore()
    store.setState({ detail: { id: "bp1", controls: [] } as never })
    const before = {
      aspectId: store.getState().aspectId,
      sideLength: store.getState().sideLength,
    }

    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        category: "image",
        values: { width: "x", height: "y" },
      })
    )
    store.getState().handleReuseGallerySettings(item("g1"))
    expect(store.getState()).toMatchObject({ ...before, sizeChosen: false })

    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        prompt: "p",
        category: "image",
        values: { width: 1024, height: 576 },
      })
    )
    store.getState().handleReuseGallerySettings(item("g1"))
    // The image's size is now the user's: a Blueprint switch keeps it.
    expect(store.getState()).toMatchObject({
      prompt: "p",
      aspectId: "16:9",
      sideLength: 768,
      sizeChosen: true,
    })
  })
})

describe("reuse all settings: the pictures it was made from", () => {
  /** An installed image Blueprint of `arch`, loaded as the active one. */
  function studio(arch: string, flowType?: string) {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      blueprintsLoaded: true,
      blueprints: [
        {
          id: "bp1",
          name: "Pack",
          category: "image",
          arch,
          flowType,
          modelsReady: 1,
          modelCount: 1,
        } as never,
      ],
      selectedId: "bp1",
      detail: {
        id: "bp1",
        name: "Pack",
        arch,
        flowType,
        controls: [],
      } as never,
    })
    return store
  }

  /** Reuse gallery image `g1`, made on `bp1` with these stored values. */
  function reuse(
    store: ReturnType<typeof createTestStudioStore>,
    values: Record<string, unknown>
  ) {
    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        blueprintId: "bp1",
        blueprintName: "Pack",
        prompt: "a fox",
        values: { width: 1024, height: 1024, ...values },
      })
    )
    store.getState().handleReuseGallerySettings(item("g1"))
  }

  /** The host finds the start image as gallery row `g0` (and these too). */
  function finds(more: Partial<ReuseImages> = {}) {
    host.findReuseImages.mockResolvedValueOnce({
      startImage: { path: "gallery/g0.png", sourceId: "g0" },
      maskPath: null,
      controlImage: null,
      styleImage: null,
      ...more,
    })
  }

  /** Let the host's answer land. */
  const settle = () => new Promise((resolve) => setTimeout(resolve, 0))

  it("restores an edit's start image with Edit mode on", async () => {
    const store = studio("flux2")
    finds()
    reuse(store, { img2img: { path: "g0.png", sourceId: "g0", edit: true } })
    await settle()
    expect(host.findReuseImages).toHaveBeenCalledWith("g1")
    expect(store.getState()).toMatchObject({
      startImage: { path: "gallery/g0.png", sourceId: "g0", fitted: true },
      editMode: true,
    })
    expect(notifyInfo).not.toHaveBeenCalled()
    expect(notifySuccess).toHaveBeenLastCalledWith(
      "Settings loaded",
      "From Pack.",
      "reuse"
    )
  })

  it("restores a Vary's start image at the same strength, with Edit mode off", async () => {
    const store = studio("flux2")
    store.setState({ editMode: true })
    finds()
    reuse(store, { img2img: { path: "g0.png", sourceId: "g0", denoise: 0.4 } })
    await settle()
    expect(store.getState()).toMatchObject({
      startImage: { path: "gallery/g0.png", sourceId: "g0" },
      editMode: false,
      varyStrength: 0.4,
    })
  })

  it("restores an inpaint's mask, inpaint area and strength", async () => {
    const store = studio("sdxl")
    finds({ maskPath: "uploads/mask.png" })
    reuse(store, {
      img2img: {
        path: "g0.png",
        sourceId: "g0",
        denoise: 0.9,
        maskPath: "uploads/mask.png",
        inpaintArea: "whole",
      },
    })
    await settle()
    expect(store.getState().startImage).toMatchObject({
      maskPath: "uploads/mask.png",
      inpaintArea: "whole",
    })
    expect(store.getState().varyStrength).toBe(0.9)
  })

  it("restores an outpaint's sides and feathering", async () => {
    const store = studio("sdxl")
    finds()
    reuse(store, {
      img2img: {
        path: "g0.png",
        sourceId: "g0",
        denoise: 1,
        outpaint: { top: 64, feathering: 24 },
      },
    })
    await settle()
    expect(store.getState().startImage?.outpaint).toMatchObject({
      top: 64,
      feathering: 24,
    })
    expect(store.getState().startImage).not.toHaveProperty("maskPath")
  })

  it("uses an upload found by its path when the start image has no gallery row", async () => {
    const store = studio("sdxl")
    finds({ startImage: { path: "uploads/drop.png", sourceId: null } })
    reuse(store, { img2img: { path: "uploads/drop.png", denoise: 0.5 } })
    await settle()
    expect(store.getState().startImage).toMatchObject({
      path: "uploads/drop.png",
      sourceId: null,
    })
  })

  it("keeps the mode without a start image that is gone, and says so", async () => {
    const store = studio("sdxl")
    finds({ startImage: null })
    reuse(store, {
      img2img: { path: "gone.png", sourceId: "g9", denoise: 0.3 },
    })
    await settle()
    expect(store.getState()).toMatchObject({
      startImage: null,
      varyStrength: 0.3,
    })
    expect(notifyInfo).toHaveBeenCalledWith(
      "Settings loaded",
      `From Pack. ${START_IMAGE_GONE}`,
      "reuse"
    )
  })

  it("drops a mask that is gone, and says so", async () => {
    const store = studio("sdxl")
    finds({ maskPath: null })
    reuse(store, {
      img2img: {
        path: "g0.png",
        sourceId: "g0",
        maskPath: "uploads/swept.png",
      },
    })
    await settle()
    expect(store.getState().startImage).toMatchObject({
      path: "gallery/g0.png",
    })
    expect(store.getState().startImage).not.toHaveProperty("maskPath")
    expect(notifyInfo).toHaveBeenCalledWith(
      "Settings loaded",
      `From Pack. ${MASK_GONE}`,
      "reuse"
    )
  })

  it("varies an edit on a Blueprint that can't edit, and says so", async () => {
    const store = studio("sdxl")
    store.setState({ editMode: true })
    finds()
    reuse(store, { img2img: { path: "g0.png", sourceId: "g0", edit: true } })
    await settle()
    expect(store.getState()).toMatchObject({
      startImage: { path: "gallery/g0.png" },
      editMode: false,
    })
    expect(notifyInfo).toHaveBeenCalledWith(
      "Settings loaded",
      "From Pack. Pack can't edit pictures, so it varies this one instead.",
      "reuse"
    )
  })

  it("restores the control image and style reference it was made with", async () => {
    const store = studio("sdxl")
    finds({
      startImage: null,
      controlImage: { path: "uploads/c.png", sourceId: null },
      styleImage: { path: "gallery/s.png", sourceId: null },
    })
    reuse(store, {
      controlnet: {
        path: "uploads/c.png",
        controlType: "pose",
        model: "p.safetensors",
        strength: 0.6,
        preprocess: true,
      },
      styleReference: { path: "gallery/s.png", strength: 0.8 },
    })
    await settle()
    expect(store.getState()).toMatchObject({
      controlImage: { path: "uploads/c.png" },
      controlType: "pose",
      controlStrength: 0.6,
      controlPreprocess: true,
      styleImage: { path: "gallery/s.png" },
      styleStrength: 0.8,
    })
    // Neither lands as a stray control value.
    expect(store.getState().controlValues).not.toHaveProperty("styleReference")
  })

  it("clears the start image, mask, mode and other pictures for an image made from noise", () => {
    const store = studio("flux2")
    store.setState({
      startImage: {
        path: "gallery/x.png",
        sourceId: "x",
        fitted: true,
        maskPath: "uploads/m.png",
      },
      editMode: true,
      controlImage: { path: "gallery/c.png", sourceId: "c" },
      styleImage: { path: "gallery/s.png", sourceId: "s" },
    })
    reuse(store, { seed: 5 })
    // At once: there is nothing to look up.
    expect(host.findReuseImages).not.toHaveBeenCalled()
    expect(store.getState()).toMatchObject({
      startImage: null,
      editMode: false,
      controlImage: null,
      styleImage: null,
    })
  })

  it("lets a later reuse win over an earlier one still looking up its pictures", async () => {
    const store = studio("sdxl")
    let answer!: (found: ReuseImages) => void
    host.findReuseImages.mockReturnValueOnce(
      new Promise((resolve) => (answer = resolve))
    )
    reuse(store, { img2img: { path: "g0.png", sourceId: "g0" } })
    reuse(store, { seed: 5 })
    answer({
      startImage: { path: "gallery/g0.png", sourceId: "g0" },
      maskPath: null,
      controlImage: null,
      styleImage: null,
    })
    await settle()
    expect(store.getState().startImage).toBeNull()
  })

  it("says when the pictures can't be looked up, and starts from nothing", async () => {
    const store = studio("sdxl")
    store.setState({
      startImage: { path: "gallery/x.png", sourceId: "x", fitted: true },
    })
    host.findReuseImages.mockRejectedValueOnce(new Error("db locked"))
    reuse(store, { img2img: { path: "g0.png", sourceId: "g0" } })
    await settle()
    expect(store.getState().startImage).toBeNull()
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("db locked"),
      "Couldn't find the pictures it was made from",
      { id: "reuse" }
    )
  })

  it("leaves the start image and mode alone on Reuse prompt", () => {
    const store = studio("flux2")
    const start = { path: "gallery/x.png", sourceId: "x", fitted: true }
    store.setState({ startImage: start, editMode: true, varyStrength: 0.3 })
    host.parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({
        prompt: "a fox",
        values: { img2img: { path: "g0.png", sourceId: "g0", denoise: 0.9 } },
      })
    )
    store.getState().handleReuseGalleryPrompt(item("g1"))
    expect(host.findReuseImages).not.toHaveBeenCalled()
    expect(store.getState()).toMatchObject({
      prompt: "a fox",
      startImage: start,
      editMode: true,
      varyStrength: 0.3,
    })
  })
})

describe("gallery paging", () => {
  const cursor = (seq: number) => ({ at: seq, seq })

  it("adds the active tab's next page, skipping rows it already has, then stops", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("n1", 3), video("v", 2), item("n2", 2)],
      galleryPaging: imagePaging(cursor(2), 2),
    })
    imageAnswers(page([item("n2", 2), item("n3", 1)]))

    await expect(store.getState().loadMoreGallery()).resolves.toBe(true)
    expect(host.listGallery).toHaveBeenCalledWith(cursor(2), 200, imageTab)
    expect(ids(store)).toEqual(["n1", "v", "n2", "n3"])
    expect(store.getState().galleryPaging.image).toEqual({
      next: null,
      unloaded: 0,
    })

    // Nothing left: no host call.
    await expect(store.getState().loadMoreGallery()).resolves.toBe(false)
    expect(host.listGallery).toHaveBeenCalledTimes(1)
  })

  it("pages each tab on its own and keeps the list newest first", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "video",
      gallery: [video("v1", 9), item("i1", 8)],
      galleryPaging: {
        image: { next: cursor(8), unloaded: 3 },
        video: { next: cursor(9), unloaded: 1 },
        audio: { next: null, unloaded: 0 },
      },
    })
    host.listGallery.mockResolvedValueOnce(page([video("v2", 7)]))
    // No tab given: the active tab's rows.
    await store.getState().loadMoreGallery()
    expect(host.listGallery).toHaveBeenLastCalledWith(cursor(9), 200, {
      ...imageTab,
      category: "video",
    })
    expect(ids(store)).toEqual(["v1", "i1", "v2"])
    expect(store.getState().galleryPaging.image.next).toEqual(cursor(8))

    host.listGallery.mockResolvedValueOnce(
      page([item("i2", 7), item("i3", 5)], cursor(5))
    )
    await store.getState().loadMoreGallery("image")
    // Same second: the row listed first stays first.
    expect(ids(store)).toEqual(["v1", "i1", "v2", "i2", "i3"])
    expect(store.getState().galleryPaging.image).toEqual({
      next: cursor(5),
      unloaded: 1,
    })
  })

  it("shares one request between overlapping calls for a tab", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("n1", 2)],
      galleryPaging: imagePaging(cursor(1), 1),
    })
    let resolve!: (page: Page) => void
    imageAnswers(new Promise((r) => (resolve = r)))

    const first = store.getState().loadMoreGallery()
    const second = store.getState().loadMoreGallery("image")
    expect(second).toBe(first)
    resolve(page([item("n2", 1)]))
    await first
    expect(host.listGallery).toHaveBeenCalledTimes(1)
    expect(ids(store)).toEqual(["n1", "n2"])
  })

  it("keeps the cursor and shows one toast when a page fails", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("n1")],
      galleryPaging: imagePaging(cursor(1), 4),
    })
    imageAnswers(new Error("disk"))

    await expect(store.getState().loadMoreGallery()).resolves.toBe(false)
    expect(store.getState().galleryPaging.image).toEqual({
      next: cursor(1),
      unloaded: 4,
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("disk"),
      "Couldn't load older images",
      { id: "gallery-load-more" }
    )
  })

  it("drops a page that belongs to a list replaced while it loaded", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("n1")],
      galleryPaging: imagePaging(cursor(1)),
    })
    let resolve!: (page: Page) => void
    imageAnswers(new Promise((r) => (resolve = r)))

    const loading = store.getState().loadMoreGallery()
    store.setState({
      gallery: [item("z")],
      galleryPaging: imagePaging(cursor(9)),
    })
    resolve(page([item("old")]))
    await expect(loading).resolves.toBe(false)
    expect(ids(store)).toEqual(["z"])
    expect(store.getState().galleryPaging.image.next).toEqual(cursor(9))
  })

  it("loads pages until a row turns up, the active tab's first, or reports it missing", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("n1", 3)],
      galleryPaging: {
        ...imagePaging(cursor(3)),
        video: { next: cursor(3), unloaded: 1 },
      },
    })
    host.listGallery
      .mockResolvedValueOnce(page([item("n2", 2)], cursor(2)))
      .mockResolvedValueOnce(page([item("n3", 1)]))
      .mockResolvedValueOnce(page([video("v1", 1)]))

    await expect(store.getState().loadGalleryUntil("n2")).resolves.toBe(true)
    expect(host.listGallery).toHaveBeenCalledTimes(1)
    await expect(store.getState().loadGalleryUntil("v1")).resolves.toBe(true)
    expect(host.listGallery.mock.calls.map(([, , f]) => f?.category)).toEqual([
      "image",
      "image",
      "video",
    ])
    await expect(store.getState().loadGalleryUntil("gone")).resolves.toBe(false)
    expect(ids(store)).toEqual(["n1", "n2", "n3", "v1"])
  })

  it("shows the image another was made from, loading older pages to find it", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("up", 3)],
      selectedGalleryId: "up",
      galleryPaging: imagePaging(cursor(3)),
    })
    imageAnswers(page([item("src", 2)]))

    await store.getState().handleShowGallerySource("src")
    expect(store.getState().selectedGalleryId).toBe("src")
    expect(store.getState().followLive).toBe(false)
    expect(notifyInfo).not.toHaveBeenCalled()
  })

  it("says when the image it was made from is gone, or the search may hide it", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("up", 3)],
      selectedGalleryId: "up",
    })
    await store.getState().handleShowGallerySource("deleted")
    expect(store.getState().selectedGalleryId).toBe("up")
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Source image not found",
      "It isn't in the gallery any more.",
      "gallery-source"
    )

    store.setState({ galleryFilter: { query: "fox" } })
    await store.getState().handleShowGallerySource("deleted")
    expect(vi.mocked(notifyInfo).mock.lastCall?.[1]).toMatch(/search hides it/)
  })

  it("leaves a failed page load to its own toast when looking for a source", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("up", 3)],
      selectedGalleryId: "up",
      galleryPaging: imagePaging(cursor(3), 4),
    })
    imageAnswers(new Error("disk"))

    await store.getState().handleShowGallerySource("src")
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("disk"),
      "Couldn't load older images",
      { id: "gallery-load-more" }
    )
    expect(notifyInfo).not.toHaveBeenCalled()
    expect(store.getState().selectedGalleryId).toBe("up")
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
      galleryPaging: imagePaging({ at: 9, seq: 9 }, 1),
      selectedGalleryId: "a",
      followLive: false,
    })
    imageAnswers(page([item("b", 7)]))
    await store.getState().stepStage(1)
    // Only this tab's rows are asked for: no page of another tab's images first.
    expect(imageCalls()).toHaveLength(1)
    expect(host.listGallery).toHaveBeenCalledTimes(1)
    expect(store.getState().selectedGalleryId).toBe("b")

    // Nothing more anywhere: stays put without asking the host again.
    await store.getState().stepStage(1)
    expect(store.getState().selectedGalleryId).toBe("b")
    expect(host.listGallery).toHaveBeenCalledTimes(1)
  })

  it("does not step, or load pages, when the stage shows nothing", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("a")],
      galleryPaging: imagePaging({ at: 1, seq: 1 }, 1),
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
  const cursor = (seq: number) => ({ at: seq, seq })

  it("loads every tab's first matching page and pages on under the same filter", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("a", 3), item("b", 2)],
      galleryPaging: imagePaging(cursor(2)),
      selectedGalleryId: "m1",
    })
    host.listGallery.mockImplementation(async (before, _limit, filter) => {
      if (filter?.category === "video") return page([video("v1", 4)], null, 1)
      if (filter?.category !== "image") return page([])
      return before
        ? page([item("m2", 1)])
        : page([item("m1", 3)], cursor(3), 5)
    })

    const filter = { query: " castle ", favoritesOnly: true }
    const sent = (category: MediaCategory) => ({
      category,
      query: "castle",
      blueprintId: null,
      since: null,
      until: null,
      favoritesOnly: true,
      chat: null,
    })
    await store.getState().setGalleryFilter(filter)
    expect(host.listGallery.mock.calls).toEqual([
      [null, 200, sent("image")],
      [null, 200, sent("video")],
      [null, 200, sent("audio")],
    ])
    expect(ids(store)).toEqual(["v1", "m1"])
    expect(store.getState().galleryFilter).toBe(filter)
    expect(store.getState().galleryPaging).toEqual({
      image: { next: cursor(3), unloaded: 4 },
      video: { next: null, unloaded: 0 },
      audio: { next: null, unloaded: 0 },
    })

    await store.getState().loadMoreGallery()
    expect(host.listGallery).toHaveBeenLastCalledWith(
      cursor(3),
      200,
      sent("image")
    )
    expect(ids(store)).toEqual(["v1", "m1", "m2"])
  })

  it("sends only the tab when nothing is narrowed (blank search included)", async () => {
    const store = createTestStudioStore()
    await store.getState().setGalleryFilter({ query: "   " })
    expect(host.listGallery).toHaveBeenCalledWith(null, 200, imageTab)
  })

  it("keeps only the newest filter's answer when typing outruns the host", async () => {
    const store = createTestStudioStore()
    let slow!: (page: Page) => void
    imageAnswers(new Promise((r) => (slow = r)), page([item("cat", 1)]))

    const first = store.getState().setGalleryFilter({ query: "ca" })
    await store.getState().setGalleryFilter({ query: "cat" })
    slow(page([item("car", 2)], cursor(2)))
    await first
    expect(ids(store)).toEqual(["cat"])
    expect(store.getState().galleryPaging.image.next).toBeNull()
  })

  it("stops paging the old list as soon as the filter changes", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("a", 2)],
      galleryPaging: imagePaging(cursor(2)),
    })
    host.listGallery.mockReturnValue(new Promise(() => {}))
    const filtering = store.getState().setGalleryFilter({ favoritesOnly: true })
    await expect(store.getState().loadMoreGallery()).resolves.toBe(false)
    // Only the new filter's first pages were asked for.
    expect(
      host.listGallery.mock.calls.every(([before]) => before === null)
    ).toBe(true)
    // The new filter's first pages are still on their way; paging didn't wait for them.
    const settled = await Promise.race([
      filtering.then(() => true),
      Promise.resolve(false),
    ])
    expect(settled).toBe(false)
  })

  it("drops an older page that lands after the filter changed", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("a", 2)],
      galleryPaging: imagePaging(cursor(2)),
    })
    let older!: (page: Page) => void
    imageAnswers(
      new Promise((r) => (older = r)),
      page([item("f", 1)], cursor(1))
    )

    const paging = store.getState().loadMoreGallery()
    await store.getState().setGalleryFilter({ favoritesOnly: true })
    older(page([item("old", 1)]))
    await expect(paging).resolves.toBe(false)
    expect(ids(store)).toEqual(["f"])
    expect(store.getState().galleryPaging.image.next).toEqual(cursor(1))
  })

  it("moves the stage to the top match when its image is filtered out", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      gallery: [item("a", 3)],
      selectedGalleryId: "a",
    })
    host.listGallery.mockImplementation(async (_b, _l, filter) =>
      filter?.category === "video"
        ? page([video("v", 5)])
        : filter?.category === "image"
          ? page([item("m", 4)])
          : page([])
    )
    await store.getState().setGalleryFilter({ query: "m" })
    // The top match on this (image) tab, not the video above it.
    expect(store.getState().selectedGalleryId).toBe("m")

    // No match at all: the selection stays for when the filter is cleared.
    host.listGallery.mockImplementation(async () => page([]))
    await store.getState().setGalleryFilter({ query: "zzz" })
    expect(store.getState().selectedGalleryId).toBe("m")
  })

  it("on Chat, moves the selection to the top image match (Chat's rail shows images)", async () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "chat",
      gallery: [item("a", 3)],
      selectedGalleryId: "a",
    })
    host.listGallery.mockImplementation(async (_b, _l, filter) =>
      filter?.category === "video"
        ? page([video("v", 5)])
        : filter?.category === "image"
          ? page([item("m", 4)])
          : page([])
    )
    await store.getState().setGalleryFilter({ query: "m" })
    expect(store.getState().selectedGalleryId).toBe("m")
  })

  it("keeps rows waiting out their Undo window hidden from results", async () => {
    vi.useFakeTimers()
    try {
      const store = createTestStudioStore()
      store.setState({ gallery: [item("a", 2), item("b", 1)] })
      store.getState().handleDeleteGalleryItem("a")
      imageAnswers(page([item("a", 2), item("b", 1)]))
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
    imageAnswers(new Error("db locked"))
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

describe("rescan gallery folder", () => {
  it("reloads the gallery and says how many came back, with or without prompts", async () => {
    const store = createTestStudioStore()
    const filter = { favoritesOnly: true }
    store.setState({ studioTab: "image", galleryFilter: filter })
    host.rescanGalleryFolder.mockResolvedValueOnce({
      added: 3,
      withMetadata: 1,
    })
    imageAnswers(page([item("back", 5), item("kept", 4)], null, 2))

    await store.getState().handleRescanGalleryFolder()
    expect(ids(store)).toEqual(["back", "kept"])
    // Reloaded under the filter the gallery shows.
    expect(store.getState().galleryFilter).toBe(filter)
    expect(host.listGallery).toHaveBeenCalledWith(
      null,
      200,
      expect.objectContaining({ category: "image", favoritesOnly: true })
    )
    expect(notifySuccess).toHaveBeenCalledWith(
      "Added 3 images back to the gallery",
      "2 images had no prompt saved in the file and show without one.",
      "gallery-rescan"
    )

    host.rescanGalleryFolder.mockResolvedValueOnce({
      added: 1,
      withMetadata: 1,
    })
    await store.getState().handleRescanGalleryFolder()
    expect(notifySuccess).toHaveBeenLastCalledWith(
      "Added 1 image back to the gallery",
      "With its prompt and settings.",
      "gallery-rescan"
    )

    host.rescanGalleryFolder.mockResolvedValueOnce({
      added: 2,
      withMetadata: 0,
    })
    await store.getState().handleRescanGalleryFolder()
    expect(notifySuccess).toHaveBeenLastCalledWith(
      "Added 2 images back to the gallery",
      "Their prompts weren't saved in the files, so they show without them.",
      "gallery-rescan"
    )
  })

  it("leaves the gallery alone when nothing was missing", async () => {
    const store = createTestStudioStore()
    store.setState({ gallery: [item("a", 1)] })
    await store.getState().handleRescanGalleryFolder()
    expect(host.listGallery).not.toHaveBeenCalled()
    expect(ids(store)).toEqual(["a"])
    expect(notifyInfo).toHaveBeenCalledWith(
      "Nothing to add",
      "Every image in the gallery folder is already in the gallery.",
      "gallery-rescan"
    )
  })

  it("says so when the rescan fails", async () => {
    const store = createTestStudioStore()
    host.rescanGalleryFolder.mockRejectedValueOnce(new Error("access denied"))
    await store.getState().handleRescanGalleryFolder()
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("access denied"),
      "Couldn't rescan the gallery folder"
    )
    expect(notifySuccess).not.toHaveBeenCalled()
  })
})

describe("the gallery count", () => {
  it("counts the tab's loaded rows plus those still on the host, through deletes and new images", async () => {
    vi.useFakeTimers()
    try {
      const store = createTestStudioStore()
      store.setState({
        studioTab: "image",
        gallery: [item("a", 3), video("v", 2), item("b", 1)],
        galleryPaging: imagePaging({ at: 1, seq: 1 }, 40),
        followLive: false,
      })
      const count = () => selectTabGalleryCount(store.getState())
      expect(count()).toBe(42)

      store.getState().handleDeleteGalleryItem("a")
      expect(count()).toBe(41)
      clickUndo()
      expect(count()).toBe(42)

      store.getState().ingestGalleryItem(item("new", 9))
      expect(count()).toBe(43)
      // Another tab's new image counts there, not here.
      store.getState().ingestGalleryItem(video("clip", 10))
      expect(count()).toBe(43)
      store.setState({ studioTab: "video" })
      expect(count()).toBe(2)
      // No gallery on Settings.
      store.setState({ studioTab: "settings" })
      expect(count()).toBe(0)
    } finally {
      vi.useRealTimers()
    }
  })
})
