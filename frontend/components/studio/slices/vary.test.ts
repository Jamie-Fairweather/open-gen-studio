import { beforeEach, describe, expect, it, vi } from "vitest"

const host = await vi.hoisted(async () => {
  const { makeJob } = await import("@/test/fixtures")
  return {
    isTauri: vi.fn(() => true),
    generateImages: vi.fn(async () => [makeJob({ id: "vary-job" })]),
    saveTempToolImage: vi.fn(async () => "C:/data/prompt-tools/upload_1.png"),
    pasteToolImage: vi.fn(async (): Promise<string | null> => null),
    discardTempToolImage: vi.fn(async () => {}),
    parseGalleryRecipe: vi.fn((): unknown => null),
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host as never)
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("./session-persist", () => ({
  flushPersistImageSession: vi.fn(),
  schedulePersistImageSession: vi.fn(),
}))

import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifyInfo, notifySuccess } from "@/lib/notify"
import { IMG2IMG_DENOISE_DEFAULT } from "@/lib/vary"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeGalleryItem, makeGalleryRecipe } from "@/test/fixtures"
import { bindStudioRouter } from "../studio-router"

const push = vi.fn()

/** A store ready to Generate with Blueprint `bp1` (detail as given). */
function readyStore(detail: Record<string, unknown> = {}) {
  const store = createTestStudioStore()
  store.setState({
    blueprintsLoaded: true,
    blueprints: [
      { id: "bp1", category: "image", modelsReady: 1, modelCount: 1 } as never,
    ],
    selectedId: "bp1",
    detail: { id: "bp1", arch: "sdxl", controls: [], ...detail } as never,
    prompt: "a red fox",
    jobQueue: [],
    studioTab: "image",
  })
  return store
}

