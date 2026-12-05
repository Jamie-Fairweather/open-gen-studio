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
import { makeLicense } from "@/test/fixtures"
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

/** The canvas can't be read back, as when a cross-origin image tainted it. */
let tainted = false
/** The browser can't encode the canvas as a PNG. */
let blobFails = false

/**
 * jsdom has no canvas. A stroke paints every pixel (an eraser stroke clears
 * them), which is all the editor's wiring needs. A drawn image is a mask
 * that is white all over.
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
  drawImage() {
    this.sized().fill(255)
  }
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
    if (tainted)
      throw new DOMException("The canvas is tainted", "SecurityError")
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
  Image: globalThis.Image,
}
/** Every `new Image()` made, so a test can load or fail one by hand. */
const images: HTMLImageElement[] = []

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
    if (blobFails) {
      done(null)
      return
    }
    encoded(contexts.get(this)!.getImageData(0, 0, 0, 0).data)
    done({
      arrayBuffer: async () => new Uint8Array([137, 80, 78, 71]).buffer,
    } as Blob)
  }
  globalThis.Image = class extends real.Image {
    constructor(width?: number, height?: number) {
      super(width, height)
      images.push(this)
    }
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
  globalThis.Image = real.Image
})

import { notifyError } from "@/lib/notify"
import type { ControlModelInfo } from "@/lib/host"
import { MaskEditorDialog, type SelectByNameProps } from "./mask-editor-dialog"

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
  vi.mocked(notifyError).mockClear()
  images.length = 0
  tainted = false
  blobFails = false
})

/** The mask painted before, as the editor asked the webview for it. */
function maskImage(): HTMLImageElement {
  // jsdom rewrites the asset URL (C: becomes C), so match by file name.
  const img = images.find((i) => i.src.endsWith("/upload_mask.png"))
  if (!img) throw new Error("the editor never loaded the mask")
  return img
}

