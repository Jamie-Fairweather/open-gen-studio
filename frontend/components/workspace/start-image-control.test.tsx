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
  PopoverPopup: ({ children }: { children?: React.ReactNode }) => (
    <div>{children}</div>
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

  it("has no axe violations", async () => {
    render(
      <StartImageControl {...controlProps()} src="asset://C:/gallery/a.png" />
    )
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
})
