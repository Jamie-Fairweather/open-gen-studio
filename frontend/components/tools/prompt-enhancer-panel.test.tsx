import { beforeEach, describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

vi.mock("next/navigation", () => ({
  useRouter: () => ({ push: vi.fn() }),
}))

vi.mock("next/link", () => ({
  default: ({
    children,
    href,
    ...rest
  }: {
    children: React.ReactNode
    href: string
  }) => (
    <a href={href} {...rest}>
      {children}
    </a>
  ),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    isTauri: () => true,
    listPromptToolsModels: vi.fn(async () => {
      const { makePromptToolsModels } = await import("@/test/fixtures")
      return makePromptToolsModels({ installed: ["qwen3.5-4b"] })
    }),
  })
})

vi.mock("@/lib/notify", () => ({
  notifySuccess: vi.fn(),
  notifyError: vi.fn(),
  notifyInfo: vi.fn(),
  notify: vi.fn(),
}))

vi.mock(
  "@/components/studio/slices/session-persist",
  async (importOriginal) => {
    const actual =
      await importOriginal<
        typeof import("@/components/studio/slices/session-persist")
      >()
    return { ...actual, bindSessionPersist: vi.fn() }
  }
)

import { useStudioStore } from "@/components/studio/store"
import { PromptEnhancerPanel } from "./prompt-enhancer-panel"

