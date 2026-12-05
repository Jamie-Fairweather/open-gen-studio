import { beforeEach, describe, expect, it, vi } from "vitest"

const host = await vi.hoisted(async () => {
  const { makeJob } = await import("@/test/fixtures")
  return {
    isTauri: vi.fn(() => true),
    generateImages: vi.fn(async () => [makeJob({ id: "inpaint-job" })]),
    saveTempToolImage: vi.fn(
      async () => "C:/data/prompt-tools/upload_mask.png"
    ),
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

const persist = vi.hoisted(() => ({
  flushPersistImageSession: vi.fn(),
  schedulePersistImageSession: vi.fn(),
}))
vi.mock("./session-persist", () => persist)

import { notifyHostError } from "@/lib/host-error"
import { notifyInfo } from "@/lib/notify"
import { NO_OUTPAINT } from "@/lib/inpaint"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeGalleryItem, makeGalleryRecipe } from "@/test/fixtures"
import { bindStudioRouter } from "../studio-router"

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

const fox = { path: "C:/gallery/fox.png", sourceId: "g1", fitted: true }
const maskPng = new Uint8Array([137, 80, 78, 71])

beforeEach(() => {
  vi.clearAllMocks()
  host.isTauri.mockReturnValue(true)
  host.saveTempToolImage.mockResolvedValue(
    "C:/data/prompt-tools/upload_mask.png"
  )
  bindStudioRouter({ push: vi.fn() })
})

describe("Inpaint in the studio store", () => {
  it("saves a painted mask on the start image and sends it with a Generate", async () => {
    const store = readyStore()
    store.getState().setStartImage(fox)
    store.getState().setVaryStrength(0.4)

    await store.getState().applyInpaint({
      mask: maskPng,
      outpaint: null,
      imageSize: { width: 1024, height: 1024 },
    })
    expect(host.saveTempToolImage).toHaveBeenCalledWith(maskPng)
    expect(store.getState().startImage).toMatchObject({
      path: "C:/gallery/fox.png",
      maskPath: "C:/data/prompt-tools/upload_mask.png",
      outpaint: null,
    })
    // The first mask repaints its area afresh.
    expect(store.getState().varyStrength).toBe(1)
    expect(persist.schedulePersistImageSession).toHaveBeenCalled()

    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        img2img: {
          path: "C:/gallery/fox.png",
          denoise: 1,
          sourceId: "g1",
          maskPath: "C:/data/prompt-tools/upload_mask.png",
        },
      }),
      1
    )

    // A later edit keeps the strength the user picked.
    store.getState().setVaryStrength(0.7)
    await store.getState().applyInpaint({
      outpaint: null,
      imageSize: { width: 1024, height: 1024 },
    })
    expect(store.getState().varyStrength).toBe(0.7)
    expect(host.saveTempToolImage).toHaveBeenCalledTimes(1)
  })

  it("grows the canvas and matches the size's shape to it, and back", async () => {
    const store = readyStore()
    store.getState().setStartImage(fox)
    store.getState().applySize("1:1", 1024)

    await store.getState().applyInpaint({
      outpaint: { ...NO_OUTPAINT, right: 512 },
      imageSize: { width: 1024, height: 1024 },
    })
    expect(store.getState().startImage?.outpaint).toEqual({
      ...NO_OUTPAINT,
      right: 512,
    })
    // 1536 x 1024.
    expect(store.getState().aspectId).toBe("3:2")
    expect(store.getState().varyStrength).toBe(1)

    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        img2img: expect.objectContaining({
          outpaint: {
            left: 0,
            top: 0,
            right: 512,
            bottom: 0,
            feathering: 40,
            edgeFill: "mirror",
          },
        }),
      }),
      1
    )

    // Without the outpaint, the size follows the picture again.
    await store.getState().applyInpaint({
      outpaint: null,
      imageSize: { width: 1024, height: 1024 },
    })
    expect(store.getState().startImage?.outpaint).toBeNull()
    expect(store.getState().aspectId).toBe("1:1")
  })

  it("deletes a mask it lets go of, and keeps a gallery image", async () => {
    const store = readyStore()
    store.getState().setStartImage(fox)
    await store.getState().applyInpaint({
      mask: maskPng,
      outpaint: null,
      imageSize: null,
    })
    host.saveTempToolImage.mockResolvedValueOnce(
      "C:/data/prompt-tools/upload_mask2.png"
    )
    await store.getState().applyInpaint({
      mask: maskPng,
      outpaint: null,
      imageSize: null,
    })
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/data/prompt-tools/upload_mask.png"
    )

    // Cleared in the editor: the mask goes, and the job is a plain Vary again.
    await store.getState().applyInpaint({
      mask: null,
      outpaint: null,
      imageSize: null,
    })
    expect(store.getState().startImage?.maskPath).toBeNull()
    expect(host.discardTempToolImage).toHaveBeenLastCalledWith(
      "C:/data/prompt-tools/upload_mask2.png"
    )

    // Removing the start image takes its mask with it, never the gallery image.
    await store.getState().applyInpaint({
      mask: maskPng,
      outpaint: null,
      imageSize: null,
    })
    host.discardTempToolImage.mockClear()
    store.getState().setStartImage(null)
    expect(host.discardTempToolImage).toHaveBeenCalledTimes(1)
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/data/prompt-tools/upload_mask.png"
    )
  })

  it("says when the mask can't be saved, and drops a mask painted over an image since changed", async () => {
    const store = readyStore()
    store.getState().setStartImage(fox)
    host.saveTempToolImage.mockRejectedValueOnce(new Error("disk full"))
    await store.getState().applyInpaint({
      mask: maskPng,
      outpaint: null,
      imageSize: null,
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't save the mask",
      expect.anything()
    )
    expect(store.getState().startImage?.maskPath).toBeUndefined()

    let release: (path: string) => void = () => {}
    host.saveTempToolImage.mockImplementationOnce(
      () => new Promise<string>((resolve) => (release = resolve))
    )
    const pending = store.getState().applyInpaint({
      mask: maskPng,
      outpaint: null,
      imageSize: null,
    })
    store.getState().setStartImage({
      path: "C:/gallery/cat.png",
      sourceId: "g2",
      fitted: true,
    })
    release("C:/data/prompt-tools/upload_late.png")
    await pending
    expect(store.getState().startImage?.maskPath).toBeUndefined()
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/data/prompt-tools/upload_late.png"
    )
  })

  it("only opens the editor over a start image, and closes it when the image goes", () => {
    const store = readyStore()
    store.getState().setInpaintEditorOpen(true)
    expect(store.getState().inpaintEditorOpen).toBe(false)
    store.getState().setStartImage(fox)
    store.getState().setInpaintEditorOpen(true)
    expect(store.getState().inpaintEditorOpen).toBe(true)
    store.getState().setStartImage(null)
    expect(store.getState().inpaintEditorOpen).toBe(false)
  })

  it("does nothing with a mask applied after the start image is gone", async () => {
    const store = readyStore()
    await store.getState().applyInpaint({
      mask: maskPng,
      outpaint: { ...NO_OUTPAINT, right: 256 },
      imageSize: { width: 512, height: 512 },
    })
    expect(host.saveTempToolImage).not.toHaveBeenCalled()
    expect(store.getState().startImage).toBeNull()
  })

  it("stays quiet when an upload or mask it lets go of can't be deleted", async () => {
    const store = readyStore()
    const dropped = {
      path: "C:/data/prompt-tools/upload_1.png",
      sourceId: null,
      fitted: true,
    }
    store.getState().setStartImage(dropped)
    await store.getState().applyInpaint({
      mask: maskPng,
      outpaint: null,
      imageSize: null,
    })

    // Both files are locked; each is swept at the next launch instead.
    host.discardTempToolImage
      .mockRejectedValueOnce(new Error("locked"))
      .mockRejectedValueOnce(new Error("locked"))
    store.getState().setStartImage(fox)
    await vi.waitFor(() =>
      expect(host.discardTempToolImage).toHaveBeenCalledTimes(2)
    )
    expect(host.discardTempToolImage).toHaveBeenCalledWith(dropped.path)
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/data/prompt-tools/upload_mask.png"
    )
    expect(store.getState().startImage).toEqual(fox)
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("asks for a mask before an inpaint Blueprint generates", async () => {
    const store = readyStore({ flowType: "inpaint" })
    await store.getState().handleGenerate()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Pick an image first",
      expect.any(String),
      "generate"
    )

    store.getState().setStartImage(fox)
    await store.getState().handleGenerate()
    expect(host.generateImages).not.toHaveBeenCalled()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Paint where to change",
      expect.any(String),
      "generate"
    )
    expect(store.getState().inpaintEditorOpen).toBe(true)

    await store.getState().applyInpaint({
      mask: maskPng,
      outpaint: null,
      imageSize: null,
    })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalledTimes(1)
  })

  it("inpaints a gallery image from the image viewer", () => {
    const store = readyStore()
    const item = makeGalleryItem({ id: "g9", path: "C:/gallery/owl.png" })
    host.parseGalleryRecipe.mockReturnValue(
      makeGalleryRecipe({
        prompt: "an owl",
        values: { width: 832, height: 1216 },
      })
    )
    store.getState().handleInpaintGalleryImage(item)
    expect(store.getState().startImage).toMatchObject({
      path: "C:/gallery/owl.png",
      sourceId: "g9",
    })
    expect(store.getState().prompt).toBe("an owl")
    expect(store.getState().inpaintEditorOpen).toBe(true)
  })

  it("keeps the mask and outpaint when the viewer inpaints the start image again", async () => {
    const store = readyStore()
    const item = makeGalleryItem({ id: "g1", path: "C:/gallery/fox.png" })
    store.getState().setStartImage(fox)
    await store.getState().applyInpaint({
      mask: maskPng,
      outpaint: { ...NO_OUTPAINT, right: 512 },
      imageSize: { width: 1024, height: 1024 },
    })
    store.getState().setInpaintEditorOpen(false)
    store.getState().setPrompt("my own words")

    store.getState().handleInpaintGalleryImage(item)
    expect(store.getState().startImage).toMatchObject({
      path: "C:/gallery/fox.png",
      sourceId: "g1",
      maskPath: "C:/data/prompt-tools/upload_mask.png",
      outpaint: { ...NO_OUTPAINT, right: 512 },
    })
    expect(store.getState().aspectId).toBe("3:2")
    expect(store.getState().prompt).toBe("my own words")
    expect(store.getState().inpaintEditorOpen).toBe(true)
    expect(host.discardTempToolImage).not.toHaveBeenCalled()

    // Another image starts afresh, and its mask is let go of.
    store
      .getState()
      .handleInpaintGalleryImage(
        makeGalleryItem({ id: "g2", path: "C:/gallery/owl.png" })
      )
    expect(store.getState().startImage?.maskPath).toBeUndefined()
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/data/prompt-tools/upload_mask.png"
    )
  })
})
