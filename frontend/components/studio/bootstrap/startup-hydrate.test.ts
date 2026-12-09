import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type { HostFns } from "@/test/mocks/host"
import { blueprintSession } from "@/lib/blueprint-session/state"

const host = await vi.hoisted(async () => {
  const { makeBlueprint, makeBlueprintDetail, makeGalleryItem, makeGpuInfo } =
    await import("@/test/fixtures")
  const {
    makeChatThread,
    makeChatThreadView,
    makeLoraPack,
    makeProviderTokenStatus,
    makeRuntimeInstall,
    makeUpscaler,
  } = await import("@/test/fixtures")
  return {
    listSettings: vi.fn<HostFns["listSettings"]>(async () => ({})),
    listBlueprints: vi.fn<HostFns["listBlueprints"]>(async () => [
      makeBlueprint({ id: "bp1", category: "image" }),
    ]),
    // One image; the other tabs are empty.
    listGallery: vi.fn<HostFns["listGallery"]>(async (_b, _l, filter) =>
      filter?.category === "image"
        ? { items: [makeGalleryItem({ id: "g1" })], next: null, total: 1 }
        : { items: [], next: null, total: 0 }
    ),
    listLoras: vi.fn<HostFns["listLoras"]>(async () => [
      makeLoraPack({ id: "l1" }),
    ]),
    listUpscalers: vi.fn<HostFns["listUpscalers"]>(async () => [
      makeUpscaler({ id: "4x-nomos2-hq-dat2" }),
    ]),
    usduNodeReady: vi.fn<HostFns["usduNodeReady"]>(async () => true),
    listRuntimes: vi.fn<HostFns["listRuntimes"]>(async () => []),
    listDownloads: vi.fn<HostFns["listDownloads"]>(async () => ({
      active: null,
      paused: [],
      queued: [],
      history: [],
    })),
    startComfyui: vi.fn<HostFns["startComfyui"]>(async () =>
      makeRuntimeInstall({ id: "r1", status: "starting" })
    ),
    comfyuiStatus: vi.fn<HostFns["comfyuiStatus"]>(async () => ({
      processAlive: true,
      healthy: true,
      port: 8188,
      runtime: null,
    })),
    detectGpu: vi.fn<HostFns["detectGpu"]>(async () => makeGpuInfo()),
    getBlueprint: vi.fn<HostFns["getBlueprint"]>(async (id: string) =>
      makeBlueprintDetail({ id })
    ),
    setSetting: vi.fn<HostFns["setSetting"]>(async () => {}),
    providerTokenStatus: vi.fn<HostFns["providerTokenStatus"]>(async () =>
      makeProviderTokenStatus({ huggingface: false, civitai: false })
    ),
    listChatThreads: vi.fn<HostFns["listChatThreads"]>(async () => [
      makeChatThread({ id: "t1" }),
    ]),
    getChatThread: vi.fn<HostFns["getChatThread"]>(async (id: string) =>
      makeChatThreadView(makeChatThread({ id }))
    ),
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

// Chat mode's flag: off unless a test turns it on, or `null` for the real flag as shipped.
const chatFlag = vi.hoisted(() => ({ on: false as boolean | null }))
vi.mock("@/lib/chat/flag", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/lib/chat/flag")>()
  return { ...real, chatEnabled: () => chatFlag.on ?? real.chatEnabled() }
})

vi.mock("@/components/studio/store", async () => {
  const { createTestStudioStore } = await import("@/test/create-test-store")
  const store = createTestStudioStore()
  return {
    useStudioStore: Object.assign(
      (sel?: (s: unknown) => unknown) =>
        sel ? sel(store.getState()) : store.getState(),
      {
        getState: () => store.getState(),
        setState: store.setState.bind(store),
        subscribe: store.subscribe.bind(store),
      }
    ),
    __store: store,
  }
})

import { notify, notifyInfo } from "@/lib/notify"
import {
  runStartupLoad,
  runStartupLoadSafe,
  setStartupCatalogReady,
  tryMarkStartupHydrated,
} from "./startup-hydrate"
import { useStudioStore } from "@/components/studio/store"
import {
  SETTING_STUDIO_SESSION,
  SETTING_GPU_VENDOR,
  SETTING_SELECTED_BLUEPRINT,
} from "../slices/helpers"
import {
  makeBlueprint,
  makeBlueprintDetail,
  makeControl,
  makeDownloadJob,
  makeGalleryItem,
  makeGpuAdapter,
  makeGpuInfo,
  makeLoraPack,
  makeProviderTokenStatus,
  makeRouter,
  makeRuntimeInstall,
  makeUpscaler,
} from "@/test/fixtures"

const router = makeRouter()

/**
 * Current prefetch id, read through a call so TypeScript does not keep the
 * `= null` narrowing from before an awaited load.
 */
const prefetchedId = () => blueprintSession.detailPrefetch?.id

/** ComfyUI installed but not answering. */
const comfyDown = {
  processAlive: false,
  healthy: false,
  port: 0,
  runtime: null,
}

beforeEach(() => {
  vi.clearAllMocks()
  // One image; the other tabs are empty (a test may have answered by tab).
  host.listGallery.mockImplementation(async (_b, _l, filter) =>
    filter?.category === "image"
      ? { items: [makeGalleryItem({ id: "g1" })], next: null, total: 1 }
      : { items: [], next: null, total: 0 }
  )
  blueprintSession.suppressImagePersist = true
  setStartupCatalogReady(false)
  blueprintSession.pendingSession = null
  blueprintSession.preferredBlueprintId = null
  blueprintSession.detailPrefetch = null
  useStudioStore.setState({
    startupHydrated: false,
    blueprintsLoaded: false,
    galleryLoaded: false,
    blueprints: [],
    gallery: [],
    selectedId: null,
    loraPacks: [],
    upscaleModels: [],
    aspectId: "1:1",
    sideLength: 1024,
    sizeChosen: false,
  })
})

describe("startup-hydrate", () => {
  it("tryMarkStartupHydrated gates and runStartupLoad hydrates tiers", async () => {
    tryMarkStartupHydrated()
    useStudioStore.setState({
      startupHydrated: true,
      blueprintsLoaded: true,
      galleryLoaded: true,
    })
    setStartupCatalogReady(true)
    blueprintSession.suppressImagePersist = false
    tryMarkStartupHydrated()

    useStudioStore.setState({ startupHydrated: false })
    tryMarkStartupHydrated()
    useStudioStore.setState({ blueprintsLoaded: false })
    setStartupCatalogReady(false)
    tryMarkStartupHydrated()
    useStudioStore.setState({
      blueprintsLoaded: true,
      galleryLoaded: true,
    })
    setStartupCatalogReady(true)
    blueprintSession.suppressImagePersist = true
    tryMarkStartupHydrated()
    blueprintSession.suppressImagePersist = false
    tryMarkStartupHydrated()
    expect(useStudioStore.getState().startupHydrated).toBe(true)

    useStudioStore.setState({
      startupHydrated: false,
      blueprintsLoaded: true,
      galleryLoaded: true,
    })
    setStartupCatalogReady(true)
    blueprintSession.suppressImagePersist = true
    tryMarkStartupHydrated()
    expect(useStudioStore.getState().startupHydrated).toBe(false)
    blueprintSession.suppressImagePersist = false

    useStudioStore.setState({ startupHydrated: false })
    blueprintSession.suppressImagePersist = true
    setStartupCatalogReady(false)

    host.listSettings.mockResolvedValueOnce({
      selected_blueprint_id: "bp1",
      ui_gallery_open: "1",
      ui_advanced_open: "1",
      [SETTING_STUDIO_SESSION]: JSON.stringify({
        v: 1,
        prompt: "restored",
        aspectId: "16:9",
        sideLength: 768,
        controlValues: {},
        loraStack: [
          { id: "l1", strength: 1 },
          { id: "gone", strength: 1 },
        ],
        upscaleEnabled: true,
        upscaleModelId: "missing",
        usduEnabled: true,
        usduScale: 4,
        usduSteps: 9,
        usduDenoise: 0.2,
        selectedGalleryId: "g1",
        followLive: false,
        batchCount: 4,
        startImage: {
          path: "C:/lib/prompt-tools/upload_a.png",
          sourceId: null,
          maskPath: "C:/lib/prompt-tools/upload_m.png",
          outpaint: { right: 128 },
        },
        varyStrength: 0.9,
        toolsPath: "/tools/image-to-prompt",
        imageToPrompt: {
          imagePaths: [],
          imageMode: "common",
          format: "general",
          target: "auto",
          result: "",
          negative: null,
          fields: null,
          galleryOpen: false,
        },
        promptEnhance: {
          input: "i",
          result: "",
          negative: null,
          target: "auto",
          mode: "expand",
          styleLook: "cinematic",
        },
      }),
    })

    await runStartupLoad(router)
    expect(useStudioStore.getState().prompt).toBe("restored")
    // The saved aspect and size survive the Blueprint load, and are the
    // user's: switching Blueprint from here keeps them.
    expect(useStudioStore.getState()).toMatchObject({
      aspectId: "16:9",
      sideLength: 768,
      sizeChosen: true,
    })
    expect(useStudioStore.getState().batchCount).toBe(4)
    // The Vary start image, its mask and outpaint survive the restart.
    expect(useStudioStore.getState().startImage).toEqual({
      path: "C:/lib/prompt-tools/upload_a.png",
      sourceId: null,
      fitted: true,
      maskPath: "C:/lib/prompt-tools/upload_m.png",
      // Saved before the edge fill existed: mirrored.
      outpaint: {
        left: 0,
        top: 0,
        right: 128,
        bottom: 0,
        feathering: 40,
        edgeFill: "mirror",
      },
      // Saved before the inpaint area existed: around the mask.
      inpaintArea: "mask",
    })
    expect(useStudioStore.getState().varyStrength).toBe(0.9)
    expect(router.replace).toHaveBeenCalledWith("/tools/image-to-prompt")
    expect(blueprintSession.detailPrefetch?.id).toBe("bp1")
    // second prefetch same id is no-op
    blueprintSession.detailPrefetch = {
      id: "bp1",
      promise: Promise.resolve({} as never),
    }

    // no session path + gpu vendor branches
    host.listSettings.mockResolvedValueOnce({})
    host.detectGpu.mockResolvedValueOnce(
      makeGpuInfo({
        available: true,
        needsVendorChoice: false,
        adapters: [makeGpuAdapter("nvidia")],
      })
    )
    host.listDownloads.mockResolvedValueOnce({
      active: makeDownloadJob({
        kind: "runtime",
        title: "ComfyUI v1.2.3",
        spec: { kind: "runtime", engine: "comfy" },
      }),
      paused: [],
      queued: [],
      history: [],
    })
    host.listRuntimes.mockResolvedValueOnce([
      makeRuntimeInstall({
        engine: "comfyui",
        installState: "installing",
        status: "stopped",
        version: "v1.2.3",
      }),
    ])
    setStartupCatalogReady(false)
    blueprintSession.suppressImagePersist = true
    useStudioStore.setState({
      startupHydrated: false,
      blueprintsLoaded: false,
      galleryLoaded: false,
    })
    await runStartupLoad(router)
    await vi.waitFor(() => expect(notifyInfo).toHaveBeenCalled())

    host.detectGpu.mockResolvedValueOnce(
      makeGpuInfo({
        available: true,
        needsVendorChoice: true,
        adapters: [makeGpuAdapter("nvidia"), makeGpuAdapter("amd")],
      })
    )
    host.listSettings.mockResolvedValueOnce({})
    host.listDownloads.mockResolvedValueOnce({
      active: null,
      paused: [],
      queued: [
        makeDownloadJob({
          kind: "runtime",
          title: "ComfyUI v9.9.9",
          spec: { kind: "runtime", engine: "comfy" },
        }),
      ],
      history: [],
    })
    host.listRuntimes.mockResolvedValueOnce([
      makeRuntimeInstall({
        engine: "comfyui",
        installState: "installed",
        status: "stopped",
        version: "  ",
      }),
    ])
    await runStartupLoad(router)
    await vi.waitFor(() =>
      expect(useStudioStore.getState().gpu).toMatchObject({
        needsVendorChoice: true,
      })
    )
    // First-run GPU pick is owned by FirstRunOverlay, not GpuVendorDialog.
    expect(useStudioStore.getState().gpuVendorDialogOpen).toBe(false)

    host.listSettings.mockResolvedValueOnce({})
    host.listLoras.mockRejectedValueOnce(new Error("loras-fail"))
    host.listUpscalers.mockResolvedValueOnce([])
    host.usduNodeReady.mockResolvedValueOnce(false)
    host.listDownloads.mockRejectedValueOnce(new Error("dl"))
    host.listRuntimes.mockRejectedValueOnce(new Error("rt"))
    host.detectGpu.mockResolvedValueOnce(
      makeGpuInfo({
        available: true,
        needsVendorChoice: false,
        adapters: [],
      })
    )
    await runStartupLoad(router)
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({ type: "error" })
    )

    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: JSON.stringify({
        v: 1,
        prompt: "s2",
        aspectId: "1:1",
        sideLength: 1024,
        controlValues: {},
        loraStack: [],
        upscaleEnabled: false,
        upscaleModelId: "4x-nomos2-hq-dat2",
        usduEnabled: false,
        usduScale: 2,
        usduSteps: 8,
        usduDenoise: 0.15,
        selectedGalleryId: "missing",
        followLive: false,
        toolsPath: null,
        imageToPrompt: {
          imagePaths: [],
          imageMode: "common",
          format: "general",
          target: "auto",
          result: "",
          negative: null,
          fields: null,
          galleryOpen: false,
        },
        promptEnhance: {
          input: "",
          result: "",
          negative: null,
          target: "auto",
          mode: "expand",
          styleLook: "cinematic",
        },
      }),
    })
    host.listBlueprints.mockResolvedValueOnce([])
    host.listGallery.mockResolvedValueOnce({ items: [], next: null, total: 0 })
    useStudioStore.setState({
      galleryLoaded: true,
      gallery: [],
      loraPacks: [{ id: "l1" } as never],
      upscaleModels: [{ id: "4x-nomos2-hq-dat2" } as never],
      blueprintsLoaded: true,
      blueprints: [],
    })
    await runStartupLoad(router)

    host.listSettings.mockRejectedValueOnce(new Error("boom"))
    host.listBlueprints.mockResolvedValueOnce([
      makeBlueprint({ id: "bp1", category: "image" }),
    ])
    blueprintSession.detailPrefetch = null
    useStudioStore.setState({
      selectedId: null,
      blueprints: [{ id: "bp1", category: "image" } as never],
      startupHydrated: false,
    })
    await runStartupLoadSafe(router)
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({ type: "error" })
    )
    expect(useStudioStore.getState().blueprintsLoaded).toBe(true)
    expect(prefetchedId()).toBe("bp1")

    // safe path with already selected (skip ensureDetailPrefetch assign)
    host.listSettings.mockRejectedValueOnce(new Error("boom2"))
    useStudioStore.setState({ selectedId: "bp1" })
    await runStartupLoadSafe(router)

    // upscaler/usdu catch fallbacks
    host.listSettings.mockResolvedValue({})
    host.listBlueprints.mockResolvedValue([
      makeBlueprint({ id: "bp1", category: "image" }),
    ])
    host.listGallery.mockResolvedValue({ items: [], next: null, total: 0 })
    host.listLoras.mockResolvedValue([])
    host.listUpscalers.mockRejectedValue(new Error("up-fail"))
    host.usduNodeReady.mockRejectedValue(new Error("usdu-fail"))
    host.listRuntimes.mockResolvedValue([])
    host.listDownloads.mockResolvedValue({
      active: null,
      paused: [],
      queued: [],
      history: [],
    })
    host.detectGpu.mockResolvedValue(
      makeGpuInfo({
        available: false,
        needsVendorChoice: false,
        adapters: [],
      })
    )
    host.comfyuiStatus.mockResolvedValue(comfyDown)
    setStartupCatalogReady(false)
    useStudioStore.setState({
      startupHydrated: false,
      blueprintsLoaded: false,
      galleryLoaded: false,
      upscaleModels: [{ id: "stale" } as never],
      usduReady: true,
    })
    await runStartupLoad(router)
    expect(useStudioStore.getState().upscaleModels).toEqual([])
    expect(useStudioStore.getState().usduReady).toBe(false)

    host.setSetting.mockRejectedValueOnce(new Error("gpu-save"))
    host.detectGpu.mockResolvedValueOnce(
      makeGpuInfo({
        available: true,
        needsVendorChoice: false,
        adapters: [makeGpuAdapter("nvidia")],
      })
    )
    host.listSettings.mockResolvedValueOnce({})
    await runStartupLoad(router)

    host.setSetting.mockRejectedValueOnce("gpu-save-str")
    host.detectGpu.mockResolvedValueOnce(
      makeGpuInfo({
        available: true,
        needsVendorChoice: false,
        adapters: [makeGpuAdapter("amd")],
      })
    )
    host.listSettings.mockResolvedValueOnce({})
    await runStartupLoad(router)

    host.listSettings.mockResolvedValue({})
    host.listBlueprints.mockResolvedValue([])
    host.listGallery.mockResolvedValue({ items: [], next: null, total: 0 })
    host.listLoras.mockRejectedValueOnce("loras-str")
    host.listUpscalers.mockResolvedValueOnce([])
    host.usduNodeReady.mockResolvedValueOnce(false)
    setStartupCatalogReady(false)
    useStudioStore.setState({ startupHydrated: false })
    await runStartupLoad(router)
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "Couldn't load LoRAs and upscalers",
        description: expect.stringContaining("loras-str"),
        type: "error",
      })
    )

    blueprintSession.detailPrefetch = {
      id: "bp1",
      promise: Promise.resolve({ id: "bp1" } as never),
    }
    host.listSettings.mockRejectedValueOnce(new Error("safe-prefetch"))
    useStudioStore.setState({
      selectedId: null,
      blueprints: [{ id: "bp1", category: "image" } as never],
    })
    await runStartupLoadSafe(router)
    expect(blueprintSession.detailPrefetch?.id).toBe("bp1")

    host.listSettings.mockRejectedValueOnce("safe-str")
    blueprintSession.detailPrefetch = null
    useStudioStore.setState({
      selectedId: null,
      blueprints: [{ id: "bp1", category: "image" } as never],
    })
    await runStartupLoadSafe(router)
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: JSON.stringify({
        v: 1,
        prompt: "no-gallery",
        aspectId: "1:1",
        sideLength: 1024,
        controlValues: {},
        loraStack: [],
        upscaleEnabled: false,
        upscaleModelId: null,
        usduEnabled: false,
        usduScale: 2,
        usduSteps: 8,
        usduDenoise: 0.15,
        selectedGalleryId: "g1",
        followLive: false,
        toolsPath: null,
        imageToPrompt: {
          imagePaths: [],
          imageMode: "common",
          format: "general",
          target: "auto",
          result: "",
          negative: null,
          fields: null,
          galleryOpen: false,
        },
        promptEnhance: {
          input: "",
          result: "",
          negative: null,
          target: "auto",
          mode: "expand",
          styleLook: "cinematic",
        },
      }),
    })
    useStudioStore.setState({ galleryLoaded: false, gallery: [] })
    await runStartupLoad(router)

    host.setSetting.mockResolvedValueOnce(undefined)
    host.detectGpu.mockResolvedValueOnce(
      makeGpuInfo({
        available: true,
        needsVendorChoice: true,
        adapters: [makeGpuAdapter("nvidia")],
      })
    )
    host.listSettings.mockResolvedValueOnce({ [SETTING_GPU_VENDOR]: "nvidia" })
    useStudioStore.setState({ gpuVendorDialogOpen: false })
    await runStartupLoad(router)
    expect(useStudioStore.getState().gpuVendorDialogOpen).toBe(false)

    host.listSettings.mockRejectedValueOnce(new Error("safe-null-id"))
    blueprintSession.detailPrefetch = null
    useStudioStore.setState({
      selectedId: null,
      blueprints: [{ id: "bp-video", category: "video" } as never],
    })
    await runStartupLoadSafe(router)

    blueprintSession.detailPrefetch = {
      id: "bp1",
      promise: Promise.resolve({ id: "bp1" } as never),
    }
    host.listSettings.mockRejectedValueOnce(new Error("safe-skip-prefetch"))
    useStudioStore.setState({
      selectedId: null,
      blueprints: [{ id: "bp1", category: "image" } as never],
    })
    await runStartupLoadSafe(router)

    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "Couldn't finish loading the app",
        description: expect.stringContaining("safe-str"),
        type: "error",
      })
    )
  })

  it("auto-starts ComfyUI when installed and idle", async () => {
    host.listSettings.mockResolvedValue({})
    host.listBlueprints.mockResolvedValue([])
    host.listGallery.mockResolvedValue({ items: [], next: null, total: 0 })
    host.listLoras.mockResolvedValue([])
    host.listUpscalers.mockResolvedValue([])
    host.usduNodeReady.mockResolvedValue(false)
    host.listRuntimes.mockResolvedValue([
      makeRuntimeInstall({
        id: "r1",
        engine: "comfyui",
        installState: "installed",
        status: "stopped",
        installPath: "C:/comfy",
        version: "v1",
      }),
    ])
    host.listDownloads.mockResolvedValue({
      active: null,
      paused: [],
      queued: [],
      history: [],
    })
    host.detectGpu.mockResolvedValue(
      makeGpuInfo({
        available: false,
        needsVendorChoice: false,
        adapters: [],
      })
    )
    host.comfyuiStatus.mockResolvedValue(comfyDown)
    setStartupCatalogReady(false)
    blueprintSession.suppressImagePersist = true
    useStudioStore.setState({
      startupHydrated: false,
      blueprintsLoaded: false,
      galleryLoaded: false,
      runtimes: [],
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
    })
    await runStartupLoad(router, () => useStudioStore.getState())
    await vi.waitFor(() => expect(host.startComfyui).toHaveBeenCalled())
  })

  it("saves the vendor detection chose unless two discrete vendors need a pick", async () => {
    host.listSettings.mockResolvedValue({})
    host.listBlueprints.mockResolvedValue([])
    host.listGallery.mockResolvedValue({ items: [], next: null, total: 0 })
    host.listLoras.mockResolvedValue([])
    host.listUpscalers.mockResolvedValue([])
    host.usduNodeReady.mockResolvedValue(false)
    host.listRuntimes.mockResolvedValue([])
    host.listDownloads.mockResolvedValue({
      active: null,
      paused: [],
      queued: [],
      history: [],
    })
    host.comfyuiStatus.mockResolvedValue(comfyDown)
    const load = async (gpu: ReturnType<typeof makeGpuInfo>) => {
      host.setSetting.mockClear()
      host.detectGpu.mockResolvedValueOnce(gpu)
      setStartupCatalogReady(false)
      useStudioStore.setState({
        startupHydrated: false,
        blueprintsLoaded: false,
        galleryLoaded: false,
      })
      await runStartupLoad(router)
      await vi.waitFor(() => expect(useStudioStore.getState().gpu).toBe(gpu))
    }

    // NVIDIA laptop with an Intel iGPU: no question, NVIDIA is saved.
    await load(
      makeGpuInfo({
        available: true,
        vendor: "nvidia",
        needsVendorChoice: false,
        adapters: [
          makeGpuAdapter("intel", { integrated: true }),
          makeGpuAdapter("nvidia"),
        ],
      })
    )
    await vi.waitFor(() =>
      expect(host.setSetting).toHaveBeenCalledWith(SETTING_GPU_VENDOR, "nvidia")
    )

    // NVIDIA and AMD discrete cards: the first-run GPU step asks instead.
    await load(
      makeGpuInfo({
        available: true,
        vendor: "nvidia",
        needsVendorChoice: true,
        adapters: [makeGpuAdapter("nvidia"), makeGpuAdapter("amd")],
      })
    )
    // Let the settings read after detection finish before checking nothing was saved.
    await new Promise((r) => setTimeout(r, 0))
    expect(host.setSetting).not.toHaveBeenCalledWith(
      SETTING_GPU_VENDOR,
      expect.anything()
    )
  })

  it("marks runtime busy from queued runtime download jobs", async () => {
    vi.mocked(notifyInfo).mockClear()
    const snap = {
      active: makeDownloadJob({
        kind: "blueprint",
        title: "other",
        spec: { kind: "blueprint", id: "x" },
      }),
      paused: [],
      queued: [
        makeDownloadJob({
          kind: "runtime",
          title: "ComfyUI v3.0.0",
          spec: { kind: "runtime", engine: "comfy" },
        }),
      ],
      history: [],
    }
    host.listSettings.mockResolvedValue({})
    host.listBlueprints.mockResolvedValue([])
    host.listGallery.mockResolvedValue({ items: [], next: null, total: 0 })
    host.listLoras.mockResolvedValue([])
    host.listUpscalers.mockResolvedValue([])
    host.usduNodeReady.mockResolvedValue(false)
    host.listRuntimes.mockImplementation(async () => [
      makeRuntimeInstall({
        engine: "comfyui",
        installState: "installed",
        status: "stopped",
        version: "",
      }),
    ])
    host.listDownloads.mockImplementation(async () => snap)
    host.detectGpu.mockResolvedValue(
      makeGpuInfo({
        available: false,
        needsVendorChoice: false,
        adapters: [],
      })
    )
    host.comfyuiStatus.mockResolvedValue(comfyDown)
    setStartupCatalogReady(false)
    blueprintSession.suppressImagePersist = true
    useStudioStore.setState({
      startupHydrated: false,
      blueprintsLoaded: false,
      galleryLoaded: false,
      runtimeBusy: false,
      runtimeMessage: null,
    })
    const load = runStartupLoad(router, () => useStudioStore.getState())
    await load
    expect(host.listDownloads).toHaveBeenCalled()
    expect(host.listRuntimes).toHaveBeenCalled()
    await vi.waitFor(() =>
      expect(useStudioStore.getState().runtimeBusy).toBe(true)
    )
    expect(useStudioStore.getState().runtimeMessage).toBe(
      "Installing ComfyUI in the background…"
    )
    expect(notifyInfo).toHaveBeenCalled()
  })

  it("runStartupLoadSafe ensureDetailPrefetch guards and no-version notify", async () => {
    host.listSettings.mockRejectedValueOnce(new Error("safe-null-prefetch"))
    host.listBlueprints.mockResolvedValueOnce([
      makeBlueprint({ id: "bp-video", category: "video" }),
    ])
    host.listGallery.mockResolvedValueOnce({ items: [], next: null, total: 0 })
    blueprintSession.detailPrefetch = null
    useStudioStore.setState({
      selectedId: null,
      blueprints: [{ id: "bp-video", category: "video" } as never],
      startupHydrated: false,
    })
    await runStartupLoadSafe(router)

    blueprintSession.detailPrefetch = {
      id: "bp1",
      promise: Promise.resolve({ id: "bp1" } as never),
    }
    host.listSettings.mockRejectedValueOnce(new Error("safe-skip-prefetch"))
    host.listBlueprints.mockResolvedValueOnce([
      makeBlueprint({ id: "bp1", category: "image" }),
    ])
    host.listGallery.mockResolvedValueOnce({ items: [], next: null, total: 0 })
    useStudioStore.setState({
      selectedId: null,
      blueprints: [{ id: "bp1", category: "image" } as never],
    })
    const before = blueprintSession.detailPrefetch
    await runStartupLoadSafe(router)
    expect(blueprintSession.detailPrefetch).toBe(before)

    vi.mocked(notifyInfo).mockClear()
    const snap = {
      active: makeDownloadJob({
        kind: "runtime",
        title: "Installing",
        spec: { kind: "runtime", engine: "comfy" },
      }),
      paused: [],
      queued: [],
      history: [],
    }
    host.listSettings.mockResolvedValue({})
    host.listBlueprints.mockResolvedValue([])
    host.listGallery.mockResolvedValue({ items: [], next: null, total: 0 })
    host.listLoras.mockResolvedValue([])
    host.listUpscalers.mockResolvedValue([])
    host.usduNodeReady.mockResolvedValue(false)
    host.listRuntimes.mockImplementation(async () => [
      makeRuntimeInstall({
        engine: "comfyui",
        installState: "installed",
        status: "stopped",
        version: "",
      }),
    ])
    host.listDownloads.mockImplementation(async () => snap)
    host.detectGpu.mockResolvedValue(
      makeGpuInfo({
        available: false,
        needsVendorChoice: false,
        adapters: [],
      })
    )
    host.comfyuiStatus.mockResolvedValue(comfyDown)
    setStartupCatalogReady(false)
    useStudioStore.setState({
      startupHydrated: false,
      blueprintsLoaded: false,
      galleryLoaded: false,
      runtimeBusy: false,
    })
    await runStartupLoad(router)
    await vi.waitFor(() => expect(notifyInfo).toHaveBeenCalled())
    expect(notifyInfo).toHaveBeenCalledWith(
      "Installing Runtime",
      "Installing ComfyUI…",
      "runtime-install"
    )
  })
})

