/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach, afterEach } from "vitest"
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { useEffect } from "react"

const stage = {
  showLiveStage: false,
  livePreviewSrc: null as string | null,
  pendingPreviewSrc: null as string | null,
  previewItem: { id: "g1", path: "/a.png" } as {
    id: string
    path: string
    metadataJson?: string
  } | null,
  stageDims: { width: 512, height: 512 },
  studioLabel: "Image",
  setLightboxOpen: vi.fn(),
  promotePendingPreview: vi.fn(),
  stageInsetLeft: 0,
  stageInsetRight: 0,
  showAdvancedRail: true,
  showGalleryRail: true,
  showLiveGhost: true,
  followLive: false,
  enterFollowLive: vi.fn(),
  stageSrc: "asset:///a.png" as string | null,
  lightboxOpen: false,
  lightboxKey: "g1" as string | null,
  canStepBack: false,
  canStepForward: false,
  stepStage: vi.fn(async () => {}),
  deleteGalleryItem: vi.fn(),
  batchSlots: [] as unknown[],
  showVariationsGrid: false,
  selectedGalleryId: "g1" as string | null,
  toggleVariationsGrid: vi.fn(),
  showVariation: vi.fn(),
  showLiveVariation: vi.fn(),
}

/** The selected Blueprint; `modelsReady` below `modelCount` reads as not installed. */
const selected = { id: "bp1", modelCount: 1, modelsReady: 0 }

const advanced = {
  open: true,
  setOpen: vi.fn((fn) => (typeof fn === "function" ? fn(false) : fn)),
  controlValues: { width: 512, height: 512 },
  setControlValues: vi.fn(),
  loraPacks: [],
  setLoraStack: vi.fn(),
  setLoraPickerOpen: vi.fn(),
  beginLoraInstall: vi.fn(async () => {}),
  upscaleEnabled: false,
  setUpscaleEnabled: vi.fn(),
  upscaleModelId: "m1",
  setUpscaleModelId: vi.fn(),
  usduEnabled: false,
  setUsduEnabled: vi.fn(),
  usduScale: 2 as const,
  setUsduScale: vi.fn(),
  usduSteps: 8,
  setUsduSteps: vi.fn(),
  usduDenoise: 0.15,
  setUsduDenoise: vi.fn(),
  upscaleModels: [
    { id: "supir", kind: "supir", name: "SUPIR" },
    { id: "other-up", kind: "esrgan", name: "Other" },
  ],
  usduReady: true,
  beginUpscaleInstall: vi.fn(async () => {}),
  beginUsduInstall: vi.fn(async () => {}),
}

const controlNet = {
  controlImage: { path: "C:/uploads/upload_1.png" } as { path: string } | null,
  controlType: "depth",
  setControlType: vi.fn(),
  controlModel: "union.safetensors",
  setControlModel: vi.fn(),
  controlStrength: 0.8,
  setControlStrength: vi.fn(),
  controlNetModels: ["union.safetensors"],
  setControlImage: vi.fn(),
  handleControlImageFile: vi.fn(async () => {}),
  handleControlImagePaste: vi.fn(async () => {}),
  loadControlNetModels: vi.fn(async () => {}),
  openControlNetModelsFolder: vi.fn(async () => {}),
  controlPreprocess: true,
  setControlPreprocess: vi.fn(),
  controlModelsCatalog: [] as unknown[],
  loadControlModels: vi.fn(async () => {}),
  beginControlModelInstall: vi.fn(async () => {}),
}

const styleReference = {
  styleImage: { path: "C:/gallery/look.png", sourceId: "g9" } as {
    path: string
    sourceId: string | null
  } | null,
  setStyleImage: vi.fn(),
  styleStrength: 0.7,
  setStyleStrength: vi.fn(),
  handleStyleImageFile: vi.fn(async () => {}),
  handleStyleImagePaste: vi.fn(async () => {}),
}
/** Props of the last AdvancedControls render. */
let advancedProps: Record<string, unknown> = {}
/** The tab the advanced rail is shown for. */
let railTab = "image"

