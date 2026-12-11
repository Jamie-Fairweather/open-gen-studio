/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { ChatSendRequest, InstallModelPart } from "@/lib/host"

// A host that keeps each thread's model and the last pick, as the real one does.
const host = await vi.hoisted(async () => {
  const { makeChatThread } = await import("@/test/fixtures")
  const state = {
    lastPick: null as string | null,
    threads: new Map<string, string | null>(),
    install: null as InstallModelPart | null,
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
    getChatEditInstall: vi.fn(
      async (_threadId: string | null) => state.install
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
      state.install = null
    },
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    getChatThread: host.getChatThread,
    getChatLastBlueprint: host.getChatLastBlueprint,
    setChatThreadBlueprint: host.setChatThreadBlueprint,
    getChatEditInstall: host.getChatEditInstall,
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

import { useStudioStore } from "@/components/studio/store"
import { expectNoAxeViolations } from "@/test/axe"
import { makeBlueprint } from "@/test/fixtures"
import { Composer } from "./composer"
import { NO_EDIT_MODEL } from "./model-picker"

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
const downloading = makeBlueprint({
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
const catalog = [zImage, klein, qwenImage, downloading, qwenEdit, video, mine]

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

const picker = () => screen.getByRole("combobox", { name: "Model" })

beforeEach(() => {
  vi.clearAllMocks()
  host.reset()
  useStudioStore.setState(initial, true)
  useStudioStore.setState({ chatThinking: true, blueprints: catalog })
})

afterEach(() => {
  useStudioStore.setState(initial, true)
})

describe("chat model picker", () => {
  it("lists only installed image Blueprints that can edit, by name alone", async () => {
    await openThread("t1", "flux2-klein-4b")
    renderComposer()
    expect(picker()).toHaveTextContent("Flux.2 [klein] 4B")
    await userEvent.click(picker())
    const options = await screen.findAllByRole("option")
    // No badges or pills: each option's text is the Blueprint's name.
    expect(options.map((o) => o.textContent)).toEqual([
      "Flux.2 [klein] 4B",
      "Qwen Image Edit 2511",
      "My Flux",
    ])
    await expectNoAxeViolations()
  })

  it("saves a pick to the thread, and the next send runs on it", async () => {
    await openThread("t1", "flux2-klein-4b")
    renderComposer()
    await userEvent.click(picker())
    await userEvent.click(
      await screen.findByRole("option", { name: "Qwen Image Edit 2511" })
    )
    expect(host.setChatThreadBlueprint).toHaveBeenCalledWith(
      "t1",
      "qwen-image-edit-2511"
    )
    await waitFor(() =>
      expect(picker()).toHaveTextContent("Qwen Image Edit 2511")
    )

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

  it("can't be changed while a turn runs", async () => {
    await openThread("t1", "flux2-klein-4b")
    renderComposer(true)
    expect(picker()).toHaveAttribute("data-disabled")
    await userEvent.click(picker())
    expect(screen.queryByRole("option")).toBeNull()
    expect(host.setChatThreadBlueprint).not.toHaveBeenCalled()
  })

  it("a new chat starts with the last model picked", async () => {
    host.state.lastPick = "my-flux2"
    await act(() => useStudioStore.getState().loadChatLastBlueprint())
    // The Image tab's Blueprint can edit too, but the last pick wins.
    useStudioStore.setState({ selectedId: "qwen-image-edit-2511" })
    renderComposer()
    expect(picker()).toHaveTextContent("My Flux")

    // Picking with no chat open sets what the new chat starts with.
    await userEvent.click(picker())
    await userEvent.click(
      await screen.findByRole("option", { name: "Flux.2 [klein] 4B" })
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
    await waitFor(() => expect(picker()).toHaveTextContent("Flux.2 [klein] 4B"))
  })

  it("with no pick yet, a new chat shows the Image tab's when it can edit, else the first that can", async () => {
    useStudioStore.setState({ selectedId: "qwen-image-edit-2511" })
    const { unmount } = renderComposer()
    expect(picker()).toHaveTextContent("Qwen Image Edit 2511")
    unmount()
    useStudioStore.setState({ selectedId: "z-image-turbo" })
    renderComposer()
    expect(picker()).toHaveTextContent("Flux.2 [klein] 4B")
  })

  it("an older chat on a Blueprint that can't edit shows its name until another is picked", async () => {
    await openThread("t1", "z-image-turbo")
    renderComposer()
    expect(picker()).toHaveTextContent("Z-Image Turbo")
    expect(host.setChatThreadBlueprint).not.toHaveBeenCalled()
    await userEvent.click(picker())
    const options = await screen.findAllByRole("option")
    expect(options.map((o) => o.textContent)).not.toContain("Z-Image Turbo")
    await userEvent.click(
      await screen.findByRole("option", { name: "Flux.2 [klein] 4B" })
    )
    await waitFor(() => expect(picker()).toHaveTextContent("Flux.2 [klein] 4B"))
    expect(host.state.threads.get("t1")).toBe("flux2-klein-4b")
  })

  it("with none installed that can edit, says so and offers one to install", async () => {
    host.state.install = {
      kind: "blueprint",
      id: "flux2-klein-4b",
      name: "Flux.2 [klein] 4B",
      sizeBytes: 8_000_000_000,
      purpose: "edit",
    }
    useStudioStore.setState({
      blueprints: [
        zImage,
        qwenImage,
        makeBlueprint({ ...klein, modelsReady: 0 }),
      ],
    })
    await openThread("t1", "z-image-turbo")
    renderComposer()
    expect(screen.queryByRole("combobox", { name: "Model" })).toBeNull()
    expect(screen.getByText(NO_EDIT_MODEL)).toBeInTheDocument()
    const card = await screen.findByRole("group", { name: "Install a model" })
    expect(host.getChatEditInstall).toHaveBeenCalledWith("t1")
    expect(
      within(card).getByRole("button", { name: "Install Flux.2 [klein] 4B" })
    ).toBeEnabled()
    await expectNoAxeViolations()
  })

  it("shows no Install card while one that can edit is installed", async () => {
    host.state.install = {
      kind: "blueprint",
      id: "flux2-dev",
      name: "Flux.2 Dev",
      sizeBytes: null,
      purpose: "edit",
    }
    await openThread("t1", "flux2-klein-4b")
    renderComposer()
    expect(picker()).toBeInTheDocument()
    expect(screen.queryByRole("group", { name: "Install a model" })).toBeNull()
    expect(host.getChatEditInstall).not.toHaveBeenCalled()
  })
})
