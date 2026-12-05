import { beforeEach, describe, expect, it, vi } from "vitest"

const host = await vi.hoisted(async () => {
  const { makeJob } = await import("@/test/fixtures")
  return {
    isTauri: vi.fn(() => true),
    generateImages: vi.fn(async () => [makeJob({ id: "cn-job" })]),
    saveTempToolImage: vi.fn(async () => "C:/data/prompt-tools/upload_1.png"),
    pasteToolImage: vi.fn(async (): Promise<string | null> => null),
    discardTempToolImage: vi.fn(async () => {}),
    listModelFiles: vi.fn(async () => [
      { relativePath: "controlnet/union.safetensors", bytes: 1 },
      { relativePath: "controlnet/depth.safetensors", bytes: 1 },
      { relativePath: "loras/style.safetensors", bytes: 1 },
    ]),
    openModelsDir: vi.fn(async () => "C:/models"),
    listControlModels: vi.fn(async (): Promise<unknown[]> => []),
    ensureDownload: vi.fn(
      async (): Promise<{
        status: string
        jobId: string | null
        message: string | null
      }> => ({ status: "queued", jobId: "d1", message: null })
    ),
    uninstallCatalogRow: vi.fn(async () => ({ removed: 0, failed: [] })),
    listCustomNodes: vi.fn(async (): Promise<unknown[]> => []),
    providerTokenStatus: vi.fn(async () => ({
      huggingface: false,
      civitai: false,
      huggingfaceEnvVar: null as string | null,
      civitaiEnvVar: null,
      huggingfaceError: null,
      civitaiError: null,
    })),
    setProviderToken: vi.fn(async () => "verified"),
    checkHfAccess: vi.fn(async (urls: string[]): Promise<string[]> =>
      urls.map(() => "unknown")
    ),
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

import { CONTROLNET_STRENGTH_DEFAULT } from "@/lib/controlnet"
import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifyInfo, notifySuccess } from "@/lib/notify"
import { createTestStudioStore } from "@/test/create-test-store"
import { selectControlModel } from "../selectors"
import { makeControlModel, makeGalleryItem } from "@/test/fixtures"

/** A store ready to Generate with Blueprint `bp1` of `arch`. */
function readyStore(arch = "sdxl") {
  const store = createTestStudioStore()
  store.setState({
    blueprintsLoaded: true,
    blueprints: [
      { id: "bp1", category: "image", modelsReady: 1, modelCount: 1 } as never,
    ],
    selectedId: "bp1",
    detail: { id: "bp1", arch, controls: [] } as never,
    prompt: "a dancer",
    jobQueue: [],
    studioTab: "image",
  })
  return store
}

function pngFile(name = "pose.png") {
  return new File([new Uint8Array([137, 80, 78, 71])], name, {
    type: "image/png",
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  host.isTauri.mockReturnValue(true)
})

describe("ControlNet in the studio store", () => {
  it("lists the installed models, keeping a hand pick while it is there", async () => {
    const store = readyStore()
    expect(store.getState().controlNetModels).toBeNull()
    await store.getState().loadControlNetModels()
    expect(store.getState().controlNetModels).toEqual([
      "depth.safetensors",
      "union.safetensors",
    ])
    // Neither is a catalog file: the user's own are never picked for them.
    expect(selectControlModel(store.getState())).toBe("")

    store.getState().setControlModel("union.safetensors")
    await store.getState().loadControlNetModels()
    expect(selectControlModel(store.getState())).toBe("union.safetensors")

    // The picked file is gone: nothing left that the catalog says fits.
    host.listModelFiles.mockResolvedValueOnce([
      { relativePath: "controlnet/depth.safetensors", bytes: 1 },
    ])
    await store.getState().loadControlNetModels()
    expect(selectControlModel(store.getState())).toBe("")

    host.listModelFiles.mockResolvedValueOnce([])
    await store.getState().loadControlNetModels()
    expect(selectControlModel(store.getState())).toBe("")

    host.listModelFiles.mockRejectedValueOnce(new Error("disk"))
    await store.getState().loadControlNetModels()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't list the ControlNet models",
      { id: "control-image" }
    )
    // The last list stays; a first listing that fails stops "looking".
    expect(store.getState().controlNetModels).toEqual([])
    const fresh = readyStore()
    host.listModelFiles.mockRejectedValueOnce(new Error("disk"))
    await fresh.getState().loadControlNetModels()
    expect(fresh.getState().controlNetModels).toEqual([])
    // Named as this folder's list, so the rail stops looking rather than
    // waiting on a list that never lands.
    expect(fresh.getState().controlNetModelsDir).toBe("controlnet")

    // The browser preview has no models folder.
    host.isTauri.mockReturnValue(false)
    await store.getState().loadControlNetModels()
    expect(store.getState().controlNetModels).toEqual([])
  })

  it("lists a Z-Image Blueprint's Fun ControlNets from model_patches", async () => {
    const files = [
      { relativePath: "controlnet/union.safetensors", bytes: 1 },
      { relativePath: "model_patches/fun-union.safetensors", bytes: 1 },
    ]
    host.listModelFiles
      .mockResolvedValueOnce(files)
      .mockResolvedValueOnce(files)
    const store = readyStore("z-image")
    store.setState({
      controlModelsCatalog: [
        makeControlModel({ id: "sdxl-union-promax" }),
        makeControlModel({
          id: "z-image-turbo-fun-union-lite",
          family: "z-image",
          filename: "fun-union.safetensors",
        }),
      ],
    })
    store.getState().setControlModel("union.safetensors")
    await store.getState().loadControlNetModels()
    expect(store.getState().controlNetModelsDir).toBe("model_patches")
    expect(store.getState().controlNetModels).toEqual(["fun-union.safetensors"])
    // The SDXL pick is not a Z-Image ControlNet: Z-Image's own instead.
    expect(selectControlModel(store.getState())).toBe("fun-union.safetensors")
    // Any other arch reads the shared `controlnet` folder.
    const sdxl = readyStore()
    await sdxl.getState().loadControlNetModels()
    expect(sdxl.getState().controlNetModelsDir).toBe("controlnet")
    expect(sdxl.getState().controlNetModels).toEqual(["union.safetensors"])
    // A Z-Image Blueprint picked next whose listing fails: none of the
    // `controlnet` folder's files are offered as its ControlNets.
    sdxl.setState({
      detail: { id: "bp1", arch: "z-image", controls: [] } as never,
    })
    host.listModelFiles.mockRejectedValueOnce(new Error("disk"))
    await sdxl.getState().loadControlNetModels()
    expect(sdxl.getState().controlNetModelsDir).toBe("model_patches")
    expect(sdxl.getState().controlNetModels).toEqual([])
  })

  it("sends the control image with a Generate, and nothing without one", async () => {
    const store = readyStore()
    expect(store.getState().controlStrength).toBe(CONTROLNET_STRENGTH_DEFAULT)
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.not.objectContaining({ controlnet: expect.anything() }),
      1
    )

    await store.getState().loadControlNetModels()
    await store.getState().handleControlImageFile(pngFile())
    store.getState().setControlType("pose")
    store.getState().setControlModel("union.safetensors")
    store.getState().setControlStrength(1.333)
    expect(store.getState().controlStrength).toBe(1.35)
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        prompt: "a dancer",
        controlnet: {
          path: "C:/data/prompt-tools/upload_1.png",
          controlType: "pose",
          model: "union.safetensors",
          strength: 1.35,
        },
      }),
      1
    )
  })

  it("asks for a model before a control image can be sent", async () => {
    const store = readyStore()
    store.getState().setControlImage({ path: "C:/uploads/upload_2.png" })
    await store.getState().handleGenerate()
    expect(host.generateImages).not.toHaveBeenCalled()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Pick a ControlNet model",
      expect.any(String),
      "generate"
    )
    expect(store.getState().advancedOpen).toBe(true)

    store.getState().setControlModel("depth.safetensors")
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalledTimes(1)
  })

  it("defaults to the family's catalog ControlNet, never another family's file", async () => {
    host.listModelFiles.mockResolvedValueOnce([
      // Sorts first: a retired SD 3.5 file the catalog no longer knows.
      { relativePath: "controlnet/sd3.5_canny.safetensors", bytes: 1 },
      { relativePath: "controlnet/sd15_canny.safetensors", bytes: 1 },
      { relativePath: "controlnet/xinsir-union.safetensors", bytes: 1 },
    ])
    const store = readyStore()
    store.setState({
      controlModelsCatalog: [
        makeControlModel({
          id: "sd15-canny",
          family: "sd15",
          filename: "sd15_canny.safetensors",
        }),
        makeControlModel({
          id: "sdxl-union-promax",
          controlTypes: ["canny", "depth", "pose"],
          filename: "xinsir-union.safetensors",
        }),
        makeControlModel({
          id: "flux-canny",
          family: "flux",
          filename: "flux-canny.safetensors",
        }),
      ],
    })
    await store.getState().loadControlNetModels()
    store.getState().setControlImage({ path: "C:/uploads/upload_2.png" })
    expect(selectControlModel(store.getState())).toBe(
      "xinsir-union.safetensors"
    )
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        controlnet: expect.objectContaining({
          model: "xinsir-union.safetensors",
        }),
      }),
      1
    )

    const switchTo = (arch: string) =>
      store.setState({ detail: { id: "bp1", arch, controls: [] } as never })

    // An SD 1.5 Blueprint: its own file, not SDXL's.
    switchTo("sd15")
    expect(selectControlModel(store.getState())).toBe("sd15_canny.safetensors")

    // The user's own file, picked by hand on SDXL, is used there…
    switchTo("sdxl")
    store.getState().setControlModel("sd3.5_canny.safetensors")
    expect(selectControlModel(store.getState())).toBe("sd3.5_canny.safetensors")
    // …and let go on a Flux Blueprint, which has nothing installed: no pick,
    // and Generate asks for a model rather than run the SDXL pick.
    switchTo("flux")
    expect(selectControlModel(store.getState())).toBe("")
    host.generateImages.mockClear()
    await store.getState().handleGenerate()
    expect(host.generateImages).not.toHaveBeenCalled()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Pick a ControlNet model",
      expect.any(String),
      "generate"
    )
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("leaves the control image out where the arch takes none", async () => {
    const store = readyStore("flux2")
    store.getState().setControlImage({ path: "C:/uploads/upload_2.png" })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.not.objectContaining({ controlnet: expect.anything() }),
      1
    )
  })

  it("saves a dropped control image, refusing files it can't use", async () => {
    const store = readyStore()
    await store.getState().handleControlImageFile(pngFile())
    expect(store.getState().controlImage).toEqual({
      path: "C:/data/prompt-tools/upload_1.png",
      sourceId: null,
    })

    await store
      .getState()
      .handleControlImageFile(new File(["x"], "a.heic", { type: "image/heic" }))
    expect(notifyError).toHaveBeenCalledWith(
      expect.any(String),
      "Can't use that control image",
      "control-image"
    )
    expect(host.saveTempToolImage).toHaveBeenCalledTimes(1)

    host.saveTempToolImage.mockRejectedValueOnce(new Error("too big"))
    await store.getState().handleControlImageFile(pngFile())
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Can't use that control image",
      { id: "control-image" }
    )

    host.isTauri.mockReturnValue(false)
    await store.getState().handleControlImageFile(pngFile())
    expect(host.saveTempToolImage).toHaveBeenCalledTimes(2)
  })

  it("deletes the upload it lets go of", () => {
    const store = readyStore()
    store.getState().setControlImage({ path: "C:/uploads/upload_1.png" })
    store.getState().setControlImage({ path: "C:/uploads/upload_2.png" })
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/uploads/upload_1.png"
    )
    // The same image again is not let go of.
    store.getState().setControlImage({ path: "C:/uploads/upload_2.png" })
    expect(host.discardTempToolImage).toHaveBeenCalledTimes(1)
    store.getState().setControlImage(null)
    expect(host.discardTempToolImage).toHaveBeenLastCalledWith(
      "C:/uploads/upload_2.png"
    )
  })

  it("steers with a gallery image from its tile or the viewer, and never deletes it", () => {
    const store = readyStore()
    const navigateTab = vi.fn()
    store.setState({ navigateTab })
    const item = makeGalleryItem({ id: "g7", path: "C:/gallery/pose.png" })
    store.getState().handleUseAsControlImage(item)
    expect(navigateTab).toHaveBeenCalledWith("image")
    expect(store.getState().controlImage).toEqual({
      path: "C:/gallery/pose.png",
      sourceId: "g7",
    })
    // The ControlNet panel (type, model) is in the Advanced rail.
    expect(store.getState().advancedOpen).toBe(true)
    expect(notifySuccess).toHaveBeenCalledWith(
      "Steering with this image",
      expect.stringContaining("Advanced > ControlNet"),
      "control-image"
    )
    // Letting a gallery image go deletes nothing; an upload after it still is.
    store.getState().setControlImage({ path: "C:/uploads/upload_3.png" })
    store.getState().setControlImage(null)
    expect(host.discardTempToolImage).toHaveBeenCalledTimes(1)
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/uploads/upload_3.png"
    )
    // A video is not an image to steer with.
    store
      .getState()
      .handleUseAsControlImage(makeGalleryItem({ category: "video" }))
    expect(store.getState().controlImage).toBeNull()
  })

  it("sends a preprocess only for a type a photo can be made into", async () => {
    const store = readyStore()
    await store.getState().loadControlNetModels()
    store.getState().setControlModel("depth.safetensors")
    store
      .getState()
      .setControlImage({ path: "C:/gallery/a.png", sourceId: "g" })
    store.getState().setControlPreprocess(true)
    store.getState().setControlType("depth")
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        controlnet: expect.objectContaining({
          controlType: "depth",
          preprocess: true,
        }),
      }),
      1
    )
    // Edges are traced anyway: nothing to make.
    store.getState().setControlType("canny")
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.objectContaining({
        controlnet: expect.not.objectContaining({ preprocess: true }),
      }),
      1
    )
  })

  it("lists the catalog, downloads a row, and lists again when its job ends", async () => {
    const store = readyStore()
    const row = makeControlModel({ id: "sdxl-union-promax" })
    host.listControlModels.mockResolvedValueOnce([row])
    await store.getState().loadControlModels()
    expect(store.getState().controlModelsCatalog).toEqual([row])

    await store.getState().beginControlModelInstall("sdxl-union-promax")
    expect(host.ensureDownload).toHaveBeenCalledWith({
      kind: "control-model",
      id: "sdxl-union-promax",
    })
    // Pending until the job ends, whatever the end.
    expect(store.getState().pendingControlModelIds).toEqual([
      "sdxl-union-promax",
    ])
    host.listControlModels.mockResolvedValueOnce([{ ...row, ready: true }])
    await store.getState().refreshControlModels("sdxl-union-promax")
    expect(store.getState().pendingControlModelIds).toEqual([])
    expect(store.getState().controlModelsCatalog?.[0]?.ready).toBe(true)
    // The new file is in the ControlNet picker too.
    expect(store.getState().controlNetModels).not.toBeNull()

    // Already installed: nothing queued, nothing left pending.
    host.ensureDownload.mockResolvedValueOnce({
      status: "ready",
      jobId: null,
      message: null,
    })
    await store.getState().beginControlModelInstall("sdxl-union-promax")
    expect(store.getState().pendingControlModelIds).toEqual([])

    host.ensureDownload.mockRejectedValueOnce(new Error("offline"))
    await store.getState().beginControlModelInstall("sd15-canny")
    expect(store.getState().pendingControlModelIds).toEqual([])
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "ControlNet model install failed"
    )

    host.listControlModels.mockRejectedValueOnce(new Error("disk"))
    await createTestStudioStore().getState().loadControlModels()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't list the ControlNet downloads",
      { id: "control-image" }
    )
  })

  it("asks for the Hugging Face token and the terms before a gated model downloads", async () => {
    // The check file in Black Forest Labs' gated repo, where the license is accepted.
    const fileUrl =
      "https://huggingface.co/black-forest-labs/FLUX.1-Redux-dev/resolve/11de/model_index.json"
    const store = readyStore("flux")
    store.setState({
      controlModelsCatalog: [
        makeControlModel({
          id: "style-flux-redux",
          name: "Flux Redux",
          kind: "styleReference",
          family: null,
          controlTypes: [],
          styleReference: "fluxRedux",
          filename: null,
          acceptance: [
            {
              repo: "black-forest-labs/FLUX.1-Redux-dev",
              pageUrl:
                "https://huggingface.co/black-forest-labs/FLUX.1-Redux-dev",
              checkUrl: fileUrl,
            },
          ],
        }),
      ],
    })

    // No token: the token dialog opens and nothing is queued.
    await store.getState().beginControlModelInstall("style-flux-redux")
    expect(host.ensureDownload).not.toHaveBeenCalled()
    expect(store.getState().hfTokenDialogOpen).toBe(true)
    expect(store.getState().pendingInstall).toEqual({
      kind: "control-model",
      id: "style-flux-redux",
    })
    expect(store.getState().pendingControlModelIds).toEqual([])

    // The token is saved; Hugging Face says the terms aren't accepted yet.
    const withToken = {
      huggingface: true,
      civitai: false,
      huggingfaceEnvVar: null,
      civitaiEnvVar: null,
      huggingfaceError: null,
      civitaiError: null,
    }
    // Read again by each confirm's gate check.
    host.providerTokenStatus
      .mockResolvedValueOnce(withToken)
      .mockResolvedValueOnce(withToken)
    host.checkHfAccess.mockResolvedValueOnce(["termsNotAccepted"])
    await store.getState().handleHfTokenDialogConfirm("hf_token")
    expect(host.checkHfAccess).toHaveBeenCalledWith([fileUrl])
    expect(store.getState().hfTokenDialogOpen).toBe(false)
    expect(store.getState().gatedModelDialogOpen).toBe(true)
    expect(store.getState().gatedModelRepos).toEqual([
      expect.objectContaining({
        id: "black-forest-labs/FLUX.1-Redux-dev",
      }),
    ])
    expect(host.ensureDownload).not.toHaveBeenCalled()

    // Accepted: the confirm resumes the same install.
    host.checkHfAccess.mockResolvedValueOnce(["granted"])
    await store.getState().handleGatedModelDialogConfirm()
    expect(host.ensureDownload).toHaveBeenCalledWith({
      kind: "control-model",
      id: "style-flux-redux",
    })
    expect(store.getState().gatedModelDialogOpen).toBe(false)
    expect(store.getState().pendingInstall).toBeNull()
    expect(store.getState().pendingControlModelIds).toEqual([
      "style-flux-redux",
    ])
  })

  it("checks a gated model the Studio hasn't listed yet (a Retry from Downloads)", async () => {
    const store = readyStore("flux")
    host.listControlModels.mockResolvedValueOnce([
      makeControlModel({
        id: "style-flux-redux",
        acceptance: [
          {
            repo: "black-forest-labs/FLUX.1-Redux-dev",
            pageUrl:
              "https://huggingface.co/black-forest-labs/FLUX.1-Redux-dev",
            checkUrl:
              "https://huggingface.co/black-forest-labs/FLUX.1-Redux-dev/resolve/11de/model_index.json",
          },
        ],
      }),
    ])
    await store.getState().beginControlModelInstall("style-flux-redux")
    expect(host.listControlModels).toHaveBeenCalled()
    expect(store.getState().hfTokenDialogOpen).toBe(true)
    expect(host.ensureDownload).not.toHaveBeenCalled()

    // Cancel forgets it.
    store.getState().dismissInstallGate()
    expect(store.getState().pendingInstall).toBeNull()
  })

  it("lists the first-use custom nodes and uninstalls one", async () => {
    const store = readyStore()
    const aux = {
      id: "controlnet_aux",
      name: "ControlNet preprocessors",
      installed: true,
    }
    host.listCustomNodes.mockResolvedValueOnce([aux])
    await store.getState().loadCustomNodes()
    expect(store.getState().customNodes).toEqual([aux])

    host.uninstallCatalogRow.mockResolvedValueOnce({ removed: 1, failed: [] })
    host.listCustomNodes.mockResolvedValueOnce([{ ...aux, installed: false }])
    await store.getState().beginCustomNodeUninstall("controlnet_aux")
    expect(host.uninstallCatalogRow).toHaveBeenCalledWith({
      kind: "custom-node",
      id: "controlnet_aux",
    })
    expect(notifySuccess).toHaveBeenCalled()
    expect(store.getState().customNodes?.[0]?.installed).toBe(false)

    // Refused while a queued job uses it: said, and the list is read again.
    host.uninstallCatalogRow.mockRejectedValueOnce(
      new Error("ControlNet preprocessors is used by a job in the queue.")
    )
    host.listCustomNodes.mockResolvedValueOnce([aux])
    await store.getState().beginCustomNodeUninstall("controlnet_aux")
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't uninstall ControlNet preprocessors"
    )
    expect(store.getState().customNodes).toEqual([aux])

    // A failed listing keeps the last one.
    host.listCustomNodes.mockRejectedValueOnce(new Error("disk"))
    await store.getState().loadCustomNodes()
    expect(store.getState().customNodes).toEqual([aux])
  })

  it("uninstalls a catalog row and lists both again", async () => {
    const store = readyStore()
    store.setState({
      controlModelsCatalog: [
        makeControlModel({ id: "sd15-canny", name: "Canny" }),
      ],
    })
    host.uninstallCatalogRow.mockResolvedValueOnce({ removed: 1, failed: [] })
    await store.getState().beginControlModelUninstall("sd15-canny")
    expect(host.uninstallCatalogRow).toHaveBeenCalledWith({
      kind: "control-model",
      id: "sd15-canny",
    })
    expect(host.listControlModels).toHaveBeenCalled()
    expect(host.listModelFiles).toHaveBeenCalled()

    host.uninstallCatalogRow.mockRejectedValueOnce(new Error("queued"))
    store.setState({
      controlModelsCatalog: [
        makeControlModel({ id: "sd15-canny", name: "Canny" }),
      ],
    })
    await store.getState().beginControlModelUninstall("sd15-canny")
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't uninstall Canny"
    )
  })

  it("opens the models folder, saying so when it can't", async () => {
    const store = readyStore()
    await store.getState().openControlNetModelsFolder()
    expect(host.openModelsDir).toHaveBeenCalled()
    host.openModelsDir.mockRejectedValueOnce(new Error("nope"))
    await store.getState().openControlNetModelsFolder()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't open the models folder"
    )
  })

  it("installs a first-use custom node, naming it when the install can't start", async () => {
    const store = readyStore()
    store.setState({
      customNodes: [
        { id: "controlnet_aux", name: "ControlNet preprocessors" } as never,
      ],
    })

    await store.getState().beginCustomNodeInstall("controlnet_aux")
    expect(host.ensureDownload).toHaveBeenCalledWith({
      kind: "custom-node",
      id: "controlnet_aux",
    })

    host.ensureDownload.mockRejectedValueOnce(new Error("offline"))
    await store.getState().beginCustomNodeInstall("controlnet_aux")
    expect(notifyHostError).toHaveBeenLastCalledWith(
      expect.any(Error),
      "Couldn't install ControlNet preprocessors"
    )

    // One the Studio hasn't listed yet goes by its id.
    host.ensureDownload.mockRejectedValueOnce(new Error("offline"))
    await store.getState().beginCustomNodeInstall("ipadapter_plus")
    expect(notifyHostError).toHaveBeenLastCalledWith(
      expect.any(Error),
      "Couldn't install ipadapter_plus"
    )
  })

  it("names an unlisted catalog row or custom node by its id when it won't uninstall", async () => {
    const store = readyStore()
    host.uninstallCatalogRow.mockRejectedValueOnce(new Error("queued"))
    await store.getState().beginControlModelUninstall("sd15-canny")
    expect(notifyHostError).toHaveBeenLastCalledWith(
      expect.any(Error),
      "Couldn't uninstall sd15-canny"
    )

    host.uninstallCatalogRow.mockRejectedValueOnce(new Error("queued"))
    await store.getState().beginCustomNodeUninstall("controlnet_aux")
    expect(notifyHostError).toHaveBeenLastCalledWith(
      expect.any(Error),
      "Couldn't uninstall controlnet_aux"
    )
  })

  it("stops looking when the first add-on check fails", async () => {
    const store = readyStore()
    expect(store.getState().customNodes).toBeNull()
    host.listCustomNodes.mockRejectedValueOnce(new Error("disk"))
    await store.getState().loadCustomNodes()
    // An empty list, not "still looking"; the toast says why.
    expect(store.getState().customNodes).toEqual([])
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't check the ControlNet add-ons",
      { id: "control-image" }
    )
  })

  it("lists no ControlNet downloads outside the desktop app", async () => {
    host.isTauri.mockReturnValue(false)
    const store = readyStore()
    await store.getState().loadControlModels()
    expect(store.getState().controlModelsCatalog).toEqual([])
    expect(host.listControlModels).not.toHaveBeenCalled()
  })

  it("stays quiet when an upload it let go of can't be deleted", async () => {
    const store = readyStore()
    host.discardTempToolImage.mockRejectedValueOnce(new Error("locked"))
    store.getState().setControlImage({ path: "C:/uploads/upload_1.png" })
    store.getState().setControlImage(null)
    await vi.waitFor(() =>
      expect(host.discardTempToolImage).toHaveBeenCalledWith(
        "C:/uploads/upload_1.png"
      )
    )
    expect(store.getState().controlImage).toBeNull()
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("steers with a pasted image from the clipboard, and says when there is none", async () => {
    const store = readyStore()
    host.pasteToolImage.mockResolvedValueOnce(
      "C:/data/prompt-tools/upload_p.png"
    )
    await store.getState().handleControlImagePaste()
    expect(store.getState().controlImage).toEqual({
      path: "C:/data/prompt-tools/upload_p.png",
      sourceId: null,
    })

    // No image on the clipboard: said, and the image is kept.
    await store.getState().handleControlImagePaste()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Nothing to paste",
      "No image on the clipboard. Copy an image first.",
      "control-image"
    )
    expect(store.getState().controlImage?.path).toBe(
      "C:/data/prompt-tools/upload_p.png"
    )

    // A copied file it can't use (or a clipboard it can't read): the host's
    // error, said in plain words.
    const error = new Error("That file isn't a PNG, JPEG or WebP image.")
    host.pasteToolImage.mockRejectedValueOnce(error)
    await store.getState().handleControlImagePaste()
    expect(notifyHostError).toHaveBeenLastCalledWith(
      error,
      "Can't use that control image",
      {
        id: "control-image",
      }
    )
    expect(store.getState().controlImage?.path).toBe(
      "C:/data/prompt-tools/upload_p.png"
    )

    // The browser preview has no clipboard to read.
    host.isTauri.mockReturnValue(false)
    await store.getState().handleControlImagePaste()
    expect(host.pasteToolImage).toHaveBeenCalledTimes(3)
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Desktop app only",
      expect.any(String),
      "control-image"
    )
  })
})
