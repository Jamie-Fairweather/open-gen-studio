/** @vitest-environment jsdom */
import {
  afterAll,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest"
import { fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { expectNoAxeViolations } from "@/test/axe"
import type { InpaintEdit } from "@/lib/inpaint"

// The panel's ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("@/components/ui/slider", () => ({
  Slider: ({
    onValueChange,
    "aria-label": label,
    value,
    min,
    max,
    step,
  }: {
    onValueChange?: (v: number[]) => void
    "aria-label"?: string
    value?: number[]
    min?: number
    max?: number
    step?: number
  }) => (
    <input
      type="range"
      aria-label={label}
      min={min}
      max={max}
      step={step}
      value={value?.[0] ?? 0}
      onChange={(e) => onValueChange?.([Number(e.target.value)])}
    />
  ),
}))

/**
 * jsdom has no canvas. A stroke paints every pixel (an eraser stroke clears
 * them), which is all the editor's wiring needs.
 */
class FakeContext {
  data = new Uint8ClampedArray(0)
  globalCompositeOperation = "source-over"
  strokeStyle = ""
  lineWidth = 1
  lineCap = "butt"
  lineJoin = "miter"
  constructor(private canvas: HTMLCanvasElement) {}
  private sized() {
    const n = this.canvas.width * this.canvas.height * 4
    if (this.data.length !== n) this.data = new Uint8ClampedArray(n)
    return this.data
  }
  beginPath() {}
  moveTo() {}
  lineTo() {}
  drawImage() {}
  stroke() {
    const data = this.sized()
    const alpha = this.globalCompositeOperation === "destination-out" ? 0 : 255
    for (let i = 0; i < data.length; i += 4) {
      data.set([244, 63, 94, alpha], i)
    }
  }
  clearRect() {
    this.sized().fill(0)
  }
  getImageData(_x: number, _y: number, width: number, height: number) {
    return { data: new Uint8ClampedArray(this.sized()), width, height }
  }
  putImageData(image: { data: Uint8ClampedArray }) {
    this.sized().set(image.data)
  }
}

const contexts = new WeakMap<HTMLCanvasElement, FakeContext>()
const encoded = vi.fn<(grey: Uint8ClampedArray) => void>()
const real = {
  getContext: HTMLCanvasElement.prototype.getContext,
  toBlob: HTMLCanvasElement.prototype.toBlob,
  ImageData: globalThis.ImageData,
}

beforeAll(() => {
  HTMLCanvasElement.prototype.getContext = function (this: HTMLCanvasElement) {
    let ctx = contexts.get(this)
    if (!ctx) {
      ctx = new FakeContext(this)
      contexts.set(this, ctx)
    }
    return ctx
  } as never
  HTMLCanvasElement.prototype.toBlob = function (
    this: HTMLCanvasElement,
    done: BlobCallback
  ) {
    encoded(contexts.get(this)!.getImageData(0, 0, 0, 0).data)
    done({
      arrayBuffer: async () => new Uint8Array([137, 80, 78, 71]).buffer,
    } as Blob)
  }
  globalThis.ImageData = class {
    constructor(
      public data: Uint8ClampedArray,
      public width: number,
      public height: number
    ) {}
  } as never
})

afterAll(() => {
  HTMLCanvasElement.prototype.getContext = real.getContext
  HTMLCanvasElement.prototype.toBlob = real.toBlob
  globalThis.ImageData = real.ImageData
})

import { MaskEditorDialog } from "./mask-editor-dialog"

function open(extra: Partial<Parameters<typeof MaskEditorDialog>[0]> = {}) {
  const onApply = vi.fn<(edit: InpaintEdit) => void>()
  const onOpenChange = vi.fn()
  render(
    <MaskEditorDialog
      open
      onOpenChange={onOpenChange}
      src="asset://C:/gallery/fox.png"
      maskSrc={null}
      outpaint={null}
      onApply={onApply}
      {...extra}
    />
  )
  return { onApply, onOpenChange }
}

