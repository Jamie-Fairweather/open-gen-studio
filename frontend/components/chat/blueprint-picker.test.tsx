/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { ChatSendRequest } from "@/lib/host"

// A host that keeps each thread's Blueprint and the last pick, as the real one does.
const host = await vi.hoisted(async () => {
  const { makeChatThread } = await import("@/test/fixtures")
  const state = {
    lastPick: null as string | null,
    threads: new Map<string, string | null>(),
  }
  const view = (id: string) => ({
    thread: makeChatThread({ id }),
    settings: {
      blueprintId: state.threads.get(id) ?? null,
      keepUntouched: true,
    },
    messages: [],
  })
  return {
    state,
    getChatThread: vi.fn(async (id: string) => view(id)),
    getChatLastBlueprint: vi.fn(async () => state.lastPick),
    setChatThreadBlueprint: vi.fn(
      async (threadId: string | null, blueprintId: string) => {
        if (threadId !== null) state.threads.set(threadId, blueprintId)
        state.lastPick = blueprintId
      }
    ),
    sendChatMessage: vi.fn(async (req: ChatSendRequest) => {
      let threadId = req.threadId
      if (threadId === null) {
        // A new thread starts on the last pick (the host's own rule, simplified).
        threadId = "new"
        state.threads.set(
          threadId,
          state.lastPick ?? req.imageBlueprintId ?? null
        )
      }
      return { threadId, userMessageId: "u1", messageId: "m1" }
    }),
    reset: () => {
      state.lastPick = null
      state.threads.clear()
    },
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    getChatThread: host.getChatThread,
    getChatLastBlueprint: host.getChatLastBlueprint,
    setChatThreadBlueprint: host.setChatThreadBlueprint,
    sendChatMessage: host.sendChatMessage,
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

import { BlueprintButton } from "@/components/catalog/blueprint-button"
import { useStudioStore } from "@/components/studio/store"
import { expectNoAxeViolations } from "@/test/axe"
import { makeBlueprint, makeDownloadJob } from "@/test/fixtures"
import { Composer } from "./composer"

const initial = useStudioStore.getState()

const klein = makeBlueprint({
  id: "flux2-klein-4b",
  name: "Flux.2 [klein] 4B",
  arch: "flux2",
})
const qwenEdit = makeBlueprint({
  id: "qwen-image-edit-2511",
  name: "Qwen Image Edit 2511",
  arch: "qwen-image",
  flowType: "edit",
})
const mine = makeBlueprint({
  id: "my-flux2",
  name: "My Flux",
  arch: "flux2",
  source: "mine",
})
const zImage = makeBlueprint({ id: "z-image-turbo", name: "Z-Image Turbo" })
const qwenImage = makeBlueprint({
  id: "qwen-image-2512",
  name: "Qwen Image 2512",
  arch: "qwen-image",
  flowType: "txt2img",
})
const notInstalled = makeBlueprint({
  id: "flux2-dev",
  name: "Flux.2 Dev",
  arch: "flux2",
  modelCount: 3,
  modelsReady: 1,
})
const video = makeBlueprint({
  id: "flux2-video",
  name: "Flux Video",
  arch: "flux2",
  category: "video",
})
const catalog = [zImage, klein, qwenImage, notInstalled, qwenEdit, video, mine]

function renderComposer(running = false) {
  return render(
    <main>
      <Composer
        running={running}
        onSend={(draft) => useStudioStore.getState().submitChatMessage(draft)}
        onStop={() => {}}
      />
    </main>
  )
}

/** Open thread `id`, on `blueprintId` as the host keeps it. */
async function openThread(id: string, blueprintId: string | null) {
  host.state.threads.set(id, blueprintId)
  await act(() => useStudioStore.getState().openChatThread(id))
}

/** The composer's Blueprint button, which shows `name`. */
const button = (name: string | RegExp) => screen.getByRole("button", { name })

/** Open the picker from the button showing `name`; resolves to the dialog. */
async function openPicker(name: string) {
  await userEvent.click(button(name))
  return screen.findByRole("dialog", { name: "Blueprints" })
}

/** The cards' Blueprint names, in the order the dialog shows them. */
function cardNames(dialog: HTMLElement): string[] {
  return within(dialog)
    .getAllByRole("heading", { level: 4 })
    .map((h) => h.textContent ?? "")
}

/** The card for Blueprint `name` in `dialog`. */
function card(dialog: HTMLElement, name: string): HTMLElement {
  const heading = within(dialog).getByRole("heading", { level: 4, name })
  return heading.closest("article")!
}

beforeEach(() => {
  vi.clearAllMocks()
  host.reset()
  useStudioStore.setState(initial, true)
  useStudioStore.setState({ chatThinking: true, blueprints: catalog })
})

afterEach(() => {
  useStudioStore.setState(initial, true)
})

describe("chat Blueprint picker", () => {
  it("shows Studio's Blueprint button, with the chat's Blueprint name", async () => {
    await openThread("t1", "flux2-klein-4b")
    renderComposer()
    const chatButton = button("Flux.2 [klein] 4B")
    // The very button Studio's prompt bar shows.
    const { container } = render(
      <BlueprintButton name="Flux.2 [klein] 4B" onClick={() => {}} />
    )
    expect(chatButton.outerHTML).toBe(container.innerHTML)
    expect(screen.queryByRole("combobox")).toBeNull()
  })

  it("opens Studio's picker listing every Blueprint that can edit, installed or not, and no others", async () => {
    await openThread("t1", "flux2-klein-4b")
    renderComposer()
    const dialog = await openPicker("Flux.2 [klein] 4B")
    // Installed first, then the rest, each by name, as in Studio.
    expect(cardNames(dialog)).toEqual([
      "Flux.2 [klein] 4B",
      "My Flux",
      "Qwen Image Edit 2511",
      "Flux.2 Dev",
    ])
    expect(
      within(card(dialog, "Flux.2 [klein] 4B")).getByRole("button", {
        name: "Selected",
      })
    ).toBeInTheDocument()
    expect(
      within(card(dialog, "Flux.2 Dev")).getByRole("button", {
        name: "Install",
      })
    ).toBeInTheDocument()
    expect(
      within(card(dialog, "My Flux")).getByRole("button", {
        name: "Uninstall",
      })
    ).toBeInTheDocument()
    await expectNoAxeViolations()
  })

  it("Install starts the normal install, and a queued one says so", async () => {
    const install = vi.fn(async (_id: string) => {})
    useStudioStore.setState({ handleInstallBlueprint: install })
    await openThread("t1", "flux2-klein-4b")
    renderComposer()
    const dialog = await openPicker("Flux.2 [klein] 4B")
    await userEvent.click(
      within(card(dialog, "Flux.2 Dev")).getByRole("button", {
        name: "Install",
      })
    )
    expect(install).toHaveBeenCalledWith("flux2-dev")

    act(() =>
      useStudioStore.setState({
        downloadSnapshot: {
          active: null,
          paused: [],
          queued: [
            makeDownloadJob({ spec: { kind: "blueprint", id: "flux2-dev" } }),
          ],
          history: [],
        },
      })
    )
    expect(
      within(card(dialog, "Flux.2 Dev")).getByRole("button", {
        name: "Queued",
      })
    ).toHaveAttribute("aria-disabled", "true")
  })

  it("selecting an installed one saves it to the chat, and the next send runs on it", async () => {
    await openThread("t1", "flux2-klein-4b")
    renderComposer()
    const dialog = await openPicker("Flux.2 [klein] 4B")
    await userEvent.click(
      within(card(dialog, "Qwen Image Edit 2511")).getByRole("button", {
        name: "Select",
      })
    )
    expect(host.setChatThreadBlueprint).toHaveBeenCalledWith(
      "t1",
      "qwen-image-edit-2511"
    )
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Blueprints" })).toBeNull()
    )
    await waitFor(() => expect(button("Qwen Image Edit 2511")).toBeEnabled())

    await userEvent.type(
      screen.getByRole("textbox", { name: "Message" }),
      "a fox{Enter}"
    )
    expect(host.sendChatMessage).toHaveBeenCalledWith({
      threadId: "t1",
      text: "a fox",
      images: [],
    })
    // The thread as the host reads it after the send keeps the pick.
    await waitFor(() =>
      expect(
        useStudioStore.getState().chatThreadView?.settings.blueprintId
      ).toBe("qwen-image-edit-2511")
    )
    expect(host.state.threads.get("t1")).toBe("qwen-image-edit-2511")
  })

  it("selecting one that isn't installed waits for its install, then saves it to the chat", async () => {
    await openThread("t1", "flux2-klein-4b")
    renderComposer()
    const dialog = await openPicker("Flux.2 [klein] 4B")
    await userEvent.click(
      within(card(dialog, "Flux.2 Dev")).getByRole("button", {
        name: "Select",
      })
    )
    // As in Studio: it shows as selected and the picker stays open to install it.
    expect(
      within(card(dialog, "Flux.2 Dev")).getByRole("button", {
        name: "Selected",
      })
    ).toBeInTheDocument()
    expect(screen.getByRole("dialog", { name: "Blueprints" })).toBeVisible()
    expect(host.setChatThreadBlueprint).not.toHaveBeenCalled()

    // Its install finishes: the chat takes it.
    act(() =>
      useStudioStore.setState({
        blueprints: catalog.map((bp) =>
          bp.id === "flux2-dev" ? { ...bp, modelsReady: 3 } : bp
        ),
      })
    )
    await waitFor(() =>
      expect(host.setChatThreadBlueprint).toHaveBeenCalledWith(
        "t1",
        "flux2-dev"
      )
    )
    expect(useStudioStore.getState().chatBlueprintWanted).toBeNull()
    await waitFor(() =>
      expect(
        useStudioStore.getState().chatThreadView?.settings.blueprintId
      ).toBe("flux2-dev")
    )
  })

  it("can't be opened while a turn runs", async () => {
    await openThread("t1", "flux2-klein-4b")
    renderComposer(true)
    expect(button("Flux.2 [klein] 4B")).toBeDisabled()
    await userEvent.click(button("Flux.2 [klein] 4B"))
    expect(screen.queryByRole("dialog")).toBeNull()
    expect(host.setChatThreadBlueprint).not.toHaveBeenCalled()
  })

  it("a new chat shows the last Blueprint picked, and a pick sets what it starts with", async () => {
    host.state.lastPick = "my-flux2"
    await act(() => useStudioStore.getState().loadChatLastBlueprint())
    // The Image tab's Blueprint can edit too, but the last pick wins.
    useStudioStore.setState({ selectedId: "qwen-image-edit-2511" })
    renderComposer()
    const dialog = await openPicker("My Flux")
    await userEvent.click(
      within(card(dialog, "Flux.2 [klein] 4B")).getByRole("button", {
        name: "Select",
      })
    )
    expect(host.setChatThreadBlueprint).toHaveBeenCalledWith(
      null,
      "flux2-klein-4b"
    )
    await userEvent.type(
      screen.getByRole("textbox", { name: "Message" }),
      "a fox{Enter}"
    )
    await waitFor(() =>
      expect(useStudioStore.getState().activeChatThreadId).toBe("new")
    )
    await waitFor(() => expect(button("Flux.2 [klein] 4B")).toBeInTheDocument())
  })

  it("with no pick yet, a new chat shows the Image tab's when it can edit, else the first that can", () => {
    useStudioStore.setState({ selectedId: "qwen-image-edit-2511" })
    const { unmount } = renderComposer()
    expect(button("Qwen Image Edit 2511")).toBeInTheDocument()
    unmount()
    useStudioStore.setState({ selectedId: "z-image-turbo" })
    renderComposer()
    expect(button("Flux.2 [klein] 4B")).toBeInTheDocument()
  })

  it("an older chat on a Blueprint that can't edit shows its name until another is picked", async () => {
    await openThread("t1", "z-image-turbo")
    renderComposer()
    const dialog = await openPicker("Z-Image Turbo")
    expect(host.setChatThreadBlueprint).not.toHaveBeenCalled()
    expect(cardNames(dialog)).not.toContain("Z-Image Turbo")
    await userEvent.click(
      within(card(dialog, "Flux.2 [klein] 4B")).getByRole("button", {
        name: "Select",
      })
    )
    await waitFor(() => expect(button("Flux.2 [klein] 4B")).toBeInTheDocument())
    expect(host.state.threads.get("t1")).toBe("flux2-klein-4b")
  })

  it("with none installed that can edit, the picker still lists every one to install", async () => {
    useStudioStore.setState({
      blueprints: [zImage, qwenImage, { ...klein, modelsReady: 0 }],
    })
    await openThread("t1", "z-image-turbo")
    renderComposer()
    expect(screen.queryByText("No model that can edit")).toBeNull()
    expect(screen.queryByRole("group", { name: "Install a model" })).toBeNull()
    const dialog = await openPicker("Z-Image Turbo")
    expect(cardNames(dialog)).toEqual(["Flux.2 [klein] 4B"])
    expect(
      within(card(dialog, "Flux.2 [klein] 4B")).getByRole("button", {
        name: "Install",
      })
    ).toBeInTheDocument()
  })
})