describe("startup session hand-off", () => {
  const imageBp = makeBlueprint({ id: "bp1", category: "image" })
  const seedDetail = (id: string) =>
    makeBlueprintDetail({
      id,
      controls: [
        makeControl({ id: "seed", type: "number", input: "seed", default: 0 }),
      ],
    })
  const storedSession = (extra: Record<string, unknown> = {}) =>
    JSON.stringify({
      v: 1,
      blueprintId: "bp1",
      prompt: "restored",
      controlValues: { seed: 42 },
      ...extra,
    })

  beforeEach(() => {
    host.listBlueprints.mockResolvedValue([imageBp])
    host.listGallery.mockResolvedValue({ items: [], next: null, total: 0 })
    host.listLoras.mockResolvedValue([])
    host.listUpscalers.mockResolvedValue([])
    host.usduNodeReady.mockResolvedValue(false)
    host.listRuntimes.mockResolvedValue([])
    host.listDownloads.mockResolvedValue({
      active: null,
      paused: [],
      queued: [],
      history: [],
    })
    host.getBlueprint.mockImplementation(async (id: string) => seedDetail(id))
    host.providerTokenStatus.mockResolvedValue(
      makeProviderTokenStatus({ huggingface: false, civitai: false })
    )
    useStudioStore.setState({
      sessionLoaded: false,
      detail: null,
      controlValues: {},
      prompt: "",
    })
  })

  it("starts Refine on this machine's default upscaler unless a session saved a pick", async () => {
    const upscalers = [
      makeUpscaler({ id: "4x-nomos2-hq-dat2" }),
      makeUpscaler({ id: "seedvr2-3b", kind: "seedvr2", isDefault: true }),
    ]
    host.listUpscalers.mockResolvedValue(upscalers)

    // No saved session: the host's default for this card (SeedVR2 on RTX 20+).
    host.listSettings.mockResolvedValueOnce({})
    useStudioStore.setState({ upscaleModelId: "4x-nomos2-hq-dat2" })
    await runStartupLoad(router)
    expect(useStudioStore.getState().upscaleModelId).toBe("seedvr2-3b")

    // A saved pick stays, even the old plain default.
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession({
        upscaleModelId: "4x-nomos2-hq-dat2",
      }),
    })
    await runStartupLoad(router)
    expect(useStudioStore.getState().upscaleModelId).toBe("4x-nomos2-hq-dat2")

    // A saved model the catalog lost falls back to the default.
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession({ upscaleModelId: "gone" }),
    })
    await runStartupLoad(router)
    expect(useStudioStore.getState().upscaleModelId).toBe("seedvr2-3b")
  })

  it("sets every session flag together, before the token-status await", async () => {
    let releaseTokens: () => void = () => {}
    host.providerTokenStatus.mockImplementation(
      () =>
        new Promise((resolve) => {
          releaseTokens = () =>
            resolve(
              makeProviderTokenStatus({ huggingface: false, civitai: false })
            )
        })
    )
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession(),
    })
    const load = runStartupLoad(router)
    await vi.waitFor(() =>
      expect(useStudioStore.getState().sessionLoaded).toBe(true)
    )
    // Token status is still out, yet the session is fully handed over.
    expect(blueprintSession.pendingSession?.prompt).toBe("restored")
    expect(blueprintSession.suppressImagePersist).toBe(true)
    expect(useStudioStore.getState().prompt).toBe("restored")
    releaseTokens()
    await load
    expect(useStudioStore.getState().startupHydrated).toBe(true)
  })

  it("restores Image to Prompt's images from their paths, never a saved URL", async () => {
    // The host hands the path back whole under the data folder it now lives in; a
    // preview URL an older build saved still names the folder it moved from.
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession({
        imageToPrompt: {
          imagePath: "D:\\Moved\\gallery\\a.png",
          previewUrl: "asset://C:\\Old\\gallery\\a.png",
        },
      }),
    })
    await runStartupLoad(router)
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
      "D:\\Moved\\gallery\\a.png",
    ])
    expect(useStudioStore.getState().imageToPrompt).not.toHaveProperty(
      "previewUrl"
    )

    // A saved set comes back whole, in order, with its mode.
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession({
        imageToPrompt: {
          imagePaths: ["D:\\Lib\\gallery\\a.png", "D:\\Lib\\gallery\\b.png"],
          imageMode: "each",
        },
      }),
    })
    await runStartupLoad(router)
    expect(useStudioStore.getState().imageToPrompt).toMatchObject({
      imagePaths: ["D:\\Lib\\gallery\\a.png", "D:\\Lib\\gallery\\b.png"],
      imageMode: "each",
    })

    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession({
        imageToPrompt: { imagePath: null, previewUrl: "asset://x" },
      }),
    })
    await runStartupLoad(router)
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([])
  })

  it("merges the session and lifts the gate even with no detail-load effect", async () => {
    // Blueprints land before settings: selection still waits for settings.
    let releaseSettings: (s: Record<string, string>) => void = () => {}
    host.listSettings.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          releaseSettings = resolve
        })
    )
    const load = runStartupLoad(router)
    await vi.waitFor(() =>
      expect(useStudioStore.getState().blueprintsLoaded).toBe(true)
    )
    expect(useStudioStore.getState().selectedId).toBeNull()

    releaseSettings({
      selected_blueprint_id: "bp1",
      [SETTING_STUDIO_SESSION]: storedSession({
        toolsPath: "/tools/prompt-enhancer",
      }),
    })
    await load
    const s = useStudioStore.getState()
    expect(s.selectedId).toBe("bp1")
    expect(s.detail?.id).toBe("bp1")
    expect(s.controlValues).toMatchObject({ seed: 42 })
    expect(blueprintSession.pendingSession).toBeNull()
    expect(blueprintSession.suppressImagePersist).toBe(false)
    expect(s.startupHydrated).toBe(true)
  })

  it("leaves the merge to the detail-load effect when it got there first", async () => {
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession(),
    })
    let releaseDetail: () => void = () => {}
    host.getBlueprint.mockImplementation(
      (id: string) =>
        new Promise((resolve) => {
          releaseDetail = () => resolve(seedDetail(id))
        })
    )
    const load = runStartupLoad(router)
    await vi.waitFor(() =>
      expect(blueprintSession.detailPrefetch?.id).toBe("bp1")
    )
    // Stand-in for the effect: it consumed the session already.
    blueprintSession.pendingSession = null
    blueprintSession.suppressImagePersist = false
    releaseDetail()
    await load
    expect(useStudioStore.getState().detail).toBeNull()
    expect(useStudioStore.getState().startupHydrated).toBe(true)
  })

  it("drops a session whose Blueprint is gone or fails to load", async () => {
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession({ blueprintId: "removed" }),
    })
    await runStartupLoad(router)
    expect(blueprintSession.pendingSession).toBeNull()
    expect(blueprintSession.suppressImagePersist).toBe(false)
    expect(useStudioStore.getState().prompt).toBe("restored")
    expect(useStudioStore.getState().startupHydrated).toBe(true)

    useStudioStore.setState({ startupHydrated: false })
    host.getBlueprint.mockRejectedValue(new Error("detail"))
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession(),
    })
    blueprintSession.detailPrefetch = null
    await runStartupLoad(router)
    expect(blueprintSession.pendingSession).toBeNull()
    expect(useStudioStore.getState().startupHydrated).toBe(true)
  })

  it("moves a saved retired Blueprint to its successor, says so, and never leaves a stray rejection", async () => {
    const unhandled: unknown[] = []
    const onUnhandled = (reason: unknown) => unhandled.push(reason)
    process.on("unhandledRejection", onUnhandled)
    try {
      const klein = makeBlueprint({
        id: "flux2-klein-4b",
        name: "FLUX.2 klein 4B",
        category: "image",
        modelCount: 1,
        modelsReady: 1,
      })
      host.listBlueprints.mockResolvedValue([imageBp, klein])
      host.getBlueprint.mockImplementation(async (id: string) => {
        if (id === "flux-schnell")
          throw new Error("Blueprint not found: flux-schnell")
        return seedDetail(id)
      })
      host.listSettings.mockResolvedValueOnce({
        [SETTING_SELECTED_BLUEPRINT]: "flux-schnell",
      })
      useStudioStore.setState({ selectedId: null })
      blueprintSession.detailPrefetch = null
      vi.mocked(notifyInfo).mockClear()

      await runStartupLoad(router)

      expect(useStudioStore.getState().selectedId).toBe("flux2-klein-4b")
      expect(blueprintSession.preferredBlueprintId).toBe("flux2-klein-4b")
      expect(host.setSetting).toHaveBeenCalledWith(
        SETTING_SELECTED_BLUEPRINT,
        "flux2-klein-4b"
      )
      expect(notifyInfo).toHaveBeenCalledWith(
        "Flux.1 Schnell isn't available any more",
        "It was removed in an update, so FLUX.2 klein 4B is selected instead.",
        "blueprint-retired"
      )
      // Let any rejected prefetch settle before checking nothing went unhandled.
      await new Promise((r) => setTimeout(r, 0))
      expect(unhandled).toEqual([])
    } finally {
      process.off("unhandledRejection", onUnhandled)
    }
  })

  it("drops a retired LoRA from the saved stack and says so once", async () => {
    // #299 removed the Official LoRA packs; a session saved before still names one.
    host.listLoras.mockResolvedValue([makeLoraPack({ id: "my-style" })])
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession({
        loraStack: [
          { id: "cinematic-shot", strength: 1 },
          { id: "my-style", strength: 0.7 },
        ],
      }),
    })
    vi.mocked(notifyInfo).mockClear()

    await runStartupLoad(router)

    expect(useStudioStore.getState().loraStack).toEqual([
      { id: "my-style", strength: 0.7 },
    ])
    expect(notifyInfo).toHaveBeenCalledWith(
      "LoRAs left out",
      "The LoRA Cinematic Shot isn't available any more, so it was left out.",
      "lora-retired"
    )
  })

  it("puts the saved stack back even when the LoRA list is empty", async () => {
    // Before, an empty list never applied the session, so a gone LoRA vanished silently.
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession({
        loraStack: [{ id: "age-slider", strength: -2 }],
      }),
    })
    useStudioStore.setState({ loraStack: [{ id: "stale", strength: 1 }] })
    vi.mocked(notifyInfo).mockClear()

    await runStartupLoad(router)

    expect(useStudioStore.getState().loraStack).toEqual([])
    expect(notifyInfo).toHaveBeenCalledWith(
      "LoRAs left out",
      "The LoRA THE age slider isn't available any more, so it was left out.",
      "lora-retired"
    )
  })

  it("finds a saved image that is older than the first gallery page", async () => {
    const older = { at: 1, seq: 1 }
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession({
        selectedGalleryId: "old",
        followLive: false,
      }),
    })
    host.listGallery.mockImplementation(async (before, _l, filter) => {
      if (filter?.category !== "image")
        return { items: [], next: null, total: 0 }
      return before
        ? {
            items: [makeGalleryItem({ id: "old", createdAt: 1 })],
            next: null,
            total: 2,
          }
        : {
            items: [makeGalleryItem({ id: "new", createdAt: 2 })],
            next: older,
            total: 2,
          }
    })
    await runStartupLoad(router)
    await vi.waitFor(() =>
      expect(useStudioStore.getState().selectedGalleryId).toBe("old")
    )
    const s = useStudioStore.getState()
    expect(s.followLive).toBe(false)
    expect(s.gallery.map((g) => g.id)).toEqual(["new", "old"])
    expect(s.galleryPaging.image).toEqual({ next: null, unloaded: 0 })
    expect(host.listGallery).toHaveBeenLastCalledWith(
      older,
      200,
      expect.objectContaining({ category: "image" })
    )
  })

  it("leaves a pick the user made while an older saved image was loading", async () => {
    host.listSettings.mockResolvedValueOnce({
      [SETTING_STUDIO_SESSION]: storedSession({
        selectedGalleryId: "old",
        followLive: false,
      }),
    })
    let releaseOlder: () => void = () => {}
    host.listGallery.mockImplementation((before, _l, filter) => {
      if (filter?.category !== "image") {
        return Promise.resolve({ items: [], next: null, total: 0 })
      }
      if (!before) {
        return Promise.resolve({
          items: [makeGalleryItem({ id: "new", createdAt: 2 })],
          next: { at: 1, seq: 1 },
          total: 2,
        })
      }
      return new Promise((resolve) => {
        releaseOlder = () =>
          resolve({
            items: [makeGalleryItem({ id: "old", createdAt: 1 })],
            next: null,
            total: 2,
          })
      })
    })
    await runStartupLoad(router)
    // The three first pages, then the older image page.
    await vi.waitFor(() => expect(host.listGallery).toHaveBeenCalledTimes(4))
    useStudioStore.getState().selectGalleryItem("new")
    releaseOlder()
    await vi.waitFor(() =>
      expect(useStudioStore.getState().galleryPaging.image.next).toBeNull()
    )
    expect(useStudioStore.getState().selectedGalleryId).toBe("new")
  })

  it("lets writes and detail loads start if startup fails", async () => {
    host.listSettings.mockRejectedValueOnce(new Error("db"))
    await runStartupLoadSafe(router)
    expect(useStudioStore.getState().sessionLoaded).toBe(true)
    expect(blueprintSession.suppressImagePersist).toBe(false)
  })
})

