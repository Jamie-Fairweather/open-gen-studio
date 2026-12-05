/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { act, renderHook } from "@testing-library/react"

const { storeApi, previewItem } = vi.hoisted(() => {
  let state: Record<string, unknown> = {}
  const previewItem = {
    current: { id: "g1", path: "/a.png" } as {
      id: string
      path: string
    } | null,
  }
  const storeApi = {
    getState: () => state,
    setState: (partial: Record<string, unknown>) => {
      state = { ...state, ...partial }
    },
    reset: (next: Record<string, unknown>) => {
      state = next
    },
  }
  return { storeApi, previewItem }
})

vi.mock("./store", () => ({
  useStudioStore: Object.assign(
    (sel: (s: Record<string, unknown>) => unknown) => sel(storeApi.getState()),
    {
      getState: () => storeApi.getState(),
      setState: (p: Record<string, unknown>) => storeApi.setState(p),
    }
  ),
  useStudioSelector: (sel: (s: Record<string, unknown>) => unknown) =>
    sel(storeApi.getState()),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({})
})

vi.mock("./selectors", () => ({
  selectShowAdvancedRail: () => true,
  selectShowGalleryRail: () => true,
  selectStudioLabel: () => "Image",
  selectCanGenerate: (s: Record<string, unknown>) => s.studioTab === "image",
  selectStageInsetLeft: () => 0,
  selectStageInsetRight: () => 0,
  // A narrow window that keeps the gallery and collapses the advanced rail.
  selectAdvancedRailOpen: () => false,
  selectGalleryRailOpen: (s: Record<string, unknown>) => Boolean(s.galleryOpen),
  selectStageDims: () => ({ width: 512, height: 512 }),
  selectPreviewItem: () => previewItem.current,
  selectShowLiveStage: (s: Record<string, unknown>) =>
    Boolean(s.followLive) && Boolean(s.livePreviewSrc || s.pendingPreviewSrc),
  selectCanStepStage: () => false,
  selectSelected: () => ({ id: "bp1" }),
  selectAdvancedControls: () => [],
  selectGallerySeed: () => 1,
  selectSupportsLoras: () => true,
  selectActiveArch: () => "z-image",
  selectCanEdit: () => false,
  selectActiveLoraStack: () => [],
  selectSkippedLoraStack: () => [],
  selectHelperLoras: () => [],
  selectLoraInstallingKey: () => null,
  selectLoraQueuedKeys: () => [],
  selectUpscaleInstallingId: () => null,
  selectUpscaleQueuedIds: () => [],
  selectUpscalePendingIds: () => [],
  selectControlModel: () => "fun-union.safetensors",
  selectControlModelBusyIds: () => [],
  selectTabGallery: () => [],
  selectTabGalleryPaging: () => ({ next: null, unloaded: 0 }),
  selectTabGalleryCount: () => 0,
  selectStageBatchSlots: () => [],
  selectShowVariationsGrid: (s: Record<string, unknown>) =>
    s.stageView === "grid",
}))

import { useMediaStageProps } from "./use-media-stage-props"
import { useAdvancedRailProps } from "./use-advanced-rail-props"
import { useGalleryRailProps } from "./use-gallery-rail-props"

describe("studio use-*-props", () => {
  beforeEach(() => {
    previewItem.current = { id: "g1", path: "/a.png" }
    storeApi.reset({
      followLive: false,
      livePreviewSrc: null,
      pendingPreviewSrc: null,
      promotePendingPreview: vi.fn(),
      enterFollowLive: vi.fn(),
      setStageView: vi.fn(),
      stageView: "single",
      jobQueue: [],
      studioTab: "image",
      advancedOpen: true,
      galleryOpen: true,
      selectedGalleryId: null,
      controlValues: {},
      setControlValues: vi.fn(),
      setAdvancedOpen: vi.fn(),
      setGalleryOpen: vi.fn(),
      loraPacks: [],
      setLoraStack: vi.fn(),
      setLoraPickerOpen: vi.fn(),
      beginLoraInstall: vi.fn(),
      upscaleEnabled: false,
      setUpscaleEnabled: vi.fn(),
      upscaleModelId: "",
      setUpscaleModelId: vi.fn(),
      usduEnabled: false,
      setUsduEnabled: vi.fn(),
      usduScale: 2,
      setUsduScale: vi.fn(),
      usduSteps: 8,
      setUsduSteps: vi.fn(),
      usduDenoise: 0.15,
      setUsduDenoise: vi.fn(),
      upscaleModels: [],
      usduReady: false,
      beginUpscaleInstall: vi.fn(),
      beginUsduInstall: vi.fn(),
      selectGalleryItem: vi.fn(),
      handleDeleteGalleryItem: vi.fn(),
      handleCopyGalleryImage: vi.fn(),
      handleRevealGalleryItem: vi.fn(),
      handleReuseGalleryPrompt: vi.fn(),
      handleReuseGallerySettings: vi.fn(),
      openImageToPrompt: vi.fn(),
      blueprints: [],
    })
  })

  it("puts an example prompt from the empty stage in the prompt box", () => {
    const setPrompt = vi.fn()
    storeApi.setState({ setPrompt })
    const { result } = renderHook(() => useMediaStageProps())
    expect(result.current.canGenerate).toBe(true)
    result.current.applyExamplePrompt("a red fox")
    expect(setPrompt).toHaveBeenCalledWith("a red fox")
  })

  it("shows the picked image while browsing the gallery", () => {
    const { result } = renderHook(() => useMediaStageProps())
    expect(result.current.showLiveStage).toBe(false)
    expect(result.current.stageSrc).toBe("asset:///a.png")
    expect(result.current.showLiveGhost).toBe(false)
  })

  it("while following live, shows the newest frame, else the pending one", () => {
    storeApi.setState({
      followLive: true,
      livePreviewSrc: "/live.png",
      pendingPreviewSrc: "/p.png",
    })
    const { result, rerender } = renderHook(() => useMediaStageProps())
    expect(result.current.showLiveStage).toBe(true)
    expect(result.current.stageSrc).toBe("/live.png")
    expect(result.current.showLiveGhost).toBe(true)

    act(() => storeApi.setState({ livePreviewSrc: null }))
    rerender()
    expect(result.current.stageSrc).toBe("/p.png")
  })

  it("with nothing on stage, the lightbox can't open", () => {
    previewItem.current = null
    const { result } = renderHook(() => useMediaStageProps())
    expect(result.current.stageSrc).toBeNull()
    act(() => {
      result.current.setLightboxOpen(true)
    })
    expect(result.current.lightboxOpen).toBe(false)
  })

  it("switches between one image and the variations grid", () => {
    const setStageView = vi.fn()
    const selectGalleryItem = vi.fn()
    const enterFollowLive = vi.fn()
    storeApi.setState({ setStageView, selectGalleryItem, enterFollowLive })
    const { result, rerender } = renderHook(() => useMediaStageProps())
    expect(result.current.showVariationsGrid).toBe(false)
    act(() => result.current.toggleVariationsGrid())
    expect(setStageView).toHaveBeenLastCalledWith("grid")

    act(() => storeApi.setState({ stageView: "grid" }))
    rerender()
    expect(result.current.showVariationsGrid).toBe(true)
    act(() => result.current.toggleVariationsGrid())
    expect(setStageView).toHaveBeenLastCalledWith("single")

    // Picking a tile shows that image, or the one being made, on its own.
    act(() => result.current.showVariation("g2"))
    expect(selectGalleryItem).toHaveBeenCalledWith("g2")
    expect(setStageView).toHaveBeenLastCalledWith("single")
    act(() => result.current.showLiveVariation())
    expect(enterFollowLive).toHaveBeenCalledTimes(1)
    expect(setStageView).toHaveBeenLastCalledWith("single")
  })

  it("fades the old still while a followed generate has no frame yet", () => {
    const { result, rerender } = renderHook(() => useMediaStageProps())
    expect(result.current.waitingForFirstFrame).toBe(false)

    act(() =>
      storeApi.setState({
        followLive: true,
        jobQueue: [{ jobId: "g", kind: "generate", status: "running" }],
      })
    )
    rerender()
    expect(result.current.waitingForFirstFrame).toBe(true)

    // The first frame is on stage: nothing old is showing.
    act(() => storeApi.setState({ livePreviewSrc: "/f1.png" }))
    rerender()
    expect(result.current.waitingForFirstFrame).toBe(false)

    // Paused, or browsing the gallery: the still is what the user picked.
    act(() =>
      storeApi.setState({
        livePreviewSrc: null,
        jobQueue: [{ jobId: "g", kind: "generate", status: "paused" }],
      })
    )
    rerender()
    expect(result.current.waitingForFirstFrame).toBe(false)
    act(() =>
      storeApi.setState({
        followLive: false,
        jobQueue: [{ jobId: "g", kind: "generate", status: "running" }],
      })
    )
    rerender()
    expect(result.current.waitingForFirstFrame).toBe(false)
  })

  it("keys the lightbox on what it shows, not on each live frame's URL", () => {
    const { result, rerender } = renderHook(() => useMediaStageProps())
    expect(result.current.lightboxKey).toBe("g1")

    act(() => {
      result.current.setLightboxOpen(true)
      storeApi.setState({ followLive: true, livePreviewSrc: "/f1.png?t=1" })
    })
    rerender()
    expect(result.current.lightboxKey).toBe("live")
    expect(result.current.lightboxOpen).toBe(true)

    // A new preview frame changes the URL but not the key, so zoom survives.
    act(() => storeApi.setState({ livePreviewSrc: "/f2.png?t=2" }))
    rerender()
    expect(result.current.stageSrc).toBe("/f2.png?t=2")
    expect(result.current.lightboxKey).toBe("live")
    expect(result.current.lightboxOpen).toBe(true)
  })

  it("closes the lightbox for good when the stage empties (a failed job)", () => {
    previewItem.current = null
    storeApi.setState({ followLive: true, livePreviewSrc: "/f1.png?t=1" })
    const { result, rerender } = renderHook(() => useMediaStageProps())
    act(() => result.current.setLightboxOpen(true))
    expect(result.current.lightboxOpen).toBe(true)

    // The job fails: live preview cleared, nothing selected.
    act(() => storeApi.setState({ livePreviewSrc: null }))
    rerender()
    expect(result.current.stageSrc).toBeNull()
    expect(result.current.lightboxOpen).toBe(false)

    // The next run's first frame must not pop the lightbox open by itself.
    act(() => storeApi.setState({ livePreviewSrc: "/g1.png?t=3" }))
    rerender()
    expect(result.current.stageSrc).toBe("/g1.png?t=3")
    expect(result.current.lightboxOpen).toBe(false)
  })

  it("the rails show what their selectors say, not the raw store flags", () => {
    const { result: a } = renderHook(() => useAdvancedRailProps())
    expect(a.current.studioTab).toBe("image")
    expect(a.current.selected).toEqual({ id: "bp1" })
    // Open in the store, but what shows is what the selector says.
    expect(a.current.advanced.open).toBe(false)
    // The ControlNet model that fits the Blueprint, not the raw hand pick.
    expect(a.current.controlNet.controlModel).toBe("fun-union.safetensors")

    const { result: g } = renderHook(() => useGalleryRailProps())
    expect(g.current.tabGallery).toEqual([])
    expect(g.current.gallery.open).toBe(true)
    expect(g.current.gallery.hasMore).toBe(false)
    expect(g.current.gallery.total).toBe(0)
  })

  it("offers the installed edit Blueprints while the active one can't edit", () => {
    const blueprint = (id: string, arch: string, extra = {}) => ({
      id,
      name: id,
      category: "image",
      arch,
      modelCount: 1,
      modelsReady: 1,
      ...extra,
    })
    storeApi.setState({
      blueprints: [
        blueprint("klein", "flux2"),
        blueprint("qwen-edit", "qwen-image", { flowType: "edit" }),
        // Plain Qwen-Image can't edit; neither can one not installed.
        blueprint("qwen", "qwen-image"),
        blueprint("dev", "flux2", { modelsReady: 0 }),
        blueprint("sdxl", "sdxl"),
      ],
    })
    const { result } = renderHook(() => useGalleryRailProps())
    expect(result.current.imageActions.canEdit).toBe(false)
    expect(result.current.imageActions.editBlueprints).toEqual([
      { id: "klein", name: "klein" },
      { id: "qwen-edit", name: "qwen-edit" },
    ])
  })
})