describe("PromptEnhancerPanel", () => {
  beforeEach(() => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: vi.fn(async () => {}) },
    })
    useStudioStore.setState({
      prompt: "studio seed",
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        input: "",
        result: "",
        negative: null,
        target: "auto",
        mode: "expand",
        styleLook: "cinematic",
        busy: false,
        status: null,
        error: null,
        jobId: null,
        thinking: false,
        progress: null,
        reasoning: null,
      },
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
      detail: null,
      selectedId: null,
      blueprints: [],
    })
    useStudioStore.getState().setToolsHandoff(null)
  })

  it("seeds from studio prompt and shows style look + result", async () => {
    const user = userEvent.setup()
    render(<PromptEnhancerPanel />)
    await waitFor(() =>
      expect(useStudioStore.getState().promptEnhance.input).toBe("studio seed")
    )

    fireEvent.change(screen.getByPlaceholderText(/short subject/i), {
      target: { value: "typed idea" },
    })
    expect(useStudioStore.getState().promptEnhance.input).toBe("typed idea")

    await user.click(screen.getByRole("radio", { name: /Style/i }))
    expect(screen.getByText("Look")).toBeTruthy()
    await user.click(screen.getByRole("radio", { name: /Anime/i }))
    expect(useStudioStore.getState().promptEnhance.styleLook).toBe("anime")
    await user.click(screen.getByRole("radio", { name: /Flux/i }))

    const run = vi.fn(async () => {})
    const cancel = vi.fn(async () => {})
    useStudioStore.setState({
      runPromptEnhanceTool: run,
      cancelPromptEnhanceTool: cancel,
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        busy: true,
        jobId: "pe1",
        status: "Working",
        result: "",
      },
    } as never)
    await waitFor(() =>
      expect(screen.getByRole("button", { name: /Cancel/i })).toBeTruthy()
    )
    await user.click(screen.getByRole("button", { name: /Cancel/i }))
    expect(cancel).toHaveBeenCalled()

    useStudioStore.setState({
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        busy: false,
        result: "enhanced text",
      },
    })
    await waitFor(() =>
      expect(screen.getByDisplayValue("enhanced text")).toBeTruthy()
    )
    fireEvent.change(screen.getByDisplayValue("enhanced text"), {
      target: { value: "tweaked" },
    })
    expect(useStudioStore.getState().promptEnhance.result).toBe("tweaked")
    await user.click(screen.getByRole("button", { name: /^Enhance$/i }))
    expect(run).toHaveBeenCalled()
    await user.click(screen.getByRole("button", { name: /Use in Studio/i }))
  })

  it("seeds handoff prompt, keeps existing input, and disables Use in Studio without result", async () => {
    useStudioStore.getState().setToolsHandoff({ prompt: "  handoff prompt  " })
    useStudioStore.setState({
      prompt: "",
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        input: "",
        target: "flux",
      },
    })
    render(<PromptEnhancerPanel />)
    await waitFor(() =>
      expect(useStudioStore.getState().promptEnhance.input).toBe(
        "handoff prompt"
      )
    )

    useStudioStore.getState().setToolsHandoff(null)
    useStudioStore.setState({
      prompt: "",
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        input: "kept input",
      },
      detail: null,
      selectedId: null,
      blueprints: [],
    })
    render(<PromptEnhancerPanel />)
    await waitFor(() =>
      expect(useStudioStore.getState().promptEnhance.input).toBe("kept input")
    )

    useStudioStore.setState({
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        result: "",
        input: "fallback only",
      },
    })
    expect(
      screen.getAllByRole("button", { name: /Use in Studio/i })[0]
    ).toBeDisabled()
  })

  it("takes a handoff prompt on every visit, not only the first", async () => {
    useStudioStore.setState({
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        input: "already",
        result: "old result",
      },
    })
    useStudioStore.getState().setToolsHandoff({ prompt: "first visit" })
    const first = render(<PromptEnhancerPanel />)
    await waitFor(() =>
      expect(useStudioStore.getState().promptEnhance.input).toBe("first visit")
    )
    expect(useStudioStore.getState().promptEnhance.result).toBe("")
    expect(useStudioStore.getState().toolsHandoff).toBeNull()
    first.unmount()

    useStudioStore.getState().setToolsHandoff({ prompt: "second visit" })
    const second = render(<PromptEnhancerPanel />)
    await waitFor(() =>
      expect(useStudioStore.getState().promptEnhance.input).toBe("second visit")
    )
    second.unmount()

    // An emptied idea box picks up the studio prompt again on a later visit.
    useStudioStore.setState({
      prompt: "studio again",
      promptEnhance: { ...useStudioStore.getState().promptEnhance, input: "" },
    })
    render(<PromptEnhancerPanel />)
    await waitFor(() =>
      expect(useStudioStore.getState().promptEnhance.input).toBe("studio again")
    )
  })

  it("leaves a running enhance alone when a handoff arrives", async () => {
    useStudioStore.setState({
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        busy: true,
        jobId: "pe-run",
        input: "running idea",
      },
    })
    useStudioStore.getState().setToolsHandoff({ prompt: "from handoff" })
    render(<PromptEnhancerPanel />)
    await waitFor(() =>
      expect(useStudioStore.getState().toolsHandoff).toBeNull()
    )
    expect(useStudioStore.getState().promptEnhance.input).toBe("running idea")
    expect(useStudioStore.getState().promptEnhance.busy).toBe(true)
  })

  it("has a Think first switch, off by default, kept on the tool", async () => {
    const user = userEvent.setup()
    render(<PromptEnhancerPanel />)
    const think = await screen.findByRole("switch", { name: "Think first" })
    expect(think).toHaveAttribute("aria-checked", "false")
    expect(think).toHaveAccessibleDescription(
      /Slower; reasons before answering/
    )
    await user.click(think)
    expect(useStudioStore.getState().promptEnhance.thinking).toBe(true)
    // Image to Prompt keeps its own choice.
    expect(useStudioStore.getState().imageToPrompt.thinking).toBe(false)
    await user.click(think)
    expect(useStudioStore.getState().promptEnhance.thinking).toBe(false)
  })

  it("shows how much the model has written while it runs", async () => {
    useStudioStore.setState({
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        input: "a fox",
        busy: true,
        jobId: "pe-progress",
        status: "Thinking before answering…",
        progress: { step: 312, max: 4096 },
      },
    })
    render(<PromptEnhancerPanel />)
    const bar = await screen.findByRole("progressbar", { name: "Text written" })
    expect(bar).toHaveAttribute("aria-valuenow", "312")
    expect(bar).toHaveAttribute("aria-valuemax", "4096")
    expect(screen.getByText("312 of up to 4096")).toBeTruthy()
    expect(screen.getByText("Thinking before answering…")).toBeTruthy()

    // Done: the bar goes.
    useStudioStore.setState({
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        busy: false,
        jobId: null,
        status: null,
        progress: null,
        result: "A red fox in snow.",
      },
    })
    await waitFor(() => expect(screen.queryByRole("progressbar")).toBeNull())
  })

  it("folds the reasoning away, and Copy and Use in Studio take only the result", async () => {
    const user = userEvent.setup()
    useStudioStore.setState({
      prompt: "",
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        input: "a fox",
        result: "A red fox in snow.",
        reasoning: "The user wants a fox; snow adds contrast.",
      },
    })
    render(<PromptEnhancerPanel />)
    const toggle = await screen.findByText("Show reasoning")
    const panel = toggle.closest("details")
    expect(panel).not.toBeNull()
    // Off by default.
    expect(panel?.open).toBe(false)
    await user.click(toggle)
    expect(panel?.open).toBe(true)
    expect(
      screen.getByText("The user wants a fox; snow adds contrast.")
    ).toBeTruthy()

    await user.click(screen.getByRole("button", { name: /^Copy$/i }))
    // userEvent's own clipboard stands in for the real one.
    await waitFor(async () =>
      expect(await navigator.clipboard.readText()).toBe("A red fox in snow.")
    )
    await user.click(screen.getByRole("button", { name: /Use in Studio/i }))
    expect(useStudioStore.getState().prompt).toBe("A red fox in snow.")
  })

  it("has no reasoning panel when the run did not think first", async () => {
    useStudioStore.setState({
      promptEnhance: {
        ...useStudioStore.getState().promptEnhance,
        input: "a fox",
        result: "A red fox in snow.",
        reasoning: null,
      },
    })
    render(<PromptEnhancerPanel />)
    await screen.findByDisplayValue("A red fox in snow.")
    expect(screen.queryByText("Show reasoning")).toBeNull()
  })
})