const gallery = {
  open: true,
  setOpen: vi.fn((fn) => (typeof fn === "function" ? fn(false) : fn)),
  selectedId: "g1",
  selectItem: vi.fn(),
  onDelete: vi.fn(),
  onCopy: vi.fn(async () => {}),
  onReveal: vi.fn(),
  onReusePrompt: vi.fn(),
  onReuseSettings: vi.fn(),
  onImageToPrompt: vi.fn(),
  openImageToPrompt: vi.fn(),
  onVary: vi.fn(),
  onUseAsControl: vi.fn(),
  onInpaint: vi.fn(),
  hasMore: false,
  total: 1,
  onLoadMore: vi.fn(async () => false),
}
/** Props of the last GalleryPanel render. */
let galleryProps: Record<string, unknown> = {}
/** Props of the last FullscreenGallery render. */
let fullscreenProps: Record<string, unknown> = {}
/** How many times an ImageLightbox has mounted (a key change remounts it). */
let lightboxMounts = 0
/** Props of the last ImageLightbox render. */
let lightboxProps: Record<string, unknown> = {}

vi.mock("./use-media-stage-props", () => ({
  useMediaStageProps: () => stage,
}))
const useRailsFitWindow = vi.hoisted(() => vi.fn())
vi.mock("./use-rails-fit-window", () => ({ useRailsFitWindow }))
vi.mock("./use-advanced-rail-props", () => ({
  useAdvancedRailProps: () => ({
    studioTab: railTab,
    selected,
    advanced,
    controlNet,
    styleReference,
    controlModelBusyIds: ["sd15-canny"],
    advancedControls: [],
    gallerySeed: null,
    supportsLoras: true,
    activeArch: "z-image",
    activeLoraStack: [{ id: "l1", strength: 1 }],
    loraInstallingKey: null,
    loraQueuedKeys: [],
    upscaleInstallingId: null,
    upscaleQueuedIds: [],
    upscalePendingIds: [],
  }),
}))
vi.mock("./use-gallery-rail-props", async (importOriginal) => ({
  // The real shared view, so the rail gets what the store bindings say.
  ...(await importOriginal<typeof import("./use-gallery-rail-props")>()),
  useGalleryRailProps: () => ({
    gallery,
    tabGallery: [{ id: "g1", path: "/a.png" }],
  }),
}))
vi.mock("@/components/workspace", () => ({
  AdvancedControls: (props: Record<string, unknown>) => (
    <div
      ref={() => void (advancedProps = props)}
      data-testid="advanced-controls-root"
      data-refine-w={String(props.refineWidth ?? "")}
      data-refine-h={String(props.refineHeight ?? "")}
    >
      <button
        type="button"
        onClick={() =>
          (props.onInstallLoraVariant as (id: string, arch: string) => void)(
            "l1",
            "z-image"
          )
        }
      >
        install-lora
      </button>
      <button
        type="button"
        onClick={() =>
          (props.onInstallLoraVariant as (id: string, arch: string) => void)(
            "l1",
            "not-arch"
          )
        }
      >
        install-bad-arch
      </button>
      <button
        type="button"
        onClick={() =>
          (props.onUpscaleModelIdChange as (id: string) => void)("supir")
        }
      >
        pick-supir
      </button>
      <button
        type="button"
        onClick={() =>
          (props.onUpscaleModelIdChange as (id: string) => void)("other-up")
        }
      >
        pick-other-up
      </button>
      <button
        type="button"
        onClick={() => (props.onInstallUpscaler as (id: string) => void)("m1")}
      >
        install-up
      </button>
      <button
        type="button"
        onClick={() => (props.onEnsureUsdu as () => void)()}
      >
        ensure-usdu
      </button>
      <button
        type="button"
        onClick={() => (props.onOpenLoraLibrary as () => void)()}
      >
        open-lora
      </button>
    </div>
  ),
  AdvancedPanel: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
  FullscreenGallery: (props: Record<string, unknown>) => {
    fullscreenProps = props
    return props.open ? (
      <div
        role="dialog"
        aria-label="full-screen gallery"
        data-slot="fullscreen-gallery"
      >
        <button
          type="button"
          onClick={() => (props.onOpenChange as (o: boolean) => void)(false)}
        >
          close-fullscreen
        </button>
      </div>
    ) : null
  },
  GalleryPanel: (props: Record<string, unknown>) => (
    <div ref={() => void (galleryProps = props)}>
      <button
        type="button"
        onClick={() =>
          (props.onImageToPrompt as (i: { path: string }) => void)({
            path: "/a.png",
          })
        }
      >
        tip
      </button>
      <button
        type="button"
        onClick={() => (props.onSelectLive as () => void)()}
      >
        live
      </button>
    </div>
  ),
  ImageLightbox: function ImageLightbox(props: {
    onImageToPrompt?: () => void
    onOpenChange: (o: boolean) => void
  }) {
    useEffect(() => {
      lightboxMounts += 1
    }, [])
    lightboxProps = props
    return (
      <button
        type="button"
        onClick={() => {
          props.onImageToPrompt?.()
          props.onOpenChange(false)
        }}
      >
        lightbox
      </button>
    )
  },
  StudioPromptBar: () => <div>prompt</div>,
  VariationsGrid: (props: {
    slots: unknown[]
    onSelectImage: (id: string) => void
  }) => (
    <button type="button" onClick={() => props.onSelectImage("g2")}>
      grid of {props.slots.length}
    </button>
  ),
}))
vi.mock("./media-stage", () => ({
  MediaStage: (props: { onOpenLightbox: () => void }) => (
    <button type="button" onClick={props.onOpenLightbox}>
      stage
    </button>
  ),
}))
vi.mock("@/lib/host", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/host")>()),
  gallerySrc: (p: string) => `asset://${p}`,
  galleryImageSrc: (item: { path: string }) => `asset://${item.path}`,
}))
vi.mock("@/components/shell", () => ({
  SIDE_RAIL_WIDTH: "320px",
  SideRailHandle: ({
    children,
    onClick,
    count,
    "aria-label": label,
  }: {
    children: React.ReactNode
    onClick: () => void
    count?: number | string
    "aria-label"?: string
  }) => (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      data-count={count}
    >
      {children}
    </button>
  ),
}))
vi.mock("@/lib/arch", () => ({
  isRecipeArch: (a: string) => a === "z-image",
  RECIPE_ARCH_PROFILES: { "z-image": { inpaint: true } },
}))

