/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { act, fireEvent, render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { expectNoAxeViolations } from "@/test/axe"

const selectorMocks = vi.hoisted(() => ({
  selected: { name: "BP" } as { name: string } | null,
  activeArch: "sdxl" as string | null,
  detail: null as { flowType?: string } | null,
  canEdit: false,
  editing: false,
  canLayout: false,
}))

vi.mock("@/components/studio/store", async () => {
  const { createTestStudioStore } = await import("@/test/create-test-store")
  const store = createTestStudioStore()
  store.setState({
    desktop: true,
    prompt: "",
    controlValues: {},
    genStep: null,
    aspectId: "1:1",
    sideLength: 1024,
    queuePulseToken: 0,
    applySize: vi.fn(),
    handleGenerate: vi.fn(async () => {}),
    setPickerOpen: vi.fn(),
    openImageToPrompt: vi.fn(),
    openPromptEnhancer: vi.fn(),
    setPrompt: (v) =>
      store.setState((s) => ({
        prompt: typeof v === "function" ? v(s.prompt) : v,
      })),
    setControlValues: (fn: unknown) => {
      const prev = store.getState().controlValues
      const next =
        typeof fn === "function"
          ? (fn as (p: Record<string, unknown>) => Record<string, unknown>)(
              prev
            )
          : fn
      store.setState({ controlValues: next as Record<string, unknown> })
    },
  })
  return {
    useStudioStore: Object.assign(
      (sel: (s: unknown) => unknown) => sel(store.getState()),
      {
        getState: () => store.getState(),
        setState: store.setState,
        subscribe: store.subscribe,
      }
    ),
    useStudioSelector: (sel: (s: unknown) => unknown) => sel(store.getState()),
  }
})
// The start image's src goes through Tauri's asset URLs.
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => p,
}))
vi.mock("@/components/studio/selectors", () => ({
  selectActiveArch: () => selectorMocks.activeArch,
  selectActiveDetail: () => selectorMocks.detail,
  selectCanEdit: () => selectorMocks.canEdit,
  selectCanLayout: () => selectorMocks.canLayout,
  selectEditing: () => selectorMocks.editing,
  selectCanGenerate: () => true,
  selectGenerateLane: () => ({
    state: "idle",
    message: null,
    step: null,
    max: null,
  }),
  selectHasNegativePrompt: () => true,
  selectHasSizeControls: () => true,
  selectSelected: () => selectorMocks.selected,
  selectSizeLabel: () => "1024×1024",
  selectStudioLabel: () => "Image",
}))
vi.mock("@/components/ui/popover", () => ({
  Popover: ({ children }: { children?: React.ReactNode }) => (
    <div>{children}</div>
  ),
  PopoverTrigger: ({
    children,
    ...rest
  }: {
    children?: React.ReactNode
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
    max,
    step,
  }: {
    onValueChange?: (v: number[]) => void
    max?: number
    step?: number
  }) => (
    <button
      type="button"
      data-max={max}
      data-step={step}
      onClick={() => onValueChange?.([768])}
    >
      mock-side-slider
    </button>
  ),
}))

import { BlueprintButton } from "@/components/catalog/blueprint-button"
import { PromptBar, StudioPromptBar } from "./prompt-bar"
import type { GenerateLaneView } from "@/lib/generate-lane"

const IDLE: GenerateLaneView = {
  state: "idle",
  message: null,
  step: null,
  max: null,
}

