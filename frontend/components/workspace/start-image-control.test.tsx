/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { cleanup, fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { expectNoAxeViolations } from "@/test/axe"

vi.mock("@/components/ui/popover", () => ({
  Popover: ({ children }: { children?: React.ReactNode }) => (
    <div>{children}</div>
  ),
  PopoverTrigger: ({
    children,
    render: _render,
    ...rest
  }: {
    children?: React.ReactNode
    render?: unknown
  } & React.ButtonHTMLAttributes<HTMLButtonElement>) => (
    <button type="button" {...rest}>
      {children}
    </button>
  ),
  PopoverPopup: ({
    children,
    onPaste,
  }: {
    children?: React.ReactNode
    onPaste?: React.ClipboardEventHandler
  }) => (
    <div data-testid="popover" onPaste={onPaste}>
      {children}
    </div>
  ),
}))
vi.mock("@/components/ui/slider", () => ({
  Slider: ({
    onValueChange,
    "aria-label": label,
  }: {
    onValueChange?: (v: number[]) => void
    "aria-label"?: string
  }) => (
    <button type="button" onClick={() => onValueChange?.([0.25])}>
      {label}
    </button>
  ),
}))

import { PromptBar } from "./prompt-bar"
import { StartImageControl } from "./start-image-control"

function png(name = "photo.png") {
  return new File([new Uint8Array([1])], name, { type: "image/png" })
}

function controlProps() {
  return {
    src: null as string | null,
    strength: 0.6,
    onStrengthChange: vi.fn(),
    onFile: vi.fn(),
    onClear: vi.fn(),
    onImageSize: vi.fn(),
  }
}

describe("StartImageControl", () => {
  it("picks an image to start from when there is none", async () => {
    const props = controlProps()
    render(<StartImageControl {...props} />)
    const input = screen.getByLabelText("Image to start from")
    expect(input).toHaveAttribute("accept", "image/png,image/jpeg,image/webp")
    expect(
      screen.getByRole("button", { name: "Start from an image" })
    ).toBeInTheDocument()

    await userEvent.upload(input as HTMLInputElement, png())
    expect(props.onFile).toHaveBeenCalledWith(expect.any(File))
    // Cleared, so picking the same file again still fires.
    expect((input as HTMLInputElement).value).toBe("")
  })

  it("shows the start image, its strength, and changes or removes it", async () => {
    const props = { ...controlProps(), src: "asset://C:/gallery/a.png" }
    render(<StartImageControl {...props} />)
    // (The real trigger takes its name from the Button it renders.)
    const trigger = screen.getByText("Vary · 60%").closest("button")!

    // The picture's size goes up once it loads, to match the shape.
    const thumb = trigger.querySelector("img")!
    Object.defineProperty(thumb, "naturalWidth", { value: 1920 })
    Object.defineProperty(thumb, "naturalHeight", { value: 1080 })
    fireEvent.load(thumb)
    expect(props.onImageSize).toHaveBeenCalledWith(1920, 1080)

    await userEvent.click(
      screen.getByText("How much to change", { selector: "button" })
    )
    expect(props.onStrengthChange).toHaveBeenCalledWith(0.25)

    await userEvent.click(screen.getByRole("button", { name: /Remove/ }))
    expect(props.onClear).toHaveBeenCalled()

    await userEvent.upload(screen.getByLabelText("Image to start from"), png())
    expect(props.onFile).toHaveBeenCalled()
  })

  it("opens the mask editor, and says when it inpaints or outpaints", async () => {
    const onEditMask = vi.fn()
    const onClearMask = vi.fn()
    const props = { ...controlProps(), src: "asset://C:/gallery/a.png" }
    const { rerender } = render(
      <StartImageControl {...props} onEditMask={onEditMask} />
    )
    await userEvent.click(
      screen.getByRole("button", { name: /Inpaint or outpaint/ })
    )
    expect(onEditMask).toHaveBeenCalled()
    // A plain Vary has nothing to clear.
    expect(
      screen.queryByRole("button", { name: /Vary the whole image/ })
    ).not.toBeInTheDocument()

    rerender(
      <StartImageControl
        {...props}
        strength={1}
        mode="inpaint"
        onEditMask={onEditMask}
        onClearMask={onClearMask}
      />
    )
    expect(screen.getByText("Inpaint · 100%")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: /Edit mask and canvas/ })
    )
    expect(onEditMask).toHaveBeenCalledTimes(2)
    await userEvent.click(
      screen.getByRole("button", { name: /Vary the whole image/ })
    )
    expect(onClearMask).toHaveBeenCalled()

    rerender(
      <StartImageControl
        {...props}
        mode="outpaint"
        onEditMask={onEditMask}
        onClearMask={onClearMask}
      />
    )
    expect(screen.getByText("Outpaint · 60%")).toBeInTheDocument()
  })

  it("picks the inpaint area, only for an inpaint", async () => {
    const onInpaintAreaChange = vi.fn()
    const props = {
      ...controlProps(),
      src: "asset://C:/gallery/a.png",
      onEditMask: vi.fn(),
      onInpaintAreaChange,
    }
    const { rerender } = render(<StartImageControl {...props} mode="inpaint" />)
    const around = screen.getByRole("button", { name: "Around the mask" })
    const whole = screen.getByRole("button", { name: "Whole image" })
    // Around the mask is the default.
    expect(around).toHaveAttribute("aria-pressed", "true")
    expect(whole).toHaveAttribute("aria-pressed", "false")
    await userEvent.click(whole)
    expect(onInpaintAreaChange).toHaveBeenCalledWith("whole")

    rerender(
      <StartImageControl {...props} mode="inpaint" inpaintArea="whole" />
    )
    expect(screen.getByRole("button", { name: "Whole image" })).toHaveAttribute(
      "aria-pressed",
      "true"
    )

    // An outpaint samples the whole canvas, and a plain Vary has no mask.
    for (const mode of ["outpaint", "vary"] as const) {
      rerender(<StartImageControl {...props} mode={mode} />)
      expect(
        screen.queryByRole("group", { name: "Inpaint area" })
      ).not.toBeInTheDocument()
    }
    // Nor where the Blueprint can't inpaint.
    rerender(
      <StartImageControl {...props} mode="inpaint" onEditMask={undefined} />
    )
    expect(
      screen.queryByRole("group", { name: "Inpaint area" })
    ).not.toBeInTheDocument()
  })

  it("hides the mask editor where the Blueprint can't inpaint, and says a mask is not used", () => {
    const props = { ...controlProps(), src: "asset://C:/gallery/a.png" }
    const { rerender } = render(<StartImageControl {...props} />)
    expect(
      screen.queryByRole("button", { name: /Inpaint or outpaint/ })
    ).not.toBeInTheDocument()

    rerender(
      <StartImageControl
        {...props}
        mode="inpaint"
        archLabel="Dall-E"
        onClearMask={vi.fn()}
      />
    )
    // The whole image is varied there, and the chip says so.
    expect(screen.getByText("Vary · 60%")).toBeInTheDocument()
    expect(
      screen.getByText(/Dall-E models can't repaint part of an image/)
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: /Vary the whole image/ })
    ).toBeInTheDocument()
  })

  it("offers Edit only where the Blueprint can edit", async () => {
    const onEditingChange = vi.fn()
    const props = {
      ...controlProps(),
      src: "asset://C:/gallery/a.png",
      onEditMask: vi.fn(),
    }
    const { rerender } = render(<StartImageControl {...props} />)
    // A Blueprint that can't edit offers Vary alone.
    expect(
      screen.queryByRole("group", { name: "Vary or edit" })
    ).not.toBeInTheDocument()

    rerender(<StartImageControl {...props} onEditingChange={onEditingChange} />)
    const vary = screen.getByRole("button", { name: "Vary" })
    const edit = screen.getByRole("button", { name: "Edit" })
    expect(vary).toHaveAttribute("aria-pressed", "true")
    expect(edit).toHaveAttribute("aria-pressed", "false")
    await userEvent.click(edit)
    expect(onEditingChange).toHaveBeenCalledWith(true)
  })

  it("in Edit mode asks for words, with no strength or mask", async () => {
    const onEditingChange = vi.fn()
    render(
      <StartImageControl
        {...controlProps()}
        src="asset://C:/gallery/a.png"
        mode="inpaint"
        onEditMask={vi.fn()}
        onClearMask={vi.fn()}
        onInpaintAreaChange={vi.fn()}
        editing
        onEditingChange={onEditingChange}
      />
    )
    // The chip says Edit, with no strength: an edit redraws nothing.
    expect(screen.getByText("Edit", { selector: "span" })).toBeInTheDocument()
    expect(screen.queryByText(/%/)).not.toBeInTheDocument()
    expect(screen.getByText(/make the sky purple/)).toBeInTheDocument()
    for (const hidden of [
      "How much to change",
      "Edit mask and canvas",
      "Vary the whole image",
    ]) {
      expect(screen.queryByText(hidden)).not.toBeInTheDocument()
    }
    expect(
      screen.queryByRole("group", { name: "Inpaint area" })
    ).not.toBeInTheDocument()
    // Change, Paste and Remove still work on the picture.
    expect(screen.getByRole("button", { name: /Change/ })).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Vary" }))
    expect(onEditingChange).toHaveBeenCalledWith(false)
  })

  it("picks a picture to edit when there is none in Edit mode", () => {
    render(<StartImageControl {...controlProps()} editing />)
    expect(
      screen.getByRole("button", { name: "Pick a picture to edit" })
    ).toHaveTextContent("Edit")
  })

  it("pastes an image to start from with Paste, or Ctrl+V on the control", async () => {
    const onPasteImage = vi.fn()
    const { rerender } = render(
      <StartImageControl {...controlProps()} onPasteImage={onPasteImage} />
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Paste an image to start from" })
    )
    expect(onPasteImage).toHaveBeenCalledTimes(1)
    // Ctrl+V on the focused Vary button: taken here, not left to the page.
    const vary = screen.getByRole("button", { name: "Start from an image" })
    vary.focus()
    expect(fireEvent.paste(vary)).toBe(false)
    expect(onPasteImage).toHaveBeenCalledTimes(2)

    // With an image: Paste in the popover, and Ctrl+V on the chip or in the
    // open popover.
    rerender(
      <StartImageControl
        {...controlProps()}
        src="asset://C:/gallery/a.png"
        onPasteImage={onPasteImage}
      />
    )
    await userEvent.click(screen.getByRole("button", { name: "Paste" }))
    expect(onPasteImage).toHaveBeenCalledTimes(3)
    fireEvent.paste(screen.getByText("Vary · 60%").closest("button")!)
    fireEvent.paste(screen.getByTestId("popover"))
    expect(onPasteImage).toHaveBeenCalledTimes(5)
  })

  it("offers no Paste without a handler, and takes none while disabled", () => {
    const onPasteImage = vi.fn()
    const { rerender } = render(<StartImageControl {...controlProps()} />)
    expect(
      screen.queryByRole("button", { name: "Paste an image to start from" })
    ).toBeNull()
    expect(
      fireEvent.paste(
        screen.getByRole("button", { name: "Start from an image" })
      )
    ).toBe(true)

    rerender(
      <StartImageControl
        {...controlProps()}
        onPasteImage={onPasteImage}
        disabled
      />
    )
    // (A tooltip keeps a disabled button focusable: aria-disabled.)
    const paste = screen.getByRole("button", {
      name: "Paste an image to start from",
    })
    expect(paste).toHaveAttribute("aria-disabled", "true")
    fireEvent.click(paste)
    fireEvent.paste(screen.getByRole("button", { name: "Start from an image" }))
    expect(onPasteImage).not.toHaveBeenCalled()
  })

  it("has no axe violations", async () => {
    render(
      <StartImageControl
        {...controlProps()}
        src="asset://C:/gallery/a.png"
        onPasteImage={vi.fn()}
      />
    )
    await expectNoAxeViolations()
    cleanup()
    render(<StartImageControl {...controlProps()} onPasteImage={vi.fn()} />)
    await expectNoAxeViolations()
    cleanup()
    render(
      <StartImageControl
        {...controlProps()}
        src="asset://C:/gallery/a.png"
        mode="outpaint"
        onEditMask={vi.fn()}
        onClearMask={vi.fn()}
      />
    )
    await expectNoAxeViolations()
    cleanup()
    render(
      <StartImageControl
        {...controlProps()}
        src="asset://C:/gallery/a.png"
        editing
        onEditingChange={vi.fn()}
      />
    )
    await expectNoAxeViolations()
  })
})