/** Let the picture "load" at 8 x 4, which puts up the canvas. */
async function loadPicture() {
  await screen.findByRole("dialog", { name: "Inpaint and outpaint" })
  const sizer = document.querySelector("img.hidden") as HTMLImageElement
  Object.defineProperty(sizer, "naturalWidth", { value: 8 })
  Object.defineProperty(sizer, "naturalHeight", { value: 4 })
  fireEvent.load(sizer)
  return screen.getByLabelText("Mask: paint over the part to change")
}

function paint(canvas: Element) {
  fireEvent.pointerDown(canvas, { clientX: 1, clientY: 1, pointerId: 1 })
  fireEvent.pointerMove(canvas, { clientX: 3, clientY: 2, pointerId: 1 })
  fireEvent.pointerUp(canvas, { pointerId: 1 })
}

beforeEach(() => {
  encoded.mockClear()
})

describe("MaskEditorDialog", () => {
  it("paints a mask and hands it back as a grey PNG, with the outpaint", async () => {
    const { onApply, onOpenChange } = open()
    const canvas = await loadPicture()
    expect(canvas).toHaveAttribute("width", "8")
    expect(screen.getByRole("button", { name: /Clear/ })).toBeDisabled()

    paint(canvas)
    expect(screen.getByRole("button", { name: /Clear/ })).toBeEnabled()
    fireEvent.change(screen.getByLabelText("Extend right"), {
      target: { value: "256" },
    })
    fireEvent.change(screen.getByLabelText("Feathering"), {
      target: { value: "64" },
    })
    // The frame grows with the canvas: 8 + 256 wide.
    expect(
      screen.getByTestId("mask-editor-canvas-frame").style.aspectRatio
    ).toBe("264 / 4")

    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    expect(onApply).toHaveBeenCalledWith({
      mask: new Uint8Array([137, 80, 78, 71]),
      outpaint: { left: 0, top: 0, right: 256, bottom: 0, feathering: 64 },
      imageSize: { width: 8, height: 4 },
    })
    // What was encoded is the host's mask: opaque white where painted.
    expect(Array.from(encoded.mock.calls[0][0].slice(0, 4))).toEqual([
      255, 255, 255, 255,
    ])
    expect(onOpenChange).toHaveBeenLastCalledWith(false)
  })

  it("keeps the mask painted before when it isn't touched", async () => {
    const { onApply } = open({
      maskSrc: "asset://C:/up/upload_mask.png",
      outpaint: { bottom: 64 },
    })
    await loadPicture()
    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    const edit = onApply.mock.calls[0][0]
    expect(edit).not.toHaveProperty("mask")
    expect(edit.outpaint).toMatchObject({ bottom: 64 })
  })

  it("clears the mask, which then sends none", async () => {
    const { onApply } = open()
    const canvas = await loadPicture()

    paint(canvas)
    await userEvent.click(screen.getByRole("button", { name: /Clear/ }))
    expect(screen.getByRole("button", { name: /Clear/ })).toBeDisabled()
    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    // Cleared: no mask, and no outpaint either.
    expect(onApply).toHaveBeenLastCalledWith({
      mask: null,
      outpaint: null,
      imageSize: { width: 8, height: 4 },
    })
  })

  it("erases what the brush painted, and inverts an empty mask to all of it", async () => {
    const { onApply } = open()
    const canvas = await loadPicture()
    paint(canvas)
    await userEvent.click(screen.getByRole("button", { name: "Eraser" }))
    expect(screen.getByRole("button", { name: "Eraser" })).toHaveAttribute(
      "aria-pressed",
      "true"
    )
    paint(canvas)
    expect(screen.getByRole("button", { name: /Clear/ })).toBeDisabled()

    await userEvent.click(screen.getByRole("button", { name: /Invert/ }))
    expect(screen.getByRole("button", { name: /Clear/ })).toBeEnabled()
    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    expect(onApply.mock.calls[0][0].mask).toBeInstanceOf(Uint8Array)
  })

  it("opens nothing without a picture", () => {
    render(
      <MaskEditorDialog
        open
        onOpenChange={vi.fn()}
        src={null}
        maskSrc={null}
        outpaint={null}
        onApply={vi.fn()}
      />
    )
    expect(screen.queryByRole("dialog")).toBeNull()
  })

  it("has no axe violations", async () => {
    open({ outpaint: { left: 64 } })
    await loadPicture()
    await expectNoAxeViolations()
  })
})