/** A ready, idle bar; tests override what they check. */
function barProps() {
  return {
    prompt: "p",
    onPromptChange: vi.fn(),
    showNegative: false,
    negativePrompt: "",
    onNegativeChange: vi.fn(),
    canGenerate: true,
    studioLabel: "Image",
    lane: IDLE,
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

describe("PromptBar", () => {
  beforeEach(() => {
    selectorMocks.selected = { name: "BP" }
    selectorMocks.detail = null
    selectorMocks.canEdit = false
    selectorMocks.editing = false
    selectorMocks.canLayout = false
    vi.useFakeTimers({ shouldAdvanceTime: true })
  })

  it("Add to queue generates, and a queued Generate is announced for a moment", async () => {
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime })
    const onGenerate = vi.fn(async () => {})
    render(
      <PromptBar
        {...barProps()}
        lane={{ state: "running", message: "Generating…", step: 2, max: 10 }}
        onGenerate={onGenerate}
        queuePulseToken={1}
      />
    )
    expect(screen.getByText("Image added to the queue")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: /Add to queue/i }))
    expect(onGenerate).toHaveBeenCalled()
    act(() => {
      vi.advanceTimersByTime(1200)
    })
    expect(screen.queryByText("Image added to the queue")).toBeNull()
  })

  it("an empty prompt offers Image to Prompt; a written one offers Enhance prompt", async () => {
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime })
    const onOpenImageToPrompt = vi.fn()
    const onOpenPromptEnhancer = vi.fn()
    const bar = (prompt: string) => (
      <PromptBar
        {...barProps()}
        prompt={prompt}
        onOpenImageToPrompt={onOpenImageToPrompt}
        onOpenPromptEnhancer={onOpenPromptEnhancer}
      />
    )
    const { rerender } = render(bar(""))
    expect(screen.queryByLabelText("Enhance prompt")).toBeNull()
    await user.click(screen.getByLabelText("Image to Prompt"))
    expect(onOpenImageToPrompt).toHaveBeenCalled()

    rerender(bar("hello"))
    expect(screen.queryByLabelText("Image to Prompt")).toBeNull()
    await user.click(screen.getByLabelText("Enhance prompt"))
    expect(onOpenPromptEnhancer).toHaveBeenCalled()
  })

  it("a studio that can't generate yet says so in the prompt box", () => {
    render(
      <PromptBar {...barProps()} canGenerate={false} studioLabel="Video" />
    )
    expect(
      screen.getByPlaceholderText(/not available yet/i)
    ).toBeInTheDocument()
  })

  it("reports what is typed in the prompt and the negative prompt", () => {
    const onPromptChange = vi.fn()
    const onNegativeChange = vi.fn()
    render(
      <PromptBar
        {...barProps()}
        onPromptChange={onPromptChange}
        showNegative
        negativePrompt="n"
        onNegativeChange={onNegativeChange}
      />
    )
    fireEvent.change(screen.getByDisplayValue("p"), {
      target: { value: "p2" },
    })
    expect(onPromptChange).toHaveBeenCalledWith("p2")
    fireEvent.change(screen.getByDisplayValue("n"), {
      target: { value: "n2" },
    })
    expect(onNegativeChange).toHaveBeenCalledWith("n2")
  })

  it("picking an aspect or a side length applies that size", async () => {
    vi.useRealTimers()
    const onApply = vi.fn()
    render(<PromptBar {...barProps()} hasSizeControls onApplySize={onApply} />)
    await userEvent.click(screen.getByRole("button", { name: /16:9/ }))
    expect(onApply).toHaveBeenLastCalledWith("16:9", 1024)
    await userEvent.click(screen.getByText("mock-side-slider"))
    expect(onApply).toHaveBeenLastCalledWith("1:1", 768)
  })

  it("the size slider stops at the Blueprint's largest size, in its grid, with no quick picks above it", () => {
    const { rerender } = render(<PromptBar {...barProps()} hasSizeControls />)
    // No Blueprint caps: the old 256–4096 range in 64 px steps.
    let slider = screen.getByText("mock-side-slider")
    expect(slider).toHaveAttribute("data-max", "4096")
    expect(slider).toHaveAttribute("data-step", "64")
    expect(screen.getByRole("button", { name: "2048" })).toBeInTheDocument()

    // Animagine (SDXL caps): 1024, in 64 px steps; 1536 and 2048 are gone.
    rerender(
      <PromptBar
        {...barProps()}
        hasSizeControls
        sizeCaps={{ maxMegapixels: 1.05, maxSide: 1536, step: 64 }}
      />
    )
    slider = screen.getByText("mock-side-slider")
    expect(slider).toHaveAttribute("data-max", "1024")
    expect(slider).toHaveAttribute("data-step", "64")
    expect(screen.getByRole("button", { name: "1024" })).toBeInTheDocument()
    expect(screen.queryByRole("button", { name: "1536" })).toBeNull()
    expect(screen.queryByRole("button", { name: "2048" })).toBeNull()

    // Qwen Image 2512: its native 1328 is reachable on a 16 px grid.
    rerender(
      <PromptBar
        {...barProps()}
        hasSizeControls
        sizeCaps={{ maxMegapixels: 1.8, maxSide: 1664, step: 16 }}
      />
    )
    slider = screen.getByText("mock-side-slider")
    expect(slider).toHaveAttribute("data-max", "1328")
    expect(slider).toHaveAttribute("data-step", "16")
  })

  it("while a job starts, before its first step, the progress bar is empty and says so", () => {
    render(
      <PromptBar
        {...barProps()}
        lane={{ state: "running", message: "Starting…", step: null, max: null }}
      />
    )
    const bar = screen.getByRole("progressbar", {
      name: /Generation progress/i,
    })
    expect(bar).toHaveAttribute("aria-valuenow", "0")
    expect(bar).toHaveAttribute("aria-valuetext", "Starting…")
    expect(bar.querySelector("[style]")).toHaveStyle({ width: "0%" })
  })

  it("fills by step while running, and shows no frozen fill when paused or waiting", () => {
    const props = {
      prompt: "p",
      onPromptChange: vi.fn(),
      showNegative: false,
      negativePrompt: "",
      onNegativeChange: vi.fn(),
      canGenerate: true,
      studioLabel: "Image",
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
    const { rerender } = render(
      <PromptBar
        {...props}
        lane={{ state: "running", message: "Generating…", step: 5, max: 20 }}
      />
    )
    const bar = () =>
      screen.getByRole("progressbar", { name: /Generation progress/i })
    expect(bar()).toHaveAttribute("aria-valuenow", "5")
    expect(bar()).toHaveAttribute("aria-valuemax", "20")
    expect(bar().querySelector("[style]")).toHaveStyle({ width: "25%" })

    for (const lane of [
      { state: "paused", message: "Paused", step: null, max: null },
      {
        state: "queued",
        message: "Waiting in the queue",
        step: null,
        max: null,
      },
    ] as const) {
      rerender(<PromptBar {...props} lane={lane} />)
      expect(bar()).not.toHaveAttribute("aria-valuenow")
      expect(bar()).toHaveAttribute("aria-valuetext", lane.message)
      expect(bar().querySelector("[style]")).toBeNull()
      // A new generate still queues behind the paused or waiting one.
      expect(
        screen.getByRole("button", { name: /Add to queue/i })
      ).toBeInTheDocument()
    }

    rerender(<PromptBar {...props} lane={IDLE} />)
    expect(
      screen.getByRole("button", { name: /^Generate$/ })
    ).toBeInTheDocument()
    // At rest the line is a divider, not a progressbar stuck at nothing.
    expect(screen.queryByRole("progressbar")).toBeNull()
  })

  it("generates on Ctrl+Enter from the prompt, once while one is pending", async () => {
    let finish = () => {}
    const onGenerate = vi.fn(
      () => new Promise<void>((resolve) => (finish = resolve))
    )
    render(
      <PromptBar
        {...barProps()}
        prompt="a cat"
        showNegative
        onGenerate={onGenerate}
      />
    )
    const promptField = screen.getByRole("textbox", { name: "Prompt" })
    fireEvent.keyDown(promptField, { key: "Enter" })
    expect(onGenerate).not.toHaveBeenCalled()
    fireEvent.keyDown(promptField, { key: "Enter", ctrlKey: true })
    expect(onGenerate).toHaveBeenCalledTimes(1)
    fireEvent.keyDown(
      screen.getByRole("textbox", { name: "Negative prompt" }),
      {
        key: "Enter",
        ctrlKey: true,
      }
    )
    expect(onGenerate).toHaveBeenCalledTimes(1)
    await act(async () => finish())
    fireEvent.keyDown(promptField, { key: "Enter", metaKey: true })
    expect(onGenerate).toHaveBeenCalledTimes(2)
    expect(screen.getByRole("button", { name: /^Generate$/ })).toHaveAttribute(
      "aria-keyshortcuts",
      "Control+Enter"
    )
  })

  it("does not generate on Ctrl+Enter when generation is unavailable", () => {
    const onGenerate = vi.fn()
    render(
      <PromptBar {...barProps()} canGenerate={false} onGenerate={onGenerate} />
    )
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Prompt" }), {
      key: "Enter",
      ctrlKey: true,
    })
    expect(onGenerate).not.toHaveBeenCalled()
  })

  it("cancels the image being made on Escape, only while one holds the lane", () => {
    const onCancelGenerate = vi.fn()
    const { rerender } = render(
      <PromptBar
        {...barProps()}
        onCancelGenerate={onCancelGenerate}
        lane={{ state: "running", message: "Generating…", step: 1, max: 8 }}
      />
    )
    const promptField = screen.getByRole("textbox", { name: "Prompt" })
    expect(promptField).toHaveAccessibleDescription(
      /Escape cancels the image being made/
    )
    fireEvent.keyDown(promptField, { key: "Escape" })
    expect(onCancelGenerate).toHaveBeenCalledTimes(1)

    rerender(
      <PromptBar
        {...barProps()}
        onCancelGenerate={onCancelGenerate}
        lane={{ state: "paused", message: "Paused", step: null, max: null }}
      />
    )
    fireEvent.keyDown(promptField, { key: "Escape" })
    expect(onCancelGenerate).toHaveBeenCalledTimes(2)

    // Waiting generates are the queue rail's to cancel; idle has nothing.
    for (const lane of [
      {
        state: "queued",
        message: "Waiting in the queue",
        step: null,
        max: null,
      },
      IDLE,
    ] as const) {
      rerender(
        <PromptBar
          {...barProps()}
          onCancelGenerate={onCancelGenerate}
          lane={lane}
        />
      )
      fireEvent.keyDown(promptField, { key: "Escape" })
    }
    expect(onCancelGenerate).toHaveBeenCalledTimes(2)
    expect(promptField).toHaveAccessibleDescription("Ctrl+Enter generates.")
  })

  it("names its fields and shows which size is picked", () => {
    render(<PromptBar {...barProps()} showNegative hasSizeControls />)
    expect(screen.getByRole("textbox", { name: "Prompt" })).toBeInTheDocument()
    expect(
      screen.getByRole("textbox", { name: "Negative prompt" })
    ).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "1024" })).toHaveAttribute(
      "aria-pressed",
      "true"
    )
    expect(screen.getByRole("button", { name: "768" })).toHaveAttribute(
      "aria-pressed",
      "false"
    )
    const aspects = screen
      .getAllByRole("button")
      .filter((b) => b.hasAttribute("aria-pressed") && /:/.test(b.textContent!))
    expect(
      aspects.filter((b) => b.getAttribute("aria-pressed") === "true")
    ).toHaveLength(1)
  })

  it("picks how many images one Generate makes, and says so on the button", async () => {
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime })
    const onBatchCountChange = vi.fn()
    const { rerender } = render(
      <PromptBar
        {...barProps()}
        batchCount={1}
        onBatchCountChange={onBatchCountChange}
      />
    )
    // The popover is mocked flat: its trigger shows the count.
    expect(screen.getByText("×1")).toBeInTheDocument()
    const counts = within(
      screen.getByRole("group", { name: "Images per Generate" })
    ).getAllByRole("button")
    expect(counts.map((b) => b.textContent)).toEqual([
      "1",
      "2",
      "3",
      "4",
      "5",
      "6",
      "7",
      "8",
    ])
    expect(counts[0]).toHaveAttribute("aria-pressed", "true")
    await user.click(counts[3]!)
    expect(onBatchCountChange).toHaveBeenCalledWith(4)
    expect(screen.getByRole("button", { name: "Generate" })).toBeInTheDocument()

    rerender(
      <PromptBar
        {...barProps()}
        batchCount={4}
        onBatchCountChange={onBatchCountChange}
        queuePulseToken={1}
      />
    )
    expect(
      screen.getByRole("button", { name: "Generate 4" })
    ).toBeInTheDocument()
    expect(screen.getByText("4 images added to the queue")).toBeInTheDocument()
    rerender(
      <PromptBar
        {...barProps()}
        batchCount={4}
        onBatchCountChange={onBatchCountChange}
        lane={{ state: "queued", message: "Waiting", step: null, max: null }}
      />
    )
    expect(
      screen.getByRole("button", { name: "Add 4 to queue" })
    ).toBeInTheDocument()
  })

  it("has no batch picker when the page cannot batch", () => {
    render(<PromptBar {...barProps()} />)
    expect(
      screen.queryByRole("group", { name: "Images per Generate" })
    ).not.toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Generate" })).toBeInTheDocument()
  })

  it("StudioPromptBar wires store and size/negative", async () => {
    const user = userEvent.setup()
    const { useStudioStore } = await import("@/components/studio/store")
    const r1 = render(<StudioPromptBar />)
    expect(
      screen.getByPlaceholderText(/Describe the image/i)
    ).toBeInTheDocument()
    const neg = screen.getByPlaceholderText(/Negative prompt/i)
    fireEvent.change(neg, { target: { value: "blur" } })
    const aspect = screen
      .getAllByRole("button")
      .find((b) => /16:9/.test(b.textContent ?? ""))
    if (aspect) await user.click(aspect)
    await user.click(screen.getByText("mock-side-slider"))
    await user.click(screen.getByLabelText("Image to Prompt"))
    await user.click(screen.getByText("BP"))
    await user.click(screen.getByText("Generate"))
    expect(useStudioStore.getState().openImageToPrompt).toHaveBeenCalled()
    expect(useStudioStore.getState().setPickerOpen).toHaveBeenCalledWith(true)
    expect(useStudioStore.getState().handleGenerate).toHaveBeenCalled()
    r1.unmount()

    useStudioStore.setState({ prompt: "hello" })
    const r2 = render(<StudioPromptBar />)
    await user.click(screen.getByLabelText("Enhance prompt"))
    expect(useStudioStore.getState().openPromptEnhancer).toHaveBeenCalled()

    // The batch picker writes the store's batch count.
    await user.click(
      within(
        screen.getByRole("group", { name: "Images per Generate" })
      ).getByText("3")
    )
    expect(useStudioStore.getState().batchCount).toBe(3)
    r2.unmount()
    render(<StudioPromptBar />)
    expect(
      screen.getByRole("button", { name: "Generate 3" })
    ).toBeInTheDocument()
  })

  it("adds a style's words with one click and takes them out with another", async () => {
    const onPromptChange = vi.fn()
    const { rerender } = render(
      <PromptBar
        {...barProps()}
        prompt="a cat"
        onPromptChange={onPromptChange}
      />
    )
    const styles = screen.getByRole("group", { name: "Styles" })
    const cinematic = within(styles).getByRole("button", { name: "Cinematic" })
    expect(cinematic).toHaveAttribute("aria-pressed", "false")
    await userEvent.click(cinematic)
    const styled = onPromptChange.mock.calls[0][0] as string
    expect(styled).toMatch(/^a cat, cinematic film still, /)

    rerender(
      <PromptBar
        {...barProps()}
        prompt={styled}
        onPromptChange={onPromptChange}
      />
    )
    expect(
      within(screen.getByRole("group", { name: "Styles" })).getByRole(
        "button",
        { name: "Cinematic" }
      )
    ).toHaveAttribute("aria-pressed", "true")
    await userEvent.click(
      within(screen.getByRole("group", { name: "Styles" })).getByRole(
        "button",
        { name: "Cinematic" }
      )
    )
    expect(onPromptChange).toHaveBeenLastCalledWith("a cat")
    // The tip explains wildcards where the styles are.
    expect(screen.getByText("{red|blue|green}")).toBeInTheDocument()
  })

  it("offers the prompt library only when a prompt can be put back", () => {
    const { rerender } = render(<PromptBar {...barProps()} />)
    expect(screen.queryByRole("button", { name: "Prompts" })).toBeNull()
    rerender(<PromptBar {...barProps()} onUsePrompt={vi.fn()} />)
    expect(screen.getByRole("button", { name: "Prompts" })).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Styles" })).toBeInTheDocument()
  })

  it("StudioPromptBar puts a library prompt in the store", async () => {
    const { useStudioStore } = await import("@/components/studio/store")
    render(<StudioPromptBar />)
    expect(screen.getByRole("button", { name: "Prompts" })).toBeInTheDocument()
    useStudioStore.getState().applyLibraryPrompt({
      prompt: "from the library",
      negative: "",
    })
    expect(useStudioStore.getState().prompt).toBe("from the library")
  })

  it("shows the shared Blueprint button, which opens the Blueprint picker", async () => {
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime })
    const onOpenBlueprintPicker = vi.fn()
    const { rerender } = render(
      <PromptBar
        {...barProps()}
        onOpenBlueprintPicker={onOpenBlueprintPicker}
      />
    )
    const button = screen.getByRole("button", { name: "BP" })
    // The same button Chat's composer shows.
    const shared = render(<BlueprintButton name="BP" onClick={() => {}} />)
    expect(button.outerHTML).toBe(shared.container.innerHTML)
    shared.unmount()
    await user.click(button)
    expect(onOpenBlueprintPicker).toHaveBeenCalledTimes(1)
    rerender(
      <PromptBar
        {...barProps()}
        canGenerate={false}
        onOpenBlueprintPicker={onOpenBlueprintPicker}
      />
    )
    expect(screen.getByRole("button", { name: "BP" })).toBeDisabled()
  })

  it("StudioPromptBar's Blueprint button opens Studio's picker", async () => {
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime })
    const { useStudioStore } = await import("@/components/studio/store")
    render(<StudioPromptBar />)
    await user.click(screen.getByRole("button", { name: "BP" }))
    expect(useStudioStore.getState().setPickerOpen).toHaveBeenCalledWith(true)
  })

  it("StudioPromptBar handles missing blueprint name", () => {
    selectorMocks.selected = null
    render(<StudioPromptBar />)
    expect(screen.getByText("Choose blueprint")).toBeInTheDocument()
  })

  it("StudioPromptBar offers Edit mode only for a Blueprint that can edit", async () => {
    const { useStudioStore } = await import("@/components/studio/store")
    const setEditMode = vi.fn()
    useStudioStore.setState({
      studioTab: "image",
      startImage: { path: "C:/gallery/sky.png", sourceId: "g1", fitted: true },
      setEditMode,
    })
    try {
      const r1 = render(<StudioPromptBar />)
      expect(
        screen.queryByRole("group", { name: "Vary or edit" })
      ).not.toBeInTheDocument()
      r1.unmount()

      selectorMocks.canEdit = true
      const r2 = render(<StudioPromptBar />)
      await userEvent.click(screen.getByRole("button", { name: "Edit" }))
      expect(setEditMode).toHaveBeenCalledWith(true)
      r2.unmount()

      // Editing: the prompt asks what to change.
      selectorMocks.editing = true
      const r3 = render(<StudioPromptBar />)
      expect(screen.getByLabelText("Prompt")).toHaveAttribute(
        "placeholder",
        "Say what to change, like “make the sky purple”."
      )
      r3.unmount()

      // A Blueprint that only edits has no Vary to switch to.
      selectorMocks.detail = { flowType: "edit" }
      render(<StudioPromptBar />)
      expect(
        screen.queryByRole("group", { name: "Vary or edit" })
      ).not.toBeInTheDocument()
    } finally {
      useStudioStore.setState({ startImage: null })
    }
  })
})

