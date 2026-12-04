/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { ImageInfo } from "@/lib/image-info"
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

  it("returns null without src and covers zoom/pan/wheel", async () => {
    const onOpenChange = vi.fn()
    const onImageToPrompt = vi.fn()
    const { rerender, container } = render(
      <ImageLightbox open onOpenChange={onOpenChange} src={null} />
    )
    expect(container).toBeEmptyDOMElement()

    rerender(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/img.png"
        onImageToPrompt={onImageToPrompt}
      />
    )
    const img = await screen.findByAltText("Generated image")
    const viewport = img.parentElement as HTMLElement
    prepViewport(viewport)
    prepImg(img, 400, 300)
    fireEvent.load(img)

    // Re-open so ResizeObserver effect runs with viewportRef attached
    rerender(
      <ImageLightbox
        open={false}
        onOpenChange={onOpenChange}
        src="/img.png"
        onImageToPrompt={onImageToPrompt}
      />
    )
    rerender(
      <ImageLightbox
        open
        onOpenChange={onOpenChange}
        src="/img.png"
        onImageToPrompt={onImageToPrompt}
      />
    )
    const imgReady = await screen.findByAltText("Generated image")
    const vpReady = imgReady.parentElement as HTMLElement
    prepViewport(vpReady)
    prepImg(imgReady, 400, 300)
    fireEvent.load(imgReady)
    resizeCallback?.([], {} as ResizeObserver)

    await userEvent.click(screen.getByLabelText("Zoom in"))
    await userEvent.click(screen.getByLabelText("Zoom in"))
    await userEvent.click(screen.getByLabelText("Zoom out"))
    await userEvent.click(screen.getByLabelText("Fit to screen"))
    await userEvent.click(screen.getByLabelText("Image to Prompt"))
    expect(onImageToPrompt).toHaveBeenCalled()
    expect(onOpenChange).toHaveBeenCalledWith(false)

    rerender(<ImageLightbox open onOpenChange={onOpenChange} src="/img2.png" />)
    const img2 = await screen.findByAltText("Generated image")
    const vp = img2.parentElement as HTMLElement
    prepViewport(vp)
    prepImg(img2, 200, 200)
    fireEvent.load(img2)

    await userEvent.click(screen.getByLabelText("Zoom in"))
    fireEvent.pointerDown(vp, {
      button: 0,
      pointerId: 1,
      clientX: 100,
      clientY: 100,
    })
    fireEvent.pointerMove(vp, { pointerId: 1, clientX: 120, clientY: 130 })
    fireEvent.pointerUp(vp, { pointerId: 1, clientX: 120, clientY: 130 })
    fireEvent.pointerCancel(vp, { pointerId: 1, clientX: 120, clientY: 130 })

    fireEvent.doubleClick(vp, { clientX: 400, clientY: 300 })
    fireEvent.doubleClick(vp, { clientX: 400, clientY: 300 })

    const root = document.querySelector('[data-slot="image-lightbox"]')!
    fireEvent(
      root,
      new WheelEvent("wheel", {
        deltaY: -100,
        clientX: 400,
        clientY: 300,
        bubbles: true,
        cancelable: true,
      })
    )
    document.dispatchEvent(
      new WheelEvent("wheel", {
        deltaY: -100,
        clientX: 400,
        clientY: 300,
        bubbles: true,
        cancelable: true,
      })
    )
    document.dispatchEvent(
      new WheelEvent("wheel", {
        deltaY: 100,
        clientX: 400,
        clientY: 300,
        bubbles: true,
        cancelable: true,
      })
    )
    document.dispatchEvent(
      new WheelEvent("wheel", {
        deltaY: -10,
        clientX: 0,
        clientY: 0,
        bubbles: true,
        cancelable: true,
      })
    )

    await waitFor(() => expect(screen.getByText(/%/)).toBeInTheDocument())

    await userEvent.click(screen.getByLabelText("Zoom in"))
    vp.releasePointerCapture = vi.fn(() => {
      throw new Error("already released")
    })
    fireEvent.pointerDown(vp, {
      button: 0,
      pointerId: 9,
      clientX: 10,
      clientY: 10,
    })
    fireEvent.pointerUp(vp, { pointerId: 9, clientX: 10, clientY: 10 })
  })

  it("covers resize observer, wheel before load, and pointer guards", async () => {
    const onOpenChange = vi.fn()
    render(<ImageLightbox open onOpenChange={onOpenChange} src="/wheel.png" />)
    const img = await screen.findByAltText("Generated image")
    const vp = img.parentElement as HTMLElement
    prepViewport(vp)
    resizeCallback?.([], {} as ResizeObserver)

    const root = document.querySelector('[data-slot="image-lightbox"]')!
    document.dispatchEvent(
      new WheelEvent("wheel", {
        deltaY: 120,
        clientX: 400,
        clientY: 300,
        bubbles: true,
        cancelable: true,
      })
    )
    fireEvent(
      root,
      new WheelEvent("wheel", {
        deltaY: -50,
        clientX: 400,
        clientY: 300,
        bubbles: true,
        cancelable: true,
      })
    )
    fireEvent(
      root,
      new WheelEvent("wheel", {
        deltaY: 50,
        clientX: 400,
        clientY: 300,
        bubbles: true,
        cancelable: true,
      })
    )
    fireEvent.pointerDown(vp, {
      button: 2,
      pointerId: 1,
      clientX: 0,
      clientY: 0,
    })
    fireEvent.pointerMove(vp, { pointerId: 99, clientX: 5, clientY: 5 })
    fireEvent.doubleClick(vp, { clientX: 1, clientY: 1 })

    prepImg(img, 400, 300)
    fireEvent.load(img)
    await userEvent.click(screen.getByLabelText("Zoom in"))
    fireEvent.pointerDown(vp, {
      button: 0,
      pointerId: 2,
      clientX: 50,
      clientY: 50,
    })
    fireEvent.pointerMove(vp, { pointerId: 2, clientX: 70, clientY: 80 })
    fireEvent.pointerUp(vp, { pointerId: 2, clientX: 70, clientY: 80 })

    Object.defineProperty(img, "naturalWidth", {
      configurable: true,
      value: 0,
    })
    Object.defineProperty(img, "naturalHeight", {
      configurable: true,
      value: 0,
    })
    fireEvent.load(img)
  })

  it("covers detached viewport nudge and zero fit scale", async () => {
    const onOpenChange = vi.fn()
    const { unmount } = render(
      <ImageLightbox open onOpenChange={onOpenChange} src="/a.png" />
    )
    const img = await screen.findByAltText("Generated image")
    const vp = img.parentElement as HTMLElement
    prepViewport(vp)
    prepImg(img, 100, 100)
    fireEvent.load(img)
    await userEvent.click(screen.getByLabelText("Zoom in"))
    vp.remove()
    await userEvent.click(screen.getByLabelText("Zoom out"))
    unmount()

    render(<ImageLightbox open onOpenChange={onOpenChange} src="/b.png" />)
    const img2 = await screen.findByAltText("Generated image")
    const vp2 = img2.parentElement as HTMLElement
    prepViewport(vp2, 0, 0)
    prepImg(img2, 200, 200)
    fireEvent.load(img2)
    expect(screen.getByText("100%")).toBeInTheDocument()
  })

  it("invokes ResizeObserver measureViewport callback", async () => {
    const onOpenChange = vi.fn()
    const { rerender } = render(
      <ImageLightbox open onOpenChange={onOpenChange} src="/ro.png" />
    )
    await screen.findByAltText("Generated image")
    rerender(<ImageLightbox open onOpenChange={onOpenChange} src="/ro2.png" />)
    await waitFor(() => expect(resizeCallback).toBeTruthy())
    act(() => {
      resizeCallback?.([], {} as ResizeObserver)
    })
  })

  it("zooms before natural size is known", async () => {
    render(<ImageLightbox open onOpenChange={vi.fn()} src="/pre.png" />)
    await screen.findByAltText("Generated image")
    await userEvent.click(screen.getByLabelText("Zoom in"))
    await userEvent.click(screen.getByLabelText("Zoom out"))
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

  it("offers no Reuse, Upscale, Vary or Delete without the actions", async () => {
    render(<ImageLightbox open onOpenChange={vi.fn()} src="/a.png" />)
    await screen.findByAltText("Generated image")
    for (const name of [
      "Reuse prompt",
      "Reuse all settings",
      "Upscale or refine",
      "Vary",
      "Delete image",
    ]) {
      expect(screen.queryByRole("button", { name })).toBeNull()
    }
  })
})