describe("PromptBar start image", () => {
  function barProps() {
    return {
      prompt: "p",
      onPromptChange: vi.fn(),
      showNegative: false,
      negativePrompt: "",
      onNegativeChange: vi.fn(),
      canGenerate: true,
      studioLabel: "Image",
      lane: { state: "idle" as const, message: null, step: null, max: null },
      blueprintName: "BP",
      onOpenBlueprintPicker: vi.fn(),
      hasSizeControls: false,
      aspectId: "1:1",
      sideLength: 1024,
      sizeLabel: "1024×1024",
      onApplySize: vi.fn(),
      onGenerate: vi.fn(),
      queuePulseToken: 0,
    }
  }

  function dropOn(target: Element, files: File[], types = ["Files"]) {
    const dataTransfer = { files, types, dropEffect: "none" }
    fireEvent.dragEnter(target, { dataTransfer })
    fireEvent.dragOver(target, { dataTransfer })
    fireEvent.drop(target, { dataTransfer })
  }

  it("starts from an image file dropped on the bar", () => {
    const onStartImageFile = vi.fn()
    render(<PromptBar {...barProps()} onStartImageFile={onStartImageFile} />)
    const bar = screen.getByLabelText("Prompt").closest(".rounded-3xl")!

    fireEvent.dragEnter(bar, { dataTransfer: { files: [], types: ["Files"] } })
    expect(screen.getByRole("status")).toHaveTextContent(
      "Drop to start from this image"
    )
    const file = png()
    dropOn(bar, [file])
    expect(onStartImageFile).toHaveBeenCalledWith(file)
    expect(screen.queryByRole("status")).not.toBeInTheDocument()

    // Dragged text is left to the prompt field.
    onStartImageFile.mockClear()
    dropOn(bar, [], ["text/plain"])
    expect(onStartImageFile).not.toHaveBeenCalled()
  })

  it("takes no drop, and shows no Vary, without a start-image handler", () => {
    render(<PromptBar {...barProps()} />)
    expect(
      screen.queryByRole("button", { name: "Start from an image" })
    ).not.toBeInTheDocument()
    const bar = screen.getByLabelText("Prompt").closest(".rounded-3xl")!
    fireEvent.dragEnter(bar, { dataTransfer: { files: [], types: ["Files"] } })
    expect(screen.queryByRole("status")).not.toBeInTheDocument()
  })

  /** Ctrl+V into `field` with a clipboard of `types` (and `text` as plain text). */
  function pasteInto(field: Element, types: string[], text = "") {
    return fireEvent.paste(field, {
      clipboardData: {
        types,
        getData: (type: string) => (type === "text/plain" ? text : ""),
      },
    })
  }

  it("starts from an image pasted into the prompt box, and leaves text to it", () => {
    const onPasteStartImage = vi.fn()
    render(
      <PromptBar
        {...barProps()}
        onStartImageFile={vi.fn()}
        onPasteStartImage={onPasteStartImage}
      />
    )
    const promptBox = screen.getByLabelText("Prompt")

    // A copied picture or file, no text: it becomes the start image.
    expect(pasteInto(promptBox, ["Files"])).toBe(false)
    expect(onPasteStartImage).toHaveBeenCalledTimes(1)

    // Text pastes as text, even with an image beside it.
    expect(pasteInto(promptBox, ["text/plain"], "a red fox")).toBe(true)
    expect(pasteInto(promptBox, ["text/plain", "Files"], "fox.png")).toBe(true)
    // Nothing that is an image: left alone.
    expect(pasteInto(promptBox, ["text/html"])).toBe(true)
    expect(onPasteStartImage).toHaveBeenCalledTimes(1)

    // The Vary control's own Paste is the same action.
    fireEvent.click(
      screen.getByRole("button", { name: "Paste an image to start from" })
    )
    expect(onPasteStartImage).toHaveBeenCalledTimes(2)
  })

  it("takes no pasted image without a start-image handler, or while generation is unavailable", () => {
    const onPasteStartImage = vi.fn()
    const { rerender } = render(
      <PromptBar {...barProps()} onPasteStartImage={onPasteStartImage} />
    )
    expect(pasteInto(screen.getByLabelText("Prompt"), ["Files"])).toBe(true)

    rerender(
      <PromptBar
        {...barProps()}
        canGenerate={false}
        onStartImageFile={vi.fn()}
        onPasteStartImage={onPasteStartImage}
      />
    )
    expect(pasteInto(screen.getByLabelText("Prompt"), ["Files"])).toBe(true)
    expect(onPasteStartImage).not.toHaveBeenCalled()
  })

  it("takes no drop while generation is unavailable", () => {
    const onStartImageFile = vi.fn()
    render(
      <PromptBar
        {...barProps()}
        canGenerate={false}
        onStartImageFile={onStartImageFile}
      />
    )
    const bar = screen.getByLabelText("Prompt").closest(".rounded-3xl")!
    dropOn(bar, [png()])
    expect(onStartImageFile).not.toHaveBeenCalled()
  })

  it("asks what to change while editing a picture", () => {
    const props = {
      ...barProps(),
      onStartImageFile: vi.fn(),
      onEditingChange: vi.fn(),
    }
    const { rerender } = render(
      <PromptBar {...props} startImageSrc="asset://C:/gallery/a.png" editing />
    )
    expect(screen.getByLabelText("Prompt")).toHaveAttribute(
      "placeholder",
      "Say what to change, like “make the sky purple”."
    )
    expect(
      screen.getByRole("group", { name: "Vary or edit" })
    ).toBeInTheDocument()

    // A Vary, or Edit mode with no picture yet, describes a whole image.
    for (const extra of [
      { startImageSrc: "asset://C:/gallery/a.png", editing: false },
      { startImageSrc: null, editing: true },
    ]) {
      rerender(<PromptBar {...props} {...extra} />)
      expect(screen.getByLabelText("Prompt")).toHaveAttribute(
        "placeholder",
        "Describe the image you want to create."
      )
    }
  })
})