describe("startup first-run gate", () => {
  beforeEach(() => {
    host.listGallery.mockResolvedValue({ items: [], next: null, total: 0 })
    host.listLoras.mockResolvedValue([])
    host.listUpscalers.mockResolvedValue([])
    host.usduNodeReady.mockResolvedValue(false)
    host.listDownloads.mockResolvedValue({
      active: null,
      paused: [],
      queued: [],
      history: [],
    })
    host.comfyuiStatus.mockResolvedValue(comfyDown)
    useStudioStore.setState({ firstRunComplete: null, blueprintsError: null })
  })

  it("reads the saved flag, whatever is installed", async () => {
    host.listSettings.mockResolvedValue({ first_run_complete: "1" })
    host.listBlueprints.mockResolvedValue([])
    host.listRuntimes.mockResolvedValue([])
    await runStartupLoad(router)
    await vi.waitFor(() =>
      expect(useStudioStore.getState().firstRunComplete).toBe(true)
    )
    expect(host.setSetting).not.toHaveBeenCalledWith("first_run_complete", "1")
  })

  it("starts first-run on a fresh install", async () => {
    host.listSettings.mockResolvedValue({})
    host.listBlueprints.mockResolvedValue([
      makeBlueprint({
        id: "bp1",
        category: "image",
        modelsReady: 0,
        modelCount: 1,
      }),
    ])
    host.listRuntimes.mockResolvedValue([])
    await runStartupLoad(router)
    await vi.waitFor(() =>
      expect(useStudioStore.getState().firstRunComplete).toBe(false)
    )
  })

  it("migrates an install from before the flag and saves it", async () => {
    host.listSettings.mockResolvedValue({})
    host.listBlueprints.mockResolvedValue([])
    host.listRuntimes.mockResolvedValue([
      {
        engine: "comfyui",
        installState: "installed",
        status: "stopped",
        installPath: "C:/comfy",
      },
    ] as never)
    await runStartupLoad(router)
    await vi.waitFor(() =>
      expect(useStudioStore.getState().firstRunComplete).toBe(true)
    )
    expect(host.setSetting).toHaveBeenCalledWith("first_run_complete", "1")
  })

  it("keeps a Catalog load error for the first-run Retry", async () => {
    host.listSettings.mockResolvedValue({})
    host.listBlueprints.mockRejectedValueOnce(new Error("catalog unreadable"))
    host.listRuntimes.mockResolvedValue([])
    await runStartupLoadSafe(router)
    expect(useStudioStore.getState().blueprintsError).toBe("catalog unreadable")
    expect(useStudioStore.getState().blueprintsLoaded).toBe(true)
    // The gate is still decided, so the splash never waits forever.
    await vi.waitFor(() =>
      expect(useStudioStore.getState().firstRunComplete).toBe(false)
    )
  })
})