const MASK_SRC = "asset://C:/up/upload_mask.png"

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
      outpaint: {
        left: 0,
        top: 0,
        right: 256,
        bottom: 0,
        feathering: 64,
        edgeFill: "mirror",
      },
      imageSize: { width: 8, height: 4 },
    })
    // What was encoded is the host's mask: opaque white where painted.
    expect(Array.from(encoded.mock.calls[0][0].slice(0, 4))).toEqual([
      255, 255, 255, 255,
    ])
    expect(onOpenChange).toHaveBeenLastCalledWith(false)
  })

  it("mirrors the new border's edge unless Plain is picked", async () => {
    const { onApply } = open({ outpaint: { left: 64 } })
    await loadPicture()
    const mirror = screen.getByRole("button", { name: "Mirror" })
    const plain = screen.getByRole("button", { name: "Plain" })
    expect(mirror).toHaveAttribute("aria-pressed", "true")
    expect(plain).toHaveAttribute("aria-pressed", "false")

    await userEvent.click(plain)
    expect(plain).toHaveAttribute("aria-pressed", "true")
    expect(mirror).toHaveAttribute("aria-pressed", "false")
    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    expect(onApply.mock.calls[0][0].outpaint).toMatchObject({
      left: 64,
      edgeFill: "plain",
    })
  })

  it("opens on the edge fill set before", async () => {
    open({ outpaint: { top: 32, edgeFill: "plain" } })
    await loadPicture()
    expect(screen.getByRole("button", { name: "Plain" })).toHaveAttribute(
      "aria-pressed",
      "true"
    )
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

  it("puts back the mask painted before, ready to keep painting", async () => {
    const { onApply } = open({ maskSrc: MASK_SRC })
    await loadPicture()
    expect(screen.getByRole("button", { name: /Clear/ })).toBeDisabled()

    // The webview's own copy, readable back from the canvas.
    expect(maskImage().crossOrigin).toBe("anonymous")
    fireEvent.load(maskImage())
    expect(screen.getByRole("button", { name: /Clear/ })).toBeEnabled()

    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    // Untouched, it is kept as it is rather than encoded again.
    expect(onApply.mock.calls[0][0]).not.toHaveProperty("mask")
  })

  it("says when the mask painted before can't be loaded, and Apply keeps it", async () => {
    const { onApply } = open({ maskSrc: MASK_SRC })
    await loadPicture()
    fireEvent.error(maskImage())
    expect(
      screen.getByText(/The mask painted before couldn't be loaded/)
    ).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    expect(onApply.mock.calls[0][0]).not.toHaveProperty("mask")
  })

  it("starts blank, saying so, when the mask painted before can't be read back", async () => {
    open({ maskSrc: MASK_SRC })
    await loadPicture()
    tainted = true
    fireEvent.load(maskImage())
    expect(
      screen.getByText(/The mask painted before couldn't be loaded/)
    ).toBeInTheDocument()
    expect(screen.getByRole("button", { name: /Clear/ })).toBeDisabled()
  })

  it("says so, and sends nothing, when a painted mask can't be encoded", async () => {
    const { onApply, onOpenChange } = open()
    paint(await loadPicture())
    blobFails = true

    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    expect(notifyError).toHaveBeenCalledWith(
      "The mask couldn't be read from the editor. Try painting it again.",
      "Couldn't apply the mask",
      "inpaint-mask"
    )
    // Never "no mask" in its place, and the editor stays open to try again.
    expect(onApply).not.toHaveBeenCalled()
    expect(onOpenChange).not.toHaveBeenCalled()
    expect(screen.getByRole("button", { name: "Apply" })).toBeEnabled()
  })

  it("paints only with the main button held down", async () => {
    open()
    const canvas = await loadPicture()
    fireEvent.pointerMove(canvas, { clientX: 3, clientY: 2, pointerId: 1 })
    fireEvent.pointerDown(canvas, { button: 2, clientX: 1, clientY: 1 })
    expect(screen.getByRole("button", { name: /Clear/ })).toBeDisabled()

    // The pressed tool stays picked when clicked again.
    await userEvent.click(screen.getByRole("button", { name: "Brush" }))
    expect(screen.getByRole("button", { name: "Brush" })).toHaveAttribute(
      "aria-pressed",
      "true"
    )
  })

  it("starts afresh each time it opens", async () => {
    const props = {
      onOpenChange: vi.fn(),
      src: "asset://C:/gallery/fox.png",
      maskSrc: null,
      outpaint: null,
      onApply: vi.fn(),
    }
    const { rerender } = render(<MaskEditorDialog open {...props} />)
    paint(await loadPicture())
    expect(screen.getByRole("button", { name: /Clear/ })).toBeEnabled()

    rerender(<MaskEditorDialog open={false} {...props} />)
    rerender(<MaskEditorDialog open {...props} />)
    await screen.findByRole("dialog", { name: "Inpaint and outpaint" })
    expect(screen.getByText("Loading the picture…")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: /Clear/ })).toBeDisabled()

    // A new picture while open replaces the one shown.
    rerender(
      <MaskEditorDialog {...props} open src="asset://C:/gallery/owl.png" />
    )
    expect(document.querySelector("img.hidden")).toHaveAttribute(
      "src",
      "asset://C:/gallery/owl.png"
    )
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

const MODEL: ControlModelInfo = {
  id: "wevisone-vl-4b",
  name: "WeVisOne-VL 4B",
  description: "Finds what you name",
  kind: "segmentation",
  family: null,
  controlTypes: [],
  styleReference: null,
  filename: null,
  acceptance: [],
  license: makeLicense(),
  ready: true,
}

function selectProps(
  extra: Partial<SelectByNameProps> = {}
): SelectByNameProps {
  return {
    model: MODEL,
    modelBusy: false,
    onInstallModel: vi.fn(),
    running: null,
    note: null,
    mask: null,
    onSelect: vi.fn(),
    onCancel: vi.fn(),
    onMaskTaken: vi.fn(),
    ...extra,
  }
}

/** The editor with Select by name, re-renderable with new Select by name props. */
function openWithSelect(extra: Partial<SelectByNameProps> = {}) {
  const onApply = vi.fn<(edit: InpaintEdit) => void>()
  const base = {
    open: true,
    onOpenChange: vi.fn(),
    src: "asset://C:/gallery/fox.png",
    maskSrc: null,
    outpaint: null,
    onApply,
  }
  const select = selectProps(extra)
  const { rerender } = render(
    <MaskEditorDialog {...base} selectByName={select} />
  )
  return {
    onApply,
    select,
    update: (next: Partial<SelectByNameProps>) =>
      rerender(
        <MaskEditorDialog {...base} selectByName={{ ...select, ...next }} />
      ),
  }
}

/** The mask Select by name made, as the editor asked the webview for it. */
function selectionImage(): HTMLImageElement {
  const img = images.find((i) => i.src.endsWith("/upload_sel.png"))
  if (!img) throw new Error("the editor never loaded the selection")
  return img
}

describe("MaskEditorDialog: Select by name", () => {
  it("sends the phrase, and adds the mask it finds to the strokes, to keep editing", async () => {
    const { onApply, select, update } = openWithSelect()
    await loadPicture()
    const select_ = screen.getByRole("button", { name: /^Select$/ })
    // Nothing typed yet.
    expect(select_).toBeDisabled()

    await userEvent.type(
      screen.getByRole("textbox", { name: "Select by name" }),
      "  the dog "
    )
    await userEvent.click(select_)
    expect(select.onSelect).toHaveBeenCalledWith("the dog")
    expect(screen.getByRole("button", { name: /Clear/ })).toBeDisabled()

    // The mask comes back: it is added to the strokes and handed back.
    update({ mask: "asset://C:/up/upload_sel.png" })
    expect(selectionImage().crossOrigin).toBe("anonymous")
    fireEvent.load(selectionImage())
    expect(select.onMaskTaken).toHaveBeenCalledTimes(1)
    expect(screen.getByRole("button", { name: /Clear/ })).toBeEnabled()

    // Still a mask like any other: the eraser works on it, and Apply encodes it.
    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    expect(onApply.mock.calls[0][0].mask).toBeInstanceOf(Uint8Array)
    expect(Array.from(encoded.mock.calls[0][0].slice(0, 4))).toEqual([
      255, 255, 255, 255,
    ])
  })

  it("never wipes what is already painted", async () => {
    const { update } = openWithSelect()
    const canvas = await loadPicture()
    paint(canvas)
    update({ mask: "asset://C:/up/upload_sel.png" })
    fireEvent.load(selectionImage())
    expect(screen.getByRole("button", { name: /Clear/ })).toBeEnabled()
  })

  it("shows the status and Cancel while it runs", async () => {
    const { select } = openWithSelect({ running: "Selecting…" })
    await loadPicture()
    expect(screen.getByText("Selecting…")).toBeInTheDocument()
    expect(
      screen.getByRole("textbox", { name: "Select by name" })
    ).toBeDisabled()
    await userEvent.click(
      screen.getByRole("button", { name: "Cancel Select by name" })
    )
    expect(select.onCancel).toHaveBeenCalled()
    expect(screen.queryByRole("button", { name: /^Select$/ })).toBeNull()
  })

  it("offers the model's download while it isn't installed", async () => {
    const { select, update } = openWithSelect({
      model: { ...MODEL, ready: false },
    })
    await loadPicture()
    expect(
      screen.getByRole("textbox", { name: "Select by name" })
    ).toBeDisabled()
    expect(screen.getByRole("button", { name: /^Select$/ })).toBeDisabled()
    await userEvent.click(
      screen.getByRole("button", { name: "Download WeVisOne-VL 4B" })
    )
    expect(select.onInstallModel).toHaveBeenCalled()

    update({ model: { ...MODEL, ready: false }, modelBusy: true })
    expect(
      screen.getByRole("button", { name: "Downloading WeVisOne-VL 4B" })
    ).toBeDisabled()
  })

  it("says what it couldn't find", async () => {
    openWithSelect({
      note: {
        kind: "not-found",
        message:
          'Couldn\'t find "the dog". Try other words, or paint it with the brush.',
      },
    })
    await loadPicture()
    expect(screen.getByRole("status")).toHaveTextContent(
      'Couldn\'t find "the dog"'
    )
  })

  it("shows a failure with what to try next", async () => {
    openWithSelect({
      note: { kind: "error", message: "ComfyUI exited unexpectedly" },
    })
    await loadPicture()
    expect(
      screen.getByRole("button", { name: /Copy diagnostics/ })
    ).toBeInTheDocument()
  })

  it("says when the mask it made can't be loaded, and lets it go", async () => {
    const { select, update } = openWithSelect()
    await loadPicture()
    update({ mask: "asset://C:/up/upload_sel.png" })
    fireEvent.error(selectionImage())
    expect(select.onMaskTaken).toHaveBeenCalledTimes(1)
    expect(
      screen.getByText(/The selection couldn't be loaded/)
    ).toBeInTheDocument()
    expect(screen.getByRole("button", { name: /Clear/ })).toBeDisabled()
  })

  it("has no axe violations", async () => {
    openWithSelect({ model: { ...MODEL, ready: false } })
    await loadPicture()
    await expectNoAxeViolations()
  })
})