function pngFile(name = "photo.png") {
  return new File([new Uint8Array([137, 80, 78, 71])], name, {
    type: "image/png",
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  host.isTauri.mockReturnValue(true)
  bindStudioRouter({ push })
})

describe("Vary in the studio store", () => {
  it("sends the start image and strength with a Generate, and nothing without one", async () => {
    const store = readyStore()
    expect(store.getState().varyStrength).toBe(IMG2IMG_DENOISE_DEFAULT)

    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.not.objectContaining({ img2img: expect.anything() }),
      1
    )

    store.getState().setStartImage({
      path: "C:/gallery/fox.png",
      sourceId: "g1",
      fitted: true,
    })
    store.getState().setVaryStrength(0.333)
    expect(store.getState().varyStrength).toBe(0.35)
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        prompt: "a red fox",
        img2img: { path: "C:/gallery/fox.png", denoise: 0.35, sourceId: "g1" },
      }),
      1
    )

    // Off the Image tab, nothing varies.
    store.setState({ studioTab: "video" })
    store.getState().setVaryStrength(5)
    expect(store.getState().varyStrength).toBe(1)
  })

  it("sends the start image to edit in Edit mode, only on a Blueprint that can edit", async () => {
    const store = readyStore({ arch: "flux2" })
    store.getState().setStartImage({
      path: "C:/gallery/sky.png",
      sourceId: "g1",
      fitted: true,
      maskPath: "C:/data/prompt-tools/upload_mask.png",
    })
    store.getState().setEditMode(true)
    store.getState().setPrompt("make the sky purple")
    await store.getState().handleGenerate()
    // No strength, mask or outpaint: the prompt says what changes.
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        prompt: "make the sky purple",
        img2img: { path: "C:/gallery/sky.png", edit: true, sourceId: "g1" },
      }),
      1
    )

    // An edit needs its words, unlike a Vary.
    store.getState().setPrompt("  ")
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalledTimes(1)
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Prompt required",
      expect.stringContaining("make the sky purple"),
      "generate"
    )

    // A Blueprint whose arch can't edit varies the picture instead.
    store.setState({
      detail: { id: "bp1", arch: "sdxl", controls: [] } as never,
      prompt: "a red fox",
    })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        img2img: expect.not.objectContaining({ edit: true }),
      }),
      1
    )
  })

  it("asks for an image before an img2img Blueprint generates", async () => {
    const store = readyStore({ flowType: "img2img" })
    await store.getState().handleGenerate()
    expect(host.generateImages).not.toHaveBeenCalled()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Pick an image first",
      expect.any(String),
      "generate"
    )

    store.getState().setStartImage({
      path: "C:/gallery/fox.png",
      sourceId: "g1",
      fitted: true,
    })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalledTimes(1)
  })

  it("saves a dropped image and starts from it, refusing files it can't use", async () => {
    const store = readyStore()
    await store.getState().handleStartImageFile(pngFile())
    expect(host.saveTempToolImage).toHaveBeenCalledWith(expect.any(Uint8Array))
    expect(store.getState().startImage).toEqual({
      path: "C:/data/prompt-tools/upload_1.png",
      sourceId: null,
      fitted: false,
    })

    // Not an image the host takes: said now, nothing saved.
    await store
      .getState()
      .handleStartImageFile(new File(["x"], "a.heic", { type: "image/heic" }))
    expect(notifyError).toHaveBeenCalledWith(
      expect.any(String),
      "Can't start from that image",
      "start-image"
    )
    expect(host.saveTempToolImage).toHaveBeenCalledTimes(1)

    host.saveTempToolImage.mockRejectedValueOnce(new Error("too big"))
    await store.getState().handleStartImageFile(pngFile())
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Can't start from that image",
      { id: "start-image" }
    )

    // The browser preview has no host to save it to.
    host.isTauri.mockReturnValue(false)
    await store.getState().handleStartImageFile(pngFile())
    expect(host.saveTempToolImage).toHaveBeenCalledTimes(2)
  })

  it("deletes a dropped image it lets go of, never a gallery image", () => {
    const store = readyStore()
    const upload = {
      path: "C:/data/prompt-tools/upload_1.png",
      sourceId: null,
      fitted: false,
    }
    store.getState().setStartImage(upload)
    store.getState().setStartImage({
      path: "C:/gallery/fox.png",
      sourceId: "g1",
      fitted: false,
    })
    expect(host.discardTempToolImage).toHaveBeenCalledWith(upload.path)

    store.getState().setStartImage(null)
    expect(host.discardTempToolImage).toHaveBeenCalledTimes(1)
  })

  it("matches the size's shape to the start image once", () => {
    const store = readyStore()
    store.getState().applySize("1:1", 1024)
    store.getState().setStartImage({
      path: "C:/a.png",
      sourceId: null,
      fitted: false,
    })

    // Another image's size (a late load) changes nothing.
    store.getState().fitSizeToStartImage("C:/other.png", 1920, 1080)
    expect(store.getState().aspectId).toBe("1:1")

    store.getState().fitSizeToStartImage("C:/a.png", 1920, 1080)
    expect(store.getState().aspectId).toBe("16:9")
    expect(store.getState().sideLength).toBe(1024)
    expect(store.getState().startImage?.fitted).toBe(true)

    // After that the user's pick stays.
    store.getState().applySize("1:1", 1024)
    store.getState().fitSizeToStartImage("C:/a.png", 1920, 1080)
    expect(store.getState().aspectId).toBe("1:1")
  })

  it("varies a gallery image with its prompt and shape", () => {
    const store = readyStore()
    store.getState().setPrompt("")
    host.parseGalleryRecipe.mockReturnValue(
      makeGalleryRecipe({
        prompt: "a fox at dusk",
        values: { width: 832, height: 1216 },
      })
    )
    const item = makeGalleryItem({ id: "g7", path: "C:/gallery/g7.png" })
    store.getState().setEditMode(true)
    store.getState().handleVaryGalleryImage(item)

    // Vary was asked for, so Edit mode goes off.
    expect(store.getState().editMode).toBe(false)
    expect(push).toHaveBeenCalledWith("/image")
    expect(store.getState().startImage).toEqual({
      path: "C:/gallery/g7.png",
      sourceId: "g7",
      fitted: true,
    })
    expect(store.getState().aspectId).toBe("2:3")
    expect(store.getState().prompt).toBe("a fox at dusk")
    expect(notifySuccess).toHaveBeenCalledWith(
      "Varying this image",
      expect.any(String),
      "reuse"
    )

    // No stored size or prompt: the prompt stays, the shape waits for the picture.
    host.parseGalleryRecipe.mockReturnValue(null)
    store.getState().setPrompt("keep me")
    store
      .getState()
      .handleVaryGalleryImage(makeGalleryItem({ id: "g8", path: "C:/g8.png" }))
    expect(store.getState().startImage?.fitted).toBe(false)
    expect(store.getState().prompt).toBe("keep me")

    // Videos don't vary.
    store.getState().handleVaryGalleryImage(
      makeGalleryItem({
        id: "v1",
        path: "C:/gallery/video.mp4",
        category: "video",
      })
    )
    expect(store.getState().startImage?.path).toBe("C:/g8.png")
  })

  it("edits a gallery image in one step: start image, Edit mode, prompt kept", async () => {
    const store = readyStore({ arch: "flux2" })
    store.getState().setPrompt("make the sky purple")
    host.parseGalleryRecipe.mockReturnValue(
      makeGalleryRecipe({
        prompt: "a fox at dusk",
        values: { width: 832, height: 1216 },
      })
    )
    const item = makeGalleryItem({ id: "g7", path: "C:/gallery/g7.png" })
    store.getState().handleEditGalleryImage(item)

    expect(store.getState().editMode).toBe(true)
    expect(store.getState().startImage).toEqual({
      path: "C:/gallery/g7.png",
      sourceId: "g7",
      fitted: true,
    })
    // An edit's prompt says what to change: the picture's own prompt isn't loaded.
    expect(store.getState().prompt).toBe("make the sky purple")
    expect(store.getState().selectedId).toBe("bp1")
    expect(notifySuccess).toHaveBeenCalledWith(
      "Editing this image",
      expect.any(String),
      "reuse"
    )
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        img2img: expect.objectContaining({
          path: "C:/gallery/g7.png",
          edit: true,
        }),
      }),
      1
    )
  })

  it("switches to the edit Blueprint picked when this one can't edit", () => {
    const store = readyStore()
    store.setState({ studioTab: "video" })
    const item = makeGalleryItem({ id: "g7", path: "C:/gallery/g7.png" })
    store.getState().handleEditGalleryImage(item, "klein")
    expect(store.getState().selectedId).toBe("klein")
    expect(push).toHaveBeenCalledWith("/image")
    expect(store.getState().editMode).toBe(true)
    expect(store.getState().startImage?.sourceId).toBe("g7")

    // A video can't be edited: nothing changes.
    store.getState().setEditMode(false)
    store
      .getState()
      .handleEditGalleryImage(
        makeGalleryItem({ id: "v1", path: "C:/v.mp4", category: "video" }),
        "other"
      )
    expect(store.getState().selectedId).toBe("klein")
    expect(store.getState().editMode).toBe(false)
  })

  it("starts from a pasted image from the clipboard, and says when there is none", async () => {
    const store = readyStore()
    host.pasteToolImage.mockResolvedValueOnce(
      "C:/data/prompt-tools/upload_p.png"
    )
    await store.getState().handleStartImagePaste()
    expect(store.getState().startImage).toEqual({
      path: "C:/data/prompt-tools/upload_p.png",
      sourceId: null,
      fitted: false,
    })

    // No image on the clipboard: said, and the image is kept.
    await store.getState().handleStartImagePaste()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Nothing to paste",
      "No image on the clipboard. Copy an image first.",
      "start-image"
    )
    expect(store.getState().startImage?.path).toBe(
      "C:/data/prompt-tools/upload_p.png"
    )

    // A copied file it can't use (or a clipboard it can't read): the host's
    // error, said in plain words.
    const error = new Error("That file isn't a PNG, JPEG or WebP image.")
    host.pasteToolImage.mockRejectedValueOnce(error)
    await store.getState().handleStartImagePaste()
    expect(notifyHostError).toHaveBeenLastCalledWith(
      error,
      "Can't start from that image",
      {
        id: "start-image",
      }
    )
    expect(store.getState().startImage?.path).toBe(
      "C:/data/prompt-tools/upload_p.png"
    )

    // The browser preview has no clipboard to read.
    host.isTauri.mockReturnValue(false)
    await store.getState().handleStartImagePaste()
    expect(host.pasteToolImage).toHaveBeenCalledTimes(3)
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Desktop app only",
      expect.any(String),
      "start-image"
    )
  })
})