describe("startup-hydrate: failures in the background tiers show", () => {
  beforeEach(() => {
    host.listSettings.mockResolvedValue({})
    host.listRuntimes.mockResolvedValue([])
    useStudioStore.setState({ gpu: null, comfyHealthy: true })
  })

  it("a failed GPU detection is reported and leaves the GPU unknown", async () => {
    host.detectGpu.mockRejectedValueOnce(new Error("probe crashed"))
    await runStartupLoad(router)
    await vi.waitFor(() =>
      expect(notify).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "Couldn't detect your GPU",
          type: "error",
        })
      )
    )
    // Unknown, not "no choice needed": the wizard and the install detect again.
    expect(useStudioStore.getState().gpu).toBeNull()
    expect(host.setSetting).not.toHaveBeenCalledWith(
      SETTING_GPU_VENDOR,
      expect.anything()
    )
  })

  it("a failed ComfyUI status check is reported and reads as not healthy", async () => {
    host.comfyuiStatus.mockRejectedValueOnce(new Error("status crashed"))
    await runStartupLoad(router)
    await vi.waitFor(() =>
      expect(notify).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "Couldn't check ComfyUI",
          type: "error",
        })
      )
    )
    expect(useStudioStore.getState().comfyHealthy).toBe(false)
  })

  it("a failed runtime list is reported instead of dropped", async () => {
    host.listRuntimes.mockRejectedValueOnce(new Error("runtimes crashed"))
    await runStartupLoad(router)
    await vi.waitFor(() =>
      expect(notify).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "Couldn't read the ComfyUI install",
          type: "error",
        })
      )
    )
  })
})