import { MediaWorkspace } from "./media-workspace"

describe("MediaWorkspace", () => {
  beforeEach(() => {
    cleanup()
    vi.clearAllMocks()
    stage.followLive = false
    stage.showLiveStage = false
    stage.showAdvancedRail = true
    stage.showGalleryRail = true
    stage.previewItem = { id: "g1", path: "/a.png" }
    stage.stageSrc = "asset:///a.png"
    stage.lightboxKey = "g1"
    stage.canStepBack = false
    stage.canStepForward = false
    advanced.open = true
    gallery.open = true
    gallery.hasMore = false
    gallery.total = 1
    selected.modelsReady = 0
    advanced.controlValues = { width: 512, height: 512 }
    stage.batchSlots = []
    stage.showVariationsGrid = false
  })
  afterEach(() => cleanup())

  it("offers the variations grid only for a batch, and shows it in place of the stage", async () => {
    render(<MediaWorkspace />)
    // A single image: no grid toggle.
    expect(screen.queryByLabelText(/Variations grid/)).not.toBeInTheDocument()
    cleanup()

    stage.batchSlots = [{ id: "g1", path: "/a.png" }, "live", "queued"]
    render(<MediaWorkspace />)
    const toggle = screen.getByLabelText("Variations grid (3 images)")
    expect(toggle).toHaveAttribute("aria-pressed", "false")
    expect(screen.getByText("stage")).toBeInTheDocument()
    await userEvent.click(toggle)
    expect(stage.toggleVariationsGrid).toHaveBeenCalledTimes(1)
    cleanup()

    stage.showVariationsGrid = true
    render(<MediaWorkspace />)
    expect(screen.queryByText("stage")).not.toBeInTheDocument()
    expect(screen.getByLabelText("Variations grid (3 images)")).toHaveAttribute(
      "aria-pressed",
      "true"
    )
    await userEvent.click(screen.getByText("grid of 3"))
    expect(stage.showVariation).toHaveBeenCalledWith("g2")
  })

  it("hands the ControlNet frame the store's state and actions, on the Image tab only", () => {
    const r = render(<MediaWorkspace />)
    const props = advancedProps.controlNet as Record<string, unknown> & {
      onFile: (f: File) => void
      onPasteImage: () => void
      onClear: () => void
      onOpenModelsFolder: () => void
    }
    expect(props).toMatchObject({
      arch: "z-image",
      imageSrc: "asset://C:/uploads/upload_1.png",
      controlType: "depth",
      model: "union.safetensors",
      models: ["union.safetensors"],
      strength: 0.8,
      onControlTypeChange: controlNet.setControlType,
      onModelChange: controlNet.setControlModel,
      onStrengthChange: controlNet.setControlStrength,
      // Stable, so the frame's first-load effect runs once.
      onRefreshModels: controlNet.loadControlNetModels,
      preprocess: true,
      onPreprocessChange: controlNet.setControlPreprocess,
      catalog: controlNet.controlModelsCatalog,
      busyIds: ["sd15-canny"],
      onLoadCatalog: controlNet.loadControlModels,
    })
    ;(props.onInstallModel as (id: string) => void)("sd15-depth")
    expect(controlNet.beginControlModelInstall).toHaveBeenCalledWith(
      "sd15-depth"
    )
    const file = new File(["x"], "a.png", { type: "image/png" })
    props.onFile(file)
    expect(controlNet.handleControlImageFile).toHaveBeenCalledWith(file)
    props.onPasteImage()
    expect(controlNet.handleControlImagePaste).toHaveBeenCalled()
    props.onClear()
    expect(controlNet.setControlImage).toHaveBeenCalledWith(null)
    props.onOpenModelsFolder()
    expect(controlNet.openControlNetModelsFolder).toHaveBeenCalled()
    r.unmount()

    controlNet.controlImage = null
    railTab = "video"
    const v = render(<MediaWorkspace />)
    expect(advancedProps.controlNet).toBeUndefined()
    v.unmount()
    railTab = "image"
    render(<MediaWorkspace />)
    expect((advancedProps.controlNet as { imageSrc: unknown }).imageSrc).toBe(
      null
    )
    controlNet.controlImage = { path: "C:/uploads/upload_1.png" }
  })

  it("hands the style reference frame the store's state and actions, on the Image tab only", () => {
    const r = render(<MediaWorkspace />)
    const props = advancedProps.styleReference as Record<string, unknown> & {
      onFile: (f: File) => void
      onPasteImage: () => void
      onClear: () => void
      onInstallModel: (id: string) => void
    }
    expect(props).toMatchObject({
      arch: "z-image",
      imageSrc: "asset://C:/gallery/look.png",
      strength: 0.7,
      onStrengthChange: styleReference.setStyleStrength,
      catalog: controlNet.controlModelsCatalog,
      busyIds: ["sd15-canny"],
      onLoadCatalog: controlNet.loadControlModels,
    })
    const file = new File(["x"], "a.png", { type: "image/png" })
    props.onFile(file)
    expect(styleReference.handleStyleImageFile).toHaveBeenCalledWith(file)
    props.onPasteImage()
    expect(styleReference.handleStyleImagePaste).toHaveBeenCalled()
    props.onClear()
    expect(styleReference.setStyleImage).toHaveBeenCalledWith(null)
    props.onInstallModel("style-flux-redux")
    expect(controlNet.beginControlModelInstall).toHaveBeenCalledWith(
      "style-flux-redux"
    )
    r.unmount()

    railTab = "video"
    render(<MediaWorkspace />)
    expect(advancedProps.styleReference).toBeUndefined()
    railTab = "image"
  })

  it("wires rails, controls, lightbox", async () => {
    const r1 = render(<MediaWorkspace />)
    expect(screen.getByText("prompt")).toBeInTheDocument()
    await userEvent.click(screen.getByText("stage"))
    expect(stage.setLightboxOpen).toHaveBeenCalledWith(true)
    // Rails collapse on narrow windows: the workspace keeps the store told.
    expect(useRailsFitWindow).toHaveBeenCalled()
    // Each handle sets what it shows the opposite way, not a flip of the saved choice
    // (a rail collapsed by a narrow window is still "open" in the store).
    await userEvent.click(screen.getByLabelText("Close advanced"))
    expect(advanced.setOpen).toHaveBeenLastCalledWith(false)
    await userEvent.click(screen.getByLabelText("Close gallery"))
    expect(gallery.setOpen).toHaveBeenLastCalledWith(false)

    advanced.open = false
    gallery.open = false
    const rClosed = render(<MediaWorkspace />)
    await userEvent.click(rClosed.getByLabelText("Open advanced"))
    expect(advanced.setOpen).toHaveBeenLastCalledWith(true)
    await userEvent.click(rClosed.getByLabelText("Open gallery"))
    expect(gallery.setOpen).toHaveBeenLastCalledWith(true)
    rClosed.unmount()
    advanced.open = true
    gallery.open = true

    advanced.controlValues = { width: 0, height: Number.NaN }
    cleanup()
    const rDims = render(<MediaWorkspace />)
    const controls = rDims.container.querySelector(
      '[data-testid="advanced-controls-root"]'
    )
    expect(controls?.getAttribute("data-refine-w")).toBe("512")
    expect(controls?.getAttribute("data-refine-h")).toBe("512")
    rDims.unmount()
    advanced.controlValues = { width: 512, height: 512 }

    const r1b = render(<MediaWorkspace />)
    await userEvent.click(r1b.getByText("install-lora"))
    expect(advanced.beginLoraInstall).toHaveBeenCalled()
    await userEvent.click(r1b.getByText("install-bad-arch"))
    await userEvent.click(r1b.getByText("pick-supir"))
    expect(advanced.setUpscaleModelId).toHaveBeenCalledWith("supir")
    expect(advanced.setUsduEnabled).toHaveBeenCalledWith(false)
    await userEvent.click(r1b.getByText("pick-other-up"))
    expect(advanced.setUpscaleModelId).toHaveBeenCalledWith("other-up")
    await userEvent.click(r1b.getByText("install-up"))
    expect(advanced.beginUpscaleInstall).toHaveBeenCalled()
    await userEvent.click(r1b.getByText("ensure-usdu"))
    expect(advanced.beginUsduInstall).toHaveBeenCalled()
    await userEvent.click(r1b.getByText("open-lora"))
    expect(advanced.setLoraPickerOpen).toHaveBeenCalledWith(true)

    await userEvent.click(r1b.getByText("tip"))
    expect(gallery.onImageToPrompt).toHaveBeenCalledWith({ path: "/a.png" })
    // The store's own action, not a fresh arrow each render (tiles stay memoised).
    expect(galleryProps.onImageToPrompt).toBe(gallery.onImageToPrompt)
    expect(galleryProps.onLoadMore).toBe(gallery.onLoadMore)
    await userEvent.click(r1b.getByText("live"))
    expect(stage.enterFollowLive).toHaveBeenCalled()
    await userEvent.click(r1b.getByText("lightbox"))
    r1.unmount()
    r1b.unmount()

    stage.followLive = true
    const r2 = render(<MediaWorkspace />)
    await userEvent.click(screen.getByText("live"))
    expect(gallery.selectItem).toHaveBeenCalled()
    r2.unmount()

    stage.showLiveStage = true
    stage.previewItem = { id: "g1", path: "/a.png" }
    gallery.openImageToPrompt.mockClear()
    render(<MediaWorkspace />)
    await userEvent.click(screen.getByText("lightbox"))
    expect(gallery.openImageToPrompt).not.toHaveBeenCalled()

    stage.showAdvancedRail = false
    stage.showGalleryRail = false
    stage.stageSrc = null
    stage.previewItem = null
    advanced.controlValues = { width: Number.NaN, height: Number.NaN }
    selected.modelsReady = 1
    cleanup()
    const rMinimal = render(<MediaWorkspace />)
    expect(rMinimal.queryByText("install-lora")).toBeNull()
    expect(rMinimal.queryByText("lightbox")).toBeNull()
  })

  it("keeps one lightbox open across frames and images, and tells it what it shows", () => {
    stage.showLiveStage = true
    stage.stageSrc = "asset:///live.png?t=1"
    stage.lightboxKey = "live"
    lightboxMounts = 0
    const { rerender } = render(<MediaWorkspace />)
    expect(lightboxMounts).toBe(1)
    expect(lightboxProps.viewKey).toBe("live")

    stage.stageSrc = "asset:///live.png?t=2"
    rerender(<MediaWorkspace />)
    expect(lightboxMounts).toBe(1)

    // Stepping to an image resets the view inside the same lightbox: a remount
    // would replay its open animation on every arrow press.
    stage.showLiveStage = false
    stage.stageSrc = "asset:///a.png"
    stage.lightboxKey = "g1"
    rerender(<MediaWorkspace />)
    expect(lightboxMounts).toBe(1)
    expect(lightboxProps.viewKey).toBe("g1")
  })

  it("lets the lightbox step and delete only where there is something to do", () => {
    stage.canStepBack = false
    stage.canStepForward = true
    const { rerender } = render(<MediaWorkspace />)
    expect(lightboxProps.onPrevious).toBeUndefined()
    ;(lightboxProps.onNext as () => void)()
    expect(stage.stepStage).toHaveBeenCalledWith(1)
    ;(lightboxProps.onDelete as () => void)()
    expect(stage.deleteGalleryItem).toHaveBeenCalledWith("g1")

    stage.canStepBack = true
    stage.canStepForward = false
    stage.showLiveStage = true
    rerender(<MediaWorkspace />)
    ;(lightboxProps.onPrevious as () => void)()
    expect(stage.stepStage).toHaveBeenCalledWith(-1)
    expect(lightboxProps.onNext).toBeUndefined()
    // A live frame is not a gallery image yet: nothing to delete.
    expect(lightboxProps.onDelete).toBeUndefined()
  })

  it("gives the lightbox the image's info and Reuse actions, never a live frame's", () => {
    const item = {
      id: "g2",
      path: "/b.png",
      metadataJson: JSON.stringify({
        blueprintId: "sdxl",
        blueprintName: "SDXL Base",
        category: "image",
        prompt: "a fox",
        values: { seed: 5, steps: 20 },
      }),
    }
    stage.previewItem = item
    stage.lightboxKey = "g2"
    const { rerender } = render(<MediaWorkspace />)
    expect(lightboxProps.info).toMatchObject({
      prompt: "a fox",
      blueprint: "SDXL Base",
      seed: 5,
      steps: 20,
    })
    ;(lightboxProps.onReusePrompt as () => void)()
    expect(gallery.onReusePrompt).toHaveBeenCalledWith(item)
    ;(lightboxProps.onReuseSettings as () => void)()
    expect(gallery.onReuseSettings).toHaveBeenCalledWith(item)

    // No prompt recorded: nothing to reuse as a prompt, but its settings still are.
    stage.previewItem = {
      ...item,
      id: "g3",
      metadataJson: JSON.stringify({ blueprintId: "sdxl", values: {} }),
    }
    rerender(<MediaWorkspace />)
    expect(lightboxProps.onReusePrompt).toBeUndefined()
    expect(lightboxProps.onReuseSettings).toBeDefined()

    stage.showLiveStage = true
    rerender(<MediaWorkspace />)
    expect(lightboxProps.info).toBeNull()
    expect(lightboxProps.onReusePrompt).toBeUndefined()
    expect(lightboxProps.onReuseSettings).toBeUndefined()
  })

  it("lets the lightbox inpaint a gallery image on the Image tab", () => {
    const item = { id: "g2", path: "/b.png", metadataJson: "{}" }
    stage.previewItem = item
    stage.lightboxKey = "g2"
    const { rerender } = render(<MediaWorkspace />)
    ;(lightboxProps.onInpaint as () => void)()
    expect(gallery.onInpaint).toHaveBeenCalledWith(item)

    // A live frame is not a gallery image yet.
    stage.showLiveStage = true
    rerender(<MediaWorkspace />)
    expect(lightboxProps.onInpaint).toBeUndefined()
  })

  it("lets the gallery and the lightbox use an image as the control image, on the Image tab only", () => {
    const item = { id: "g2", path: "/b.png", metadataJson: "{}" }
    stage.previewItem = item
    stage.lightboxKey = "g2"
    const { rerender, unmount } = render(<MediaWorkspace />)
    expect(galleryProps.onUseAsControl).toBe(gallery.onUseAsControl)
    ;(lightboxProps.onUseAsControl as () => void)()
    expect(gallery.onUseAsControl).toHaveBeenCalledWith(item)

    // A live frame is not a gallery image yet.
    stage.showLiveStage = true
    rerender(<MediaWorkspace />)
    expect(lightboxProps.onUseAsControl).toBeUndefined()
    stage.showLiveStage = false
    unmount()

    // Video and audio take no control image.
    railTab = "video"
    render(<MediaWorkspace />)
    expect(galleryProps.onUseAsControl).toBeUndefined()
    expect(lightboxProps.onUseAsControl).toBeUndefined()
    railTab = "image"
  })

  it("opens the full-screen gallery from the rail's button, and closes it", async () => {
    render(<MediaWorkspace />)
    expect(fullscreenProps.open).toBe(false)
    act(() => (galleryProps.onOpenFullscreen as () => void)())
    expect(fullscreenProps.open).toBe(true)
    expect(screen.getByRole("dialog")).toBeInTheDocument()
    await userEvent.click(screen.getByText("close-fullscreen"))
    expect(fullscreenProps.open).toBe(false)
  })

  it("opens and closes the full-screen gallery with Ctrl+Shift+G, not under another dialog", () => {
    const { rerender } = render(<MediaWorkspace />)
    fireEvent.keyDown(window, { key: "G", ctrlKey: true, shiftKey: true })
    expect(fullscreenProps.open).toBe(true)
    // Held down: one toggle, not a flicker.
    fireEvent.keyDown(window, {
      key: "G",
      ctrlKey: true,
      shiftKey: true,
      repeat: true,
    })
    expect(fullscreenProps.open).toBe(true)
    // From inside the full-screen gallery it closes it again.
    fireEvent.keyDown(screen.getByRole("dialog"), {
      key: "G",
      ctrlKey: true,
      shiftKey: true,
    })
    expect(fullscreenProps.open).toBe(false)
    // Ctrl+G alone (find) and Ctrl+Alt+Shift+G (AltGr) do nothing.
    fireEvent.keyDown(window, { key: "g", ctrlKey: true })
    fireEvent.keyDown(window, {
      key: "G",
      ctrlKey: true,
      shiftKey: true,
      altKey: true,
    })
    expect(fullscreenProps.open).toBe(false)

    // The image viewer (or any other dialog) has focus: it stays on top.
    const other = document.createElement("div")
    other.setAttribute("role", "dialog")
    const field = document.createElement("button")
    other.append(field)
    document.body.append(other)
    fireEvent.keyDown(field, { key: "G", ctrlKey: true, shiftKey: true })
    expect(fullscreenProps.open).toBe(false)
    other.remove()

    // No gallery on this page: no shortcut, and an open one closes.
    fireEvent.keyDown(window, { key: "G", ctrlKey: true, shiftKey: true })
    expect(fullscreenProps.open).toBe(true)
    stage.showGalleryRail = false
    rerender(<MediaWorkspace />)
    fireEvent.keyDown(window, { key: "G", ctrlKey: true, shiftKey: true })
    stage.showGalleryRail = true
    rerender(<MediaWorkspace />)
    expect(fullscreenProps.open).toBe(false)
  })

  it("gives the full-screen gallery the rail's own bindings, so filters and selection match", () => {
    render(<MediaWorkspace />)
    for (const key of [
      "items",
      "selectedId",
      "onSelect",
      "filter",
      "onFilterChange",
      "onLoadMore",
      "hasMore",
      "total",
      "onFavorite",
      "onDeleteMany",
      "onDelete",
      "onVary",
    ]) {
      expect(fullscreenProps[key], key).toBe(galleryProps[key])
    }
    expect(fullscreenProps.title).toBe("Image Gallery")
    // The rail's double-click opens the stage's viewer; the full-screen gallery opens
    // pictures in its own viewer over its grid (and selects them, through `onSelect`).
    ;(galleryProps.onOpenViewer as () => void)()
    expect(stage.setLightboxOpen).toHaveBeenCalledWith(true)
    expect(fullscreenProps.onOpenViewer).toBeUndefined()
    // The tile size outlives closing.
    act(() => (fullscreenProps.onTileSizeChange as (n: number) => void)(240))
    expect(fullscreenProps.tileSize).toBe(240)
  })

  it("gives the full-screen gallery's viewer what made each picture", () => {
    render(<MediaWorkspace />)
    const viewerInfo = fullscreenProps.viewerInfo as (item: unknown) => {
      prompt: string | null
      seed: number | null
    } | null
    const made = viewerInfo({
      id: "g3",
      path: "/c.png",
      category: "image",
      metadataJson: JSON.stringify({ prompt: "a fox", values: { seed: 7 } }),
    })
    expect(made).toMatchObject({ prompt: "a fox", seed: 7 })
    expect(
      viewerInfo({ id: "g4", path: "/d.png", metadataJson: "not json" })
    ).toBeNull()
  })

  it("closes the full-screen gallery when the viewer over it hands the image to the studio", () => {
    const item = {
      id: "g2",
      path: "/b.png",
      metadataJson: JSON.stringify({ blueprintId: "sdxl", prompt: "a fox" }),
    }
    stage.previewItem = item
    stage.lightboxKey = "g2"
    render(<MediaWorkspace />)
    const handOffs: [string, () => void, unknown][] = [
      ["onVary", () => (lightboxProps.onVary as () => void)(), gallery.onVary],
      [
        "onInpaint",
        () => (lightboxProps.onInpaint as () => void)(),
        gallery.onInpaint,
      ],
      [
        "onReusePrompt",
        () => (lightboxProps.onReusePrompt as () => void)(),
        gallery.onReusePrompt,
      ],
      [
        "onReuseSettings",
        () => (lightboxProps.onReuseSettings as () => void)(),
        gallery.onReuseSettings,
      ],
      [
        "onUseAsControl",
        () => (lightboxProps.onUseAsControl as () => void)(),
        gallery.onUseAsControl,
      ],
    ]
    for (const [name, run, action] of handOffs) {
      act(() => (galleryProps.onOpenFullscreen as () => void)())
      expect(fullscreenProps.open, name).toBe(true)
      act(run)
      expect(action, name).toHaveBeenCalledWith(item)
      expect(fullscreenProps.open, name).toBe(false)
    }

    // Copying leaves the user where they are.
    act(() => (galleryProps.onOpenFullscreen as () => void)())
    ;(lightboxProps.onCopy as () => void)()
    expect(gallery.onCopy).toHaveBeenCalledWith("g2")
    expect(fullscreenProps.open).toBe(true)
  })

  it("counts every image on the tab, older pages still on the host included", () => {
    gallery.hasMore = true
    gallery.total = 250
    const { rerender } = render(<MediaWorkspace />)
    expect(screen.getByLabelText("Close gallery")).toHaveAttribute(
      "data-count",
      "250"
    )
    expect(galleryProps.total).toBe(250)
    gallery.hasMore = false
    gallery.total = 1
    rerender(<MediaWorkspace />)
    expect(screen.getByLabelText("Close gallery")).toHaveAttribute(
      "data-count",
      "1"
    )
  })
})
