import { beforeEach, describe, expect, it, vi } from "vitest"

const host = await vi.hoisted(async () => {
  const { makeJob } = await import("@/test/fixtures")
  return {
    isTauri: vi.fn(() => true),
    generateImages: vi.fn(async () => [makeJob({ id: "style-job" })]),
    saveTempToolImage: vi.fn(async () => "C:/data/prompt-tools/upload_1.png"),
    pasteToolImage: vi.fn(async (): Promise<string | null> => null),
    discardTempToolImage: vi.fn(async () => {}),
    ensureDownload: vi.fn(async () => ({
      status: "queued",
      jobId: "d1",
      message: null,
    })),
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
import { notify, notifyError, notifyInfo } from "@/lib/notify"
import { STYLE_STRENGTH_DEFAULT } from "@/lib/style-reference"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeControlModel } from "@/test/fixtures"

/** A store ready to Generate with Blueprint `bp1` of `arch`. */
function readyStore(arch = "flux") {
  const store = createTestStudioStore()
  store.setState({
    blueprintsLoaded: true,
    blueprints: [
      { id: "bp1", category: "image", modelsReady: 1, modelCount: 1 } as never,
    ],
    selectedId: "bp1",
    detail: { id: "bp1", arch, controls: [] } as never,
    prompt: "a lighthouse",
    jobQueue: [],
    studioTab: "image",
  })
  return store
}

const redux = makeControlModel({
  id: "style-flux-redux",
  name: "Flux Redux",
  kind: "styleReference",
  family: null,
  controlTypes: [],
  styleReference: "fluxRedux",
  filename: null,
  ready: true,
})

function pngFile() {
  return new File([new Uint8Array([137, 80, 78, 71])], "look.png", {
    type: "image/png",
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  host.isTauri.mockReturnValue(true)
})

describe("style reference in the studio store", () => {
  it("sends the picture with a Generate, and nothing without one", async () => {
    const store = readyStore()
    store.setState({ controlModelsCatalog: [redux] })
    expect(store.getState().styleStrength).toBe(STYLE_STRENGTH_DEFAULT)
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.not.objectContaining({ styleReference: expect.anything() }),
      1
    )

    store
      .getState()
      .setStyleImage({ path: "C:/gallery/look.png", sourceId: "g1" })
    store.getState().setStyleStrength(0.93)
    expect(store.getState().styleStrength).toBe(0.95)
    await store.getState().handleGenerate()
    // Flux.1 runs Redux or USO: the request names which.
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        styleReference: {
          path: "C:/gallery/look.png",
          strength: 0.95,
          method: "fluxRedux",
        },
      }),
      1
    )
  })

  it("runs the way picked, and asks for that way's models", async () => {
    const store = readyStore()
    const uso = makeControlModel({
      ...redux,
      id: "style-flux-uso",
      name: "USO",
      styleReference: "fluxUso",
      ready: false,
    })
    store.setState({ controlModelsCatalog: [redux, uso] })
    expect(store.getState().styleMethod).toBeNull()
    store
      .getState()
      .setStyleImage({ path: "C:/gallery/look.png", sourceId: "g1" })
    store.getState().setStyleMethod("fluxUso")
    await store.getState().handleGenerate()
    // Redux is installed, but USO is what runs.
    expect(host.generateImages).not.toHaveBeenCalled()
    expect(vi.mocked(notify).mock.lastCall?.[0]).toMatchObject({
      title: "Download the style models first",
      description: "The style reference needs USO.",
    })
    store.setState({ controlModelsCatalog: [redux, { ...uso, ready: true }] })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        styleReference: expect.objectContaining({ method: "fluxUso" }),
      }),
      1
    )
  })

  it("leaves the picture out where the arch takes none", async () => {
    const store = readyStore("z-image")
    store
      .getState()
      .setStyleImage({ path: "C:/gallery/look.png", sourceId: "g1" })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.not.objectContaining({ styleReference: expect.anything() }),
      1
    )
  })

  it("offers to download the style models before a Generate that needs them", async () => {
    const store = readyStore()
    store.setState({ controlModelsCatalog: [{ ...redux, ready: false }] })
    store
      .getState()
      .setStyleImage({ path: "C:/gallery/look.png", sourceId: "g1" })
    await store.getState().handleGenerate()
    expect(host.generateImages).not.toHaveBeenCalled()
    expect(store.getState().advancedOpen).toBe(true)
    const toast = vi.mocked(notify).mock.lastCall?.[0]
    expect(toast).toMatchObject({
      id: "generate",
      title: "Download the style models first",
      description: "The style reference needs Flux Redux.",
    })
    toast?.action?.onClick?.()
    // The token and terms gates check first (this row has no gated files).
    await vi.waitFor(() =>
      expect(host.ensureDownload).toHaveBeenCalledWith({
        kind: "control-model",
        id: "style-flux-redux",
      })
    )
  })

  it("saves a dropped picture, refusing files it can't use, and deletes only uploads", async () => {
    const store = readyStore()
    await store.getState().handleStyleImageFile(pngFile())
    expect(store.getState().styleImage).toEqual({
      path: "C:/data/prompt-tools/upload_1.png",
      sourceId: null,
    })
    await store
      .getState()
      .handleStyleImageFile(new File(["x"], "a.heic", { type: "image/heic" }))
    expect(notifyError).toHaveBeenCalledWith(
      expect.any(String),
      "Can't use that picture",
      "style-image"
    )
    host.saveTempToolImage.mockRejectedValueOnce(new Error("too big"))
    await store.getState().handleStyleImageFile(pngFile())
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Can't use that picture",
      { id: "style-image" }
    )

    // The upload is let go of: deleted. A gallery image never is.
    store
      .getState()
      .setStyleImage({ path: "C:/gallery/look.png", sourceId: "g1" })
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/data/prompt-tools/upload_1.png"
    )
    store.getState().setStyleImage(null)
    expect(host.discardTempToolImage).toHaveBeenCalledTimes(1)

    host.isTauri.mockReturnValue(false)
    await store.getState().handleStyleImageFile(pngFile())
    expect(notifyInfo).toHaveBeenCalledWith(
      "Desktop app only",
      expect.any(String),
      "style-image"
    )
  })

  it("takes the look of a pasted image from the clipboard, and says when there is none", async () => {
    const store = readyStore()
    host.pasteToolImage.mockResolvedValueOnce(
      "C:/data/prompt-tools/upload_p.png"
    )
    await store.getState().handleStyleImagePaste()
    expect(store.getState().styleImage).toEqual({
      path: "C:/data/prompt-tools/upload_p.png",
      sourceId: null,
    })

    // No image on the clipboard: said, and the image is kept.
    await store.getState().handleStyleImagePaste()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Nothing to paste",
      "No image on the clipboard. Copy an image first.",
      "style-image"
    )
    expect(store.getState().styleImage?.path).toBe(
      "C:/data/prompt-tools/upload_p.png"
    )

    // A copied file it can't use (or a clipboard it can't read): the host's
    // error, said in plain words.
    const error = new Error("That file isn't a PNG, JPEG or WebP image.")
    host.pasteToolImage.mockRejectedValueOnce(error)
    await store.getState().handleStyleImagePaste()
    expect(notifyHostError).toHaveBeenLastCalledWith(
      error,
      "Can't use that picture",
      {
        id: "style-image",
      }
    )
    expect(store.getState().styleImage?.path).toBe(
      "C:/data/prompt-tools/upload_p.png"
    )

    // The browser preview has no clipboard to read.
    host.isTauri.mockReturnValue(false)
    await store.getState().handleStyleImagePaste()
    expect(host.pasteToolImage).toHaveBeenCalledTimes(3)
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Desktop app only",
      expect.any(String),
      "style-image"
    )
  })
})