describe("startup landing mode", () => {
  const session = (toolsPath: string | null) =>
    JSON.stringify({ v: 1, blueprintId: "bp1", prompt: "p", toolsPath })
  const done = { first_run_complete: "1" }

  beforeEach(() => {
    chatFlag.on = false
    host.listBlueprints.mockResolvedValue([
      makeBlueprint({ id: "bp1", category: "image" }),
    ])
    host.listGallery.mockResolvedValue({ items: [], next: null, total: 0 })
    host.listLoras.mockResolvedValue([])
    host.listUpscalers.mockResolvedValue([])
    host.listRuntimes.mockResolvedValue([])
    host.comfyuiStatus.mockResolvedValue(comfyDown)
    useStudioStore.setState({
      lastStudioPath: "/image",
      activeChatThreadId: null,
      chatDrafts: {},
      chatSessionLoaded: false,
    })
  })

  afterEach(() => {
    chatFlag.on = false
  })

  it("reopens in Chat when it was closed in Chat (Where I left off)", async () => {
    chatFlag.on = true
    host.listSettings.mockResolvedValue({
      ...done,
      ui_last_mode: "chat",
      [SETTING_STUDIO_SESSION]: session("/tools/prompt-enhancer"),
    })
    await runStartupLoad(router)
    expect(router.replace).toHaveBeenCalledWith("/chat")
    expect(router.replace).not.toHaveBeenCalledWith("/tools/prompt-enhancer")
    // Switching to Studio still goes back to the Tools page the session had open.
    expect(useStudioStore.getState().lastStudioPath).toBe(
      "/tools/prompt-enhancer"
    )
  })

  it("reopens where it was left with the flag as the app ships it", async () => {
    chatFlag.on = null
    host.listSettings.mockResolvedValue({
      ...done,
      ui_last_mode: "studio",
      [SETTING_STUDIO_SESSION]: session("/tools/prompt-enhancer"),
    })
    await runStartupLoad(router)
    // A user who was on Tools still comes back to Tools.
    expect(router.replace).toHaveBeenCalledWith("/tools/prompt-enhancer")
    expect(router.replace).not.toHaveBeenCalledWith("/chat")

    router.replace.mockClear()
    host.listSettings.mockResolvedValue({ ...done, ui_last_mode: "chat" })
    await runStartupLoad(router)
    expect(router.replace).toHaveBeenCalledWith("/chat")
  })

  it("reopens in Studio, on its last page, when it was closed in Studio or never saved a mode", async () => {
    chatFlag.on = true
    const saved: Record<string, string>[] = [
      { ui_last_mode: "studio" },
      { start_in: "last", ui_last_mode: "studio" },
      // An install from before Chat.
      {},
    ]
    for (const mode of saved) {
      router.replace.mockClear()
      host.listSettings.mockResolvedValue({
        ...done,
        ...mode,
        [SETTING_STUDIO_SESSION]: session("/tools/image-to-prompt"),
      })
      await runStartupLoad(router)
      expect(router.replace).not.toHaveBeenCalledWith("/chat")
      expect(router.replace).toHaveBeenCalledWith("/tools/image-to-prompt")
      expect(useStudioStore.getState().lastStudioPath).toBe(
        "/tools/image-to-prompt"
      )
    }
  })

  it("opens in the mode Start in forces, wherever it was left", async () => {
    chatFlag.on = true
    host.listSettings.mockResolvedValue({
      ...done,
      start_in: "chat",
      ui_last_mode: "studio",
    })
    await runStartupLoad(router)
    expect(router.replace).toHaveBeenCalledWith("/chat")

    router.replace.mockClear()
    host.listSettings.mockResolvedValue({
      ...done,
      start_in: "studio",
      ui_last_mode: "chat",
    })
    await runStartupLoad(router)
    expect(router.replace).not.toHaveBeenCalledWith("/chat")
    // The app is in Studio now: Where I left off, picked later, reopens Studio, not Chat.
    expect(host.setSetting).toHaveBeenCalledWith("ui_last_mode", "studio")
  })

  it("leaves the last mode alone when launch opens where the app was left", async () => {
    chatFlag.on = true
    for (const mode of ["chat", "studio"]) {
      host.setSetting.mockClear()
      host.listSettings.mockResolvedValue({ ...done, ui_last_mode: mode })
      await runStartupLoad(router)
      expect(host.setSetting).not.toHaveBeenCalledWith(
        "ui_last_mode",
        expect.anything()
      )
    }
  })

  it("no longer forces the start mode an older build saved during setup", async () => {
    chatFlag.on = true
    host.listSettings.mockResolvedValue({
      ...done,
      start_mode: "studio",
      ui_last_mode: "chat",
    })
    await runStartupLoad(router)
    expect(router.replace).toHaveBeenCalledWith("/chat")
  })

  it("leaves landing to setup until it is done", async () => {
    chatFlag.on = true
    host.listSettings.mockResolvedValue({
      start_in: "chat",
      ui_last_mode: "chat",
    })
    await runStartupLoad(router)
    expect(router.replace).not.toHaveBeenCalledWith("/chat")
  })

  it("opens in Studio while Chat is off, and leaves the Chat session alone", async () => {
    host.listSettings.mockResolvedValue({
      ...done,
      start_in: "chat",
      ui_last_mode: "chat",
      ui_chat_session_v1: JSON.stringify({
        v: 1,
        threadId: "t1",
        drafts: { t1: { text: "hi", pictures: [] } },
      }),
    })
    await runStartupLoad(router)
    expect(router.replace).not.toHaveBeenCalledWith("/chat")
    const s = useStudioStore.getState()
    expect(s.chatSessionLoaded).toBe(false)
    expect(s.chatDrafts).toEqual({})
    expect(s.activeChatThreadId).toBeNull()
  })

  it("puts the Chat session back while Chat is on", async () => {
    chatFlag.on = true
    host.listSettings.mockResolvedValue({
      ...done,
      ui_last_mode: "chat",
      ui_chat_session_v1: JSON.stringify({
        v: 1,
        threadId: "t1",
        drafts: { t1: { text: "make it blue", pictures: [] } },
      }),
    })
    await runStartupLoad(router)
    await vi.waitFor(() =>
      expect(useStudioStore.getState().chatThreadView?.thread.id).toBe("t1")
    )
    const s = useStudioStore.getState()
    expect(s.chatSessionLoaded).toBe(true)
    expect(s.activeChatThreadId).toBe("t1")
    expect(s.chatDrafts.t1?.text).toBe("make it blue")
  })
})
