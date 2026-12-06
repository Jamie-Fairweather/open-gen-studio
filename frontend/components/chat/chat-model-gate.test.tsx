/** @vitest-environment jsdom */
import { beforeEach, describe, expect, it, vi } from "vitest"
import { act, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { DownloadJobView, PromptToolsModels } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import { makeBlueprint, makePromptToolsModels } from "@/test/fixtures"

const { router, host } = vi.hoisted(() => ({
  router: { push: vi.fn(), replace: vi.fn() },
  host: {
    isTauri: vi.fn(() => true),
    listPromptToolsModels: vi.fn(
      async (): Promise<PromptToolsModels> =>
        ({}) as unknown as PromptToolsModels
    ),
  },
}))

vi.mock("next/navigation", () => ({ useRouter: () => router }))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    isTauri: () => host.isTauri(),
    listPromptToolsModels: () => host.listPromptToolsModels(),
  })
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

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
import { ChatEditNote, ChatModelGate } from "./chat-model-gate"

/** Neither Prompt Tools model installed; the 4B is recommended. */
const noModel = () => makePromptToolsModels()
/** The 4B installed and active. */
const withModel = () => makePromptToolsModels({ installed: ["qwen3.5-4b"] })

/** An installed image Blueprint that can't edit (Z-Image). */
const zImage = makeBlueprint({ id: "zi", name: "Z-Image", arch: "z-image" })
/** An installed image Blueprint that edits (FLUX.2 klein). */
const klein = makeBlueprint({ id: "klein", name: "klein", arch: "flux2" })

const beginPromptToolsInstall = vi.fn(async (_model: string) => {})
const initial = useStudioStore.getState()

function job(partial: Partial<DownloadJobView> = {}): DownloadJobView {
  return {
    id: "d1",
    spec: { kind: "prompt-tools", provider: "qwen3.5-4b" },
    title: "Qwen3.5 4B weights",
    kind: "prompt-tools",
    status: "queued",
    error: null,
    createdAt: 0,
    updatedAt: 1,
    steps: [],
    activeLabel: null,
    downloaded: 0,
    total: 100,
    providers: [],
    ...partial,
  }
}

/** Set what's installed: the Prompt Tools models (store and host agree) and the Blueprints. */
function installed(models: PromptToolsModels, blueprints = [zImage]) {
  host.listPromptToolsModels.mockResolvedValue(models)
  useStudioStore.setState({
    promptToolsModels: models,
    blueprints,
    blueprintsLoaded: true,
    blueprintsError: null,
  })
}

function renderGate() {
  return render(
    <ChatModelGate>
      <ChatEditNote />
      <p>Chat UI</p>
    </ChatModelGate>
  )
}

describe("ChatModelGate", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    host.isTauri.mockReturnValue(true)
    useStudioStore.setState(initial, true)
    useStudioStore.setState({
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
      beginPromptToolsInstall: (
        ...a: Parameters<typeof beginPromptToolsInstall>
      ) => beginPromptToolsInstall(...a),
    } as never)
  })

  it("without a Prompt Tools model, installs the recommended one in one click and offers Image mode", async () => {
    const user = userEvent.setup()
    installed(noModel())
    renderGate()

    expect(
      screen.getByRole("heading", { name: "Install the chat model" })
    ).toBeInTheDocument()
    expect(screen.queryByText("Chat UI")).not.toBeInTheDocument()
    expect(
      screen.getByText("Image mode works right away, no chat model needed.")
    ).toBeInTheDocument()
    await expectNoAxeViolations()

    await user.click(screen.getByRole("button", { name: "Install Qwen3.5 4B" }))
    expect(beginPromptToolsInstall).toHaveBeenCalledWith("qwen3.5-4b")

    await user.click(screen.getByRole("button", { name: /Go to Image mode/ }))
    expect(router.push).toHaveBeenCalledWith("/image")
  })

  it("shows the download in place of Install once it is queued", () => {
    installed(noModel())
    renderGate()
    act(() =>
      useStudioStore.setState({
        downloadSnapshot: {
          active: null,
          paused: [],
          queued: [job()],
          history: [],
        },
      })
    )
    expect(screen.getByText("Qwen3.5 4B weights")).toBeInTheDocument()
    expect(screen.getByText("Queued")).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Install Qwen3.5 4B" })
    ).not.toBeInTheDocument()
  })

  it("opens Chat once the model and an image Blueprint are installed", async () => {
    installed(withModel(), [klein])
    renderGate()
    expect(screen.getByText("Chat UI")).toBeInTheDocument()
    expect(screen.queryByRole("note")).not.toBeInTheDocument()
    // The quiet re-check on mount keeps it open.
    await act(async () => {})
    expect(screen.getByText("Chat UI")).toBeInTheDocument()
  })

  it("without an installed image Blueprint, says so and opens the Blueprint picker", async () => {
    const user = userEvent.setup()
    // A Blueprint whose models aren't downloaded doesn't count, nor does a video one.
    installed(withModel(), [
      makeBlueprint({ id: "half", modelCount: 2, modelsReady: 1 }),
      makeBlueprint({ id: "vid", category: "video" }),
    ])
    renderGate()

    expect(
      screen.getByRole("heading", { name: "Install an image Blueprint" })
    ).toBeInTheDocument()
    expect(screen.queryByText("Chat UI")).not.toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Install the chat model" })
    ).not.toBeInTheDocument()
    await expectNoAxeViolations()

    await user.click(screen.getByRole("button", { name: "Choose a Blueprint" }))
    expect(useStudioStore.getState().pickerOpen).toBe(true)
  })

  it("with nothing installed, lists both and doesn't promise Image mode", () => {
    installed(noModel(), [])
    renderGate()
    expect(
      screen.getByRole("heading", { name: "Install the chat model" })
    ).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Install an image Blueprint" })
    ).toBeInTheDocument()
    expect(screen.queryByText(/Image mode works right away/)).toBeNull()
  })

  it("without an Edit-capable Blueprint, Chat still opens with a soft note", async () => {
    installed(withModel(), [zImage])
    renderGate()
    expect(screen.getByText("Chat UI")).toBeInTheDocument()
    expect(screen.getByRole("note")).toHaveTextContent(
      /none of your Blueprints can edit one/
    )
    expect(screen.getByRole("note")).toHaveTextContent(/Qwen Image Blueprint/)
    await expectNoAxeViolations()
  })

  it("waits for the Blueprint catalog before judging, and offers a retry when it failed", async () => {
    const user = userEvent.setup()
    installed(withModel(), [])
    useStudioStore.setState({ blueprintsLoaded: false })
    const { unmount } = renderGate()
    expect(screen.getByText(/Checking what Chat needs/)).toBeInTheDocument()
    unmount()

    const refreshBlueprints = vi.fn(async () => {})
    useStudioStore.setState({ blueprintsError: "boom", refreshBlueprints })
    renderGate()
    await user.click(screen.getByRole("button", { name: "Try again" }))
    expect(refreshBlueprints).toHaveBeenCalled()
  })

  it("says Chat needs the desktop app outside it", async () => {
    host.isTauri.mockReturnValue(false)
    useStudioStore.setState({ blueprints: [zImage], blueprintsLoaded: true })
    renderGate()
    expect(
      await screen.findByText("Chat requires the desktop app.")
    ).toBeInTheDocument()
  })
})
