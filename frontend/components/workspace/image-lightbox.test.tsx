/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { ImageInfo } from "@/lib/image-info"
import { expectNoAxeViolations } from "@/test/axe"
import { ImageLightbox } from "./image-lightbox"

// The info panel's ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

function prepImg(img: HTMLElement, w = 200, h = 200) {
  Object.defineProperty(img, "naturalWidth", {
    configurable: true,
    value: w,
  })
  Object.defineProperty(img, "naturalHeight", {
    configurable: true,
    value: h,
  })
}

function prepViewport(vp: HTMLElement, w = 800, h = 600) {
  Object.defineProperty(vp, "clientWidth", {
    configurable: true,
    value: w,
  })
  Object.defineProperty(vp, "clientHeight", {
    configurable: true,
    value: h,
  })
  vp.getBoundingClientRect = () =>
    ({
      left: 0,
      top: 0,
      width: w,
      height: h,
      right: w,
      bottom: h,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    }) as DOMRect
  vp.setPointerCapture = vi.fn()
  vp.releasePointerCapture = vi.fn()
}

describe("ImageLightbox", () => {
  let resizeCallback: ResizeObserverCallback | null = null

  beforeEach(() => {
    resizeCallback = null
    global.ResizeObserver = class {
      constructor(cb: ResizeObserverCallback) {
        resizeCallback = cb
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver
  })

  /** Open the viewer on an image of `natural` size in a window area of `viewport` size. */
  async function openViewer(
    natural: { w: number; h: number } = { w: 200, h: 200 },
    viewport: { w: number; h: number } = { w: 800, h: 600 },
    props: Partial<React.ComponentProps<typeof ImageLightbox>> = {}
  ) {
    render(
      <ImageLightbox open onOpenChange={vi.fn()} src="/img.png" {...props} />
    )
    const img = await screen.findByAltText("Generated image")
    const vp = img.parentElement as HTMLElement
    prepViewport(vp, viewport.w, viewport.h)
    act(() => resizeCallback?.([], {} as ResizeObserver))
    prepImg(img, natural.w, natural.h)
    fireEvent.load(img)
    return { img, vp }
  }

  /** The zoom the toolbar reads out, e.g. `112%`. */
  const zoom = () => screen.getByText(/^\d+%$/).textContent

  /** A wheel turn over `target` (`deltaY` < 0 zooms in). */
  function wheel(target: Element, deltaY: number) {
    fireEvent(
      target,
      new WheelEvent("wheel", {
        deltaY,
        clientX: 400,
        clientY: 300,
        bubbles: true,
        cancelable: true,
      })
    )
  }

  it("shows nothing without an image", () => {
    const { container } = render(
      <ImageLightbox open onOpenChange={vi.fn()} src={null} />
    )
    expect(container).toBeEmptyDOMElement()
  })

  it("a small image opens at 100%; Zoom in, Zoom out and Fit change the zoom", async () => {
    await openViewer()
    expect(zoom()).toBe("100%")
    await userEvent.click(screen.getByLabelText("Zoom in"))
    expect(zoom()).toBe("112%")
    await userEvent.click(screen.getByLabelText("Zoom in"))
    await userEvent.click(screen.getByLabelText("Zoom out"))
    expect(zoom()).toBe("112%")
    await userEvent.click(screen.getByLabelText("Fit to screen"))
    expect(zoom()).toBe("100%")
  })

  it("a big image opens fitted to the window, and a double-click toggles 1:1 pixels", async () => {
    const { vp } = await openViewer({ w: 1600, h: 1200 })
    expect(zoom()).toBe("50%")
    fireEvent.doubleClick(vp, { clientX: 400, clientY: 300 })
    expect(zoom()).toBe("100%")
    fireEvent.doubleClick(vp, { clientX: 400, clientY: 300 })
    expect(zoom()).toBe("50%")
  })

  it("the wheel zooms over the viewer and nowhere else", async () => {
    await openViewer()
    wheel(document.body, -100)
    expect(zoom()).toBe("100%")
    const root = document.querySelector('[data-slot="image-lightbox"]')!
    wheel(root, -100)
    expect(zoom()).toBe("112%")
    wheel(root, 100)
    expect(zoom()).toBe("100%")
  })

  it("a left-button drag pans a zoomed image; a fitted image and other buttons don't move", async () => {
    const { img, vp } = await openViewer()
    const drag = (button: number, pointerId: number) => {
      fireEvent.pointerDown(vp, { button, pointerId, clientX: 50, clientY: 50 })
      fireEvent.pointerMove(vp, { pointerId, clientX: 70, clientY: 80 })
      fireEvent.pointerUp(vp, { pointerId, clientX: 70, clientY: 80 })
    }
    drag(0, 1)
    expect(img.style.transform).toContain("translate(0px, 0px)")

    await userEvent.click(screen.getByLabelText("Zoom in"))
    drag(2, 2)
    expect(img.style.transform).toContain("translate(0px, 0px)")
    drag(0, 3)
    expect(img.style.transform).toContain("translate(20px, 30px)")
  })

  it("a drag ends even when the pointer was already released", async () => {
    const { img, vp } = await openViewer()
    await userEvent.click(screen.getByLabelText("Zoom in"))
    vp.releasePointerCapture = vi.fn(() => {
      throw new Error("already released")
    })
    fireEvent.pointerDown(vp, {
      button: 0,
      pointerId: 7,
      clientX: 10,
      clientY: 10,
    })
    fireEvent.pointerUp(vp, { pointerId: 7, clientX: 10, clientY: 10 })
    // Moving after the release no longer pans.
    fireEvent.pointerMove(vp, { pointerId: 7, clientX: 60, clientY: 60 })
    expect(img.style.transform).toContain("translate(0px, 0px)")
  })

  it("an image or window with no size reads 100%", async () => {
    await openViewer({ w: 0, h: 0 })
    expect(zoom()).toBe("100%")
    cleanup()
    await openViewer({ w: 200, h: 200 }, { w: 0, h: 0 })
    expect(zoom()).toBe("100%")
  })

  it("the zoom buttons work before the image has loaded, and after its area is gone", async () => {
    render(<ImageLightbox open onOpenChange={vi.fn()} src="/pre.png" />)
    const img = await screen.findByAltText("Generated image")
    await userEvent.click(screen.getByLabelText("Zoom in"))
    expect(zoom()).toBe("112%")
    img.parentElement!.remove()
    await userEvent.click(screen.getByLabelText("Zoom out"))
    expect(zoom()).toBe("100%")
  })

  it("Image to Prompt closes the viewer and hands the image over", async () => {
    const onOpenChange = vi.fn()
    const onImageToPrompt = vi.fn()
    render(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/img.png"
        onImageToPrompt={onImageToPrompt}
      />
    )
    await userEvent.click(await screen.findByLabelText("Image to Prompt"))
    expect(onImageToPrompt).toHaveBeenCalled()
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })
})

describe("ImageLightbox keys and stepping", () => {
  beforeEach(() => {
    global.ResizeObserver = class {
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver
  })

  it("steps with the arrow keys and deletes with Delete", async () => {
    const onPrevious = vi.fn()
    const onNext = vi.fn()
    const onDelete = vi.fn()
    render(
      <ImageLightbox
        open
        onOpenChange={vi.fn()}
        src="/a.png"
        onPrevious={onPrevious}
        onNext={onNext}
        onDelete={onDelete}
      />
    )
    const root = await waitFor(() =>
      document.querySelector<HTMLElement>('[data-slot="image-lightbox"]')!
    )
    fireEvent.keyDown(root, { key: "ArrowLeft" })
    fireEvent.keyDown(root, { key: "ArrowRight" })
    fireEvent.keyDown(root, { key: "Delete" })
    fireEvent.keyDown(root, { key: "Backspace" })
    expect(onPrevious).toHaveBeenCalledTimes(1)
    expect(onNext).toHaveBeenCalledTimes(1)
    expect(onDelete).toHaveBeenCalledTimes(2)

    // Modified keys belong to someone else.
    fireEvent.keyDown(root, { key: "ArrowRight", altKey: true })
    expect(onNext).toHaveBeenCalledTimes(1)

    await userEvent.click(
      screen.getByRole("button", { name: "Previous image" })
    )
    await userEvent.click(screen.getByRole("button", { name: "Next image" }))
    expect(onPrevious).toHaveBeenCalledTimes(2)
    expect(onNext).toHaveBeenCalledTimes(2)
  })

  it("offers no step buttons where there is nowhere to go", async () => {
    render(<ImageLightbox open onOpenChange={vi.fn()} src="/a.png" />)
    await screen.findByAltText("Generated image")
    expect(screen.queryByRole("button", { name: "Previous image" })).toBeNull()
    expect(screen.queryByRole("button", { name: "Next image" })).toBeNull()
    const root = document.querySelector<HTMLElement>(
      '[data-slot="image-lightbox"]'
    )!
    // Without handlers the keys do nothing (and don't throw).
    fireEvent.keyDown(root, { key: "ArrowRight" })
    fireEvent.keyDown(root, { key: "Delete" })
  })

  it("resets zoom for another image, but keeps it across frames of the same one", async () => {
    const { rerender } = render(
      <ImageLightbox
        open
        onOpenChange={vi.fn()}
        src="/live-1.png"
        viewKey="live"
      />
    )
    const img = await screen.findByAltText("Generated image")
    prepViewport(img.parentElement as HTMLElement)
    prepImg(img, 1600, 1200)
    fireEvent.load(img)
    await userEvent.click(screen.getByLabelText("Zoom in"))
    const zoomed = screen.getByText(/^\d+%$/).textContent
    expect(screen.getByLabelText("Fit to screen")).toBeEnabled()

    rerender(
      <ImageLightbox
        open
        onOpenChange={vi.fn()}
        src="/live-2.png"
        viewKey="live"
      />
    )
    expect(screen.getByText(/^\d+%$/).textContent).toBe(zoomed)

    rerender(
      <ImageLightbox open onOpenChange={vi.fn()} src="/g1.png" viewKey="g1" />
    )
    expect(screen.getByLabelText("Fit to screen")).toHaveAttribute(
      "aria-disabled",
      "true"
    )
  })
})

describe("ImageLightbox info panel and actions", () => {
  const info: ImageInfo = {
    prompt: "a red fox in snow",
    negative: "blurry",
    seed: 777,
    blueprint: "SDXL Base",
    width: 1024,
    height: 1024,
    steps: 28,
    cfg: 6.5,
    guidance: null,
    sampler: "dpmpp_2m",
    scheduler: "karras",
    loras: [{ name: "Film Grain", strength: 0.8 }],
    varyStrength: null,
    varyMode: null,
    controlNet: null,
    styleStrength: null,
    layout: [],
    source: null,
    fromChat: false,
    keepUntouchedApplied: false,
  }

  beforeEach(() => {
    global.ResizeObserver = class {
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver
  })

  it("shows what made the image, and I or the Info button hides and shows it", async () => {
    render(
      <ImageLightbox open onOpenChange={vi.fn()} src="/a.png" info={info} />
    )
    const panel = await screen.findByRole("complementary", {
      name: "Image info",
    })
    expect(panel).toHaveTextContent("a red fox in snow")
    expect(panel).toHaveTextContent("blurry")
    expect(panel).toHaveTextContent("SDXL Base")
    expect(panel).toHaveTextContent("1024 × 1024")
    expect(panel).toHaveTextContent("777")
    expect(panel).toHaveTextContent("DPM++ 2M")
    expect(panel).toHaveTextContent("Film Grain (0.8)")
    const toggle = screen.getByRole("button", { name: "Image info" })
    expect(toggle).toHaveAttribute("aria-pressed", "true")

    const root = document.querySelector<HTMLElement>(
      '[data-slot="image-lightbox"]'
    )!
    fireEvent.keyDown(root, { key: "i" })
    expect(screen.queryByRole("complementary")).toBeNull()
    expect(toggle).toHaveAttribute("aria-pressed", "false")
    await userEvent.click(toggle)
    expect(
      screen.getByRole("complementary", { name: "Image info" })
    ).toBeInTheDocument()
  })

  it("has no info for a live frame, and I does nothing then", async () => {
    render(<ImageLightbox open onOpenChange={vi.fn()} src="/live.png" />)
    await screen.findByAltText("Generated image")
    expect(screen.queryByRole("button", { name: "Image info" })).toBeNull()
    const root = document.querySelector<HTMLElement>(
      '[data-slot="image-lightbox"]'
    )!
    fireEvent.keyDown(root, { key: "i" })
    expect(screen.queryByRole("complementary")).toBeNull()
  })

  it("scrolling the info panel does not zoom the image", async () => {
    render(
      <ImageLightbox open onOpenChange={vi.fn()} src="/a.png" info={info} />
    )
    const panel = await screen.findByRole("complementary", {
      name: "Image info",
    })
    const before = screen.getByText(/^\d+%$/).textContent
    fireEvent.wheel(panel, { deltaY: -100 })
    expect(screen.getByText(/^\d+%$/).textContent).toBe(before)
    expect(screen.getByLabelText("Fit to screen")).toHaveAttribute(
      "aria-disabled",
      "true"
    )
  })

  it("reuses the prompt or all settings and closes; Delete is a button too", async () => {
    const onOpenChange = vi.fn()
    const onReusePrompt = vi.fn()
    const onReuseSettings = vi.fn()
    const onDelete = vi.fn()
    render(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/a.png"
        info={info}
        onReusePrompt={onReusePrompt}
        onReuseSettings={onReuseSettings}
        onDelete={onDelete}
      />
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Reuse prompt" })
    )
    expect(onReusePrompt).toHaveBeenCalledTimes(1)
    expect(onOpenChange).toHaveBeenLastCalledWith(false)

    onOpenChange.mockClear()
    await userEvent.click(
      screen.getByRole("button", { name: "Reuse all settings" })
    )
    expect(onReuseSettings).toHaveBeenCalledTimes(1)
    expect(onOpenChange).toHaveBeenLastCalledWith(false)

    // Deleting steps on to the next image; the viewer stays open.
    onOpenChange.mockClear()
    await userEvent.click(screen.getByRole("button", { name: "Delete image" }))
    expect(onDelete).toHaveBeenCalledTimes(1)
    expect(onOpenChange).not.toHaveBeenCalled()
  })

  it("jumps to the image it was made from and stays open", async () => {
    const onOpenChange = vi.fn()
    const onShowSource = vi.fn()
    render(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/a.png"
        info={{ ...info, source: { id: "g0", madeBy: "upscale" } }}
        onShowSource={onShowSource}
      />
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Source image" })
    )
    expect(onShowSource).toHaveBeenCalledWith("g0")
    // The source shows in the viewer, like stepping to another image.
    expect(onOpenChange).not.toHaveBeenCalled()
  })

  it("hands the image to Upscale and closes", async () => {
    const onOpenChange = vi.fn()
    const onUpscale = vi.fn()
    render(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/a.png"
        info={info}
        onUpscale={onUpscale}
      />
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Upscale or refine" })
    )
    expect(onUpscale).toHaveBeenCalledTimes(1)
    expect(onOpenChange).toHaveBeenLastCalledWith(false)
  })

  it("hands the image to Remove background and closes", async () => {
    const onOpenChange = vi.fn()
    const onRemoveBackground = vi.fn()
    render(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/a.png"
        info={info}
        onRemoveBackground={onRemoveBackground}
      />
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Remove background" })
    )
    expect(onRemoveBackground).toHaveBeenCalledTimes(1)
    expect(onOpenChange).toHaveBeenLastCalledWith(false)
  })

  it("hands the image to Vary and closes", async () => {
    const onOpenChange = vi.fn()
    const onVary = vi.fn()
    render(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/a.png"
        info={info}
        onVary={onVary}
      />
    )
    await userEvent.click(await screen.findByRole("button", { name: "Vary" }))
    expect(onVary).toHaveBeenCalledTimes(1)
    expect(onOpenChange).toHaveBeenLastCalledWith(false)
  })

  it("hands the image to ControlNet as the control image and closes", async () => {
    const onOpenChange = vi.fn()
    const onUseAsControl = vi.fn()
    render(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/a.png"
        info={info}
        onUseAsControl={onUseAsControl}
      />
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Use as control image" })
    )
    expect(onUseAsControl).toHaveBeenCalledTimes(1)
    expect(onOpenChange).toHaveBeenLastCalledWith(false)
  })

  it("hands the image to the mask editor and closes", async () => {
    const onOpenChange = vi.fn()
    const onInpaint = vi.fn()
    render(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/a.png"
        info={info}
        onInpaint={onInpaint}
      />
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Inpaint or outpaint" })
    )
    expect(onInpaint).toHaveBeenCalledTimes(1)
    expect(onOpenChange).toHaveBeenLastCalledWith(false)
  })

  it("offers no Reuse, Upscale, Vary or Delete without the actions", async () => {
    render(<ImageLightbox open onOpenChange={vi.fn()} src="/a.png" />)
    await screen.findByAltText("Generated image")
    for (const name of [
      "Reuse prompt",
      "Reuse all settings",
      "Upscale or refine",
      "Remove background",
      "Vary",
      "Use as control image",
      "Inpaint or outpaint",
      "Delete image",
    ]) {
      expect(screen.queryByRole("button", { name })).toBeNull()
    }
  })
})

describe("ImageLightbox matches the gallery menu", () => {
  beforeEach(() => {
    global.ResizeObserver = class {
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver
  })

  /** Every action the toolbar can offer, as mocks. */
  function actions() {
    return {
      onVary: vi.fn(),
      onEdit: vi.fn(),
      onInpaint: vi.fn(),
      onUpscale: vi.fn(),
      onRemoveBackground: vi.fn(),
      onUseAsControl: vi.fn(),
      onReusePrompt: vi.fn(),
      onReuseSettings: vi.fn(),
      onImageToPrompt: vi.fn(),
      onCopy: vi.fn(),
      onSaveAs: vi.fn(),
      onReveal: vi.fn(),
      onDelete: vi.fn(),
      onInstallEditBlueprint: vi.fn(),
    }
  }

  it("lists the actions in the menu's order: Create, Prompt, File", async () => {
    render(
      <ImageLightbox open onOpenChange={vi.fn()} src="/a.png" {...actions()} />
    )
    await screen.findByAltText("Generated image")
    const names = screen
      .getAllByRole("button")
      .map((b) => b.getAttribute("aria-label"))
    const order = [
      "Vary",
      "Edit",
      "Inpaint or outpaint",
      "Upscale or refine",
      "Remove background",
      "Use as control image",
      "Reuse prompt",
      "Reuse all settings",
      "Image to Prompt",
      "Copy to clipboard",
      "Save as",
      "Show in Explorer",
    ]
    expect(names.filter((n) => order.includes(n!))).toEqual(order)
  })

  it("Edit hands the image over and closes; the file actions keep it open", async () => {
    const onOpenChange = vi.fn()
    const a = actions()
    render(
      <ImageLightbox open onOpenChange={onOpenChange} src="/a.png" {...a} />
    )
    for (const [name, handler] of [
      ["Copy to clipboard", a.onCopy],
      ["Save as", a.onSaveAs],
      ["Show in Explorer", a.onReveal],
    ] as const) {
      await userEvent.click(await screen.findByRole("button", { name }))
      expect(handler).toHaveBeenCalledTimes(1)
    }
    expect(onOpenChange).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole("button", { name: "Edit" }))
    expect(a.onEdit).toHaveBeenCalledWith()
    expect(onOpenChange).toHaveBeenLastCalledWith(false)
  })

  it("Edit offers the Blueprints that can when this one can't", async () => {
    const onOpenChange = vi.fn()
    const a = actions()
    render(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/a.png"
        {...a}
        imageActions={{
          canEdit: false,
          editBlueprints: [{ id: "klein", name: "FLUX.2 klein 4B" }],
          canInpaint: true,
          canUseAsControl: true,
        }}
      />
    )
    await userEvent.click(await screen.findByRole("button", { name: "Edit" }))
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "FLUX.2 klein 4B" })
    )
    expect(a.onEdit).toHaveBeenCalledWith("klein")
    expect(onOpenChange).toHaveBeenLastCalledWith(false)
  })

  it("Edit says none can edit and offers to install one", async () => {
    const a = actions()
    render(
      <ImageLightbox
        open
        onOpenChange={vi.fn()}
        src="/a.png"
        {...a}
        imageActions={{
          canEdit: false,
          editBlueprints: [],
          canInpaint: true,
          canUseAsControl: true,
        }}
      />
    )
    await userEvent.click(await screen.findByRole("button", { name: "Edit" }))
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "Install one…" })
    )
    expect(a.onInstallEditBlueprint).toHaveBeenCalled()
    expect(a.onEdit).not.toHaveBeenCalled()
  })

  it("keys in the Edit menu don't reach the viewer's own shortcuts", async () => {
    const a = actions()
    const onPrevious = vi.fn()
    const onNext = vi.fn()
    render(
      <ImageLightbox
        open
        onOpenChange={vi.fn()}
        src="/a.png"
        {...a}
        onPrevious={onPrevious}
        onNext={onNext}
        imageActions={{
          canEdit: false,
          editBlueprints: [{ id: "klein", name: "FLUX.2 klein 4B" }],
          canInpaint: true,
          canUseAsControl: true,
        }}
      />
    )
    await userEvent.click(await screen.findByRole("button", { name: "Edit" }))
    const item = await screen.findByRole("menuitem", {
      name: "FLUX.2 klein 4B",
    })
    item.focus()
    // Delete in the menu must not delete the image, nor arrows step to another.
    await userEvent.keyboard("{Delete}{Backspace}{ArrowLeft}{ArrowRight}")
    expect(a.onDelete).not.toHaveBeenCalled()
    expect(onPrevious).not.toHaveBeenCalled()
    expect(onNext).not.toHaveBeenCalled()
  })

  it("greys out Inpaint and Use as control image where the Blueprint can't", async () => {
    const a = actions()
    render(
      <ImageLightbox
        open
        onOpenChange={vi.fn()}
        src="/a.png"
        {...a}
        imageActions={{
          canEdit: true,
          editBlueprints: [],
          canInpaint: false,
          canUseAsControl: false,
        }}
      />
    )
    const inpaint = await screen.findByRole("button", {
      name: "Inpaint or outpaint",
    })
    const control = screen.getByRole("button", {
      name: "Use as control image",
    })
    expect(inpaint).toHaveAttribute("aria-disabled", "true")
    expect(control).toHaveAttribute("aria-disabled", "true")
    await userEvent.click(inpaint)
    await userEvent.click(control)
    expect(a.onInpaint).not.toHaveBeenCalled()
    expect(a.onUseAsControl).not.toHaveBeenCalled()
  })

  it("has no axe violations with every action", async () => {
    render(
      <ImageLightbox open onOpenChange={vi.fn()} src="/a.png" {...actions()} />
    )
    await screen.findByAltText("Generated image")
    await expectNoAxeViolations()
  })
})