describe("PromptBar layout", () => {
  beforeEach(() => {
    selectorMocks.canLayout = false
  })

  it("offers Layout only when it can open it, with how many boxes it has", async () => {
    const r1 = render(<PromptBar {...barProps()} />)
    expect(
      screen.queryByRole("button", { name: /^Layout/ })
    ).not.toBeInTheDocument()
    r1.unmount()

    const onOpenLayout = vi.fn()
    const r2 = render(<PromptBar {...barProps()} onOpenLayout={onOpenLayout} />)
    await userEvent.click(screen.getByRole("button", { name: "Layout" }))
    expect(onOpenLayout).toHaveBeenCalledOnce()
    r2.unmount()

    render(
      <PromptBar
        {...barProps()}
        onOpenLayout={onOpenLayout}
        layoutBoxCount={2}
      />
    )
    expect(
      screen.getByRole("button", { name: "Layout: 2 boxes" })
    ).toBeInTheDocument()
  })

  it("StudioPromptBar offers Layout on a Blueprint that reads one, counting labelled boxes", async () => {
    const { useStudioStore } = await import("@/components/studio/store")
    const setLayoutEditorOpen = vi.fn()
    useStudioStore.setState({
      setLayoutEditorOpen,
      layoutBoxes: [
        { x: 0, y: 0, width: 0.5, height: 0.5, label: "a red car" },
        { x: 0.5, y: 0.5, width: 0.5, height: 0.5, label: " " },
      ],
    })
    try {
      const r1 = render(<StudioPromptBar />)
      expect(
        screen.queryByRole("button", { name: /^Layout/ })
      ).not.toBeInTheDocument()
      r1.unmount()

      selectorMocks.canLayout = true
      render(<StudioPromptBar />)
      await userEvent.click(
        screen.getByRole("button", { name: "Layout: 1 box" })
      )
      expect(setLayoutEditorOpen).toHaveBeenCalledWith(true)
    } finally {
      useStudioStore.setState({ layoutBoxes: [] })
    }
  })
})

describe("PromptBar accessibility", () => {
  it("has no axe violations", async () => {
    render(
      <PromptBar
        {...barProps()}
        hasSizeControls
        showNegative
        onOpenLayout={vi.fn()}
        layoutBoxCount={3}
      />
    )
    await expectNoAxeViolations()
  })
})
