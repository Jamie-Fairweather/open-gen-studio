/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { ChatThread, ChatThreadView, PromptToolsModels } from "@/lib/host"

const { router, query, flag, host } = await vi.hoisted(async () => {
  const { makeChatThread, makeChatThreadView, makePromptToolsModels } =
    await import("@/test/fixtures")
  const threads = [
    makeChatThread({ id: "t1", title: "Fox in a raincoat" }),
    makeChatThread({ id: "t2", title: "" }),
  ]
  return {
    router: { replace: vi.fn(), push: vi.fn() },
    query: { thread: null as string | null },
    flag: { on: true },
    host: {
      isTauri: vi.fn(() => true),
      // The chat model is installed unless a test says otherwise.
      listPromptToolsModels: vi.fn(async (): Promise<PromptToolsModels> =>
        makePromptToolsModels({ installed: ["qwen3.5-4b"] })
      ),
      listChatThreads: vi.fn(async (): Promise<ChatThread[]> => threads),
      getChatThread: vi.fn(async (id: string): Promise<ChatThreadView> =>
        makeChatThreadView(
          threads.find((t) => t.id === id) ?? makeChatThread({ id })
        )
      ),
      createChatThread: vi.fn(async (_blueprintId: string | null) =>
        makeChatThread({ id: "t3", title: "" })
      ),
      deleteChatThread: vi.fn(async (_id: string) => {}),
    },
  }
})

vi.mock("next/navigation", () => ({
  useRouter: () => router,
  useSearchParams: () => ({
    get: (k: string) => (k === "thread" ? query.thread : null),
  }),
}))

vi.mock("@/lib/chat/flag", () => ({ chatEnabled: () => flag.on }))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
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

// The full-screen gallery's ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

import { useStudioStore } from "@/components/studio/store"
import { expectNoAxeViolations } from "@/test/axe"
import {
  makeBlueprint,
  makeChatThread,
  makeChatThreadView,
  makePromptToolsModels,
} from "@/test/fixtures"
import ChatPage from "./(studio)/chat/page"

const initial = useStudioStore.getState()

describe("chat page", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    host.listPromptToolsModels.mockResolvedValue(
      makePromptToolsModels({ installed: ["qwen3.5-4b"] })
    )
    useStudioStore.setState(initial, true)
    // Chat can run: the chat model and an image Blueprint are installed.
    useStudioStore.setState({
      studioTab: "chat",
      promptToolsModels: makePromptToolsModels({ installed: ["qwen3.5-4b"] }),
      blueprints: [makeBlueprint({ id: "img1" })],
      blueprintsLoaded: true,
    })
    query.thread = null
    flag.on = true
  })

  afterEach(() => {
    useStudioStore.setState(initial, true)
  })

  it("chat page renders thread from store", async () => {
    query.thread = "t1"
    render(<ChatPage />)
    // `/chat?thread=t1` opens that thread, then the query is dropped like Creator's `?edit=`.
    await waitFor(() => expect(host.getChatThread).toHaveBeenCalledWith("t1"))
    expect(router.replace).toHaveBeenCalledWith("/chat")
    expect(useStudioStore.getState().activeChatThreadId).toBe("t1")
    const main = screen.getByRole("main")
    expect(
      await within(main).findByRole("heading", { name: "Fox in a raincoat" })
    ).toBeInTheDocument()
    // The rail lists every thread and marks the open one.
    const rail = screen.getByRole("complementary", { name: "Chats" })
    expect(
      within(rail).getByRole("button", { name: "Fox in a raincoat" })
    ).toHaveAttribute("aria-current", "page")
    expect(
      within(rail).getByRole("button", { name: "Untitled chat" })
    ).not.toHaveAttribute("aria-current")
    // No Gallery rail: just the chat list and the conversation.
    expect(screen.queryByText(/^Image Gallery/)).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Open gallery" })
    ).not.toBeInTheDocument()
  })

  it("opens the full-screen gallery from the Gallery button under the chat list", async () => {
    useStudioStore.setState({ galleryOpen: true })
    render(<ChatPage />)
    const rail = screen.getByRole("complementary", { name: "Chats" })
    await within(rail).findByRole("button", { name: "Fox in a raincoat" })
    // Even with the rail open on Image, Chat has none and leaves the page its full width.
    expect(screen.queryByText(/^Image Gallery/)).not.toBeInTheDocument()

    await userEvent.click(within(rail).getByRole("button", { name: "Gallery" }))
    const gallery = await screen.findByRole("dialog", {
      name: /^Image Gallery/,
    })
    expect(gallery).toHaveAttribute("data-slot", "fullscreen-gallery")
    await userEvent.click(
      within(gallery).getByRole("button", {
        name: "Close full-screen gallery",
      })
    )
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument()
    )

    // Ctrl+Shift+G opens it in Chat too.
    await userEvent.keyboard("{Control>}{Shift>}g{/Shift}{/Control}")
    expect(
      await screen.findByRole("dialog", { name: /^Image Gallery/ })
    ).toBeInTheDocument()
  })

  it("says the chat is opening, not 'start a new chat', while an unlisted thread loads", async () => {
    // A thread the list doesn't show yet, whose read is still on its way.
    let open: (view: ChatThreadView) => void = () => {}
    host.getChatThread.mockImplementationOnce(
      () => new Promise<ChatThreadView>((resolve) => (open = resolve))
    )
    query.thread = "t9"
    render(<ChatPage />)
    await waitFor(() => expect(host.getChatThread).toHaveBeenCalledWith("t9"))
    expect(screen.getByText("Opening the chat…")).toBeInTheDocument()
    expect(
      screen.queryByText("Start a new chat, or open one from the list.")
    ).not.toBeInTheDocument()
    open(makeChatThreadView(makeChatThread({ id: "t9", title: "New fox" })))
    expect(
      await within(screen.getByRole("main")).findByText("No messages yet.")
    ).toBeInTheDocument()
  })

  it("lands on Image while Chat is off", () => {
    flag.on = false
    query.thread = "t1"
    const { container } = render(<ChatPage />)
    expect(router.replace).toHaveBeenCalledWith("/image")
    expect(host.getChatThread).not.toHaveBeenCalled()
    expect(container).toBeEmptyDOMElement()
  })

  it("starts a thread with the Image tab's active Blueprint and opens it", async () => {
    useStudioStore.setState({
      blueprints: [makeBlueprint({ id: "img1" })],
      selectedId: "img1",
    })
    render(<ChatPage />)
    await screen.findByRole("button", { name: "Fox in a raincoat" })
    await userEvent.click(screen.getByRole("button", { name: "New chat" }))
    expect(host.createChatThread).toHaveBeenCalledWith("img1")
    await waitFor(() =>
      expect(useStudioStore.getState().activeChatThreadId).toBe("t3")
    )
  })

  it("opens a thread from the list", async () => {
    render(<ChatPage />)
    expect(
      screen.getByText("Start a new chat, or open one from the list.")
    ).toBeInTheDocument()
    await userEvent.click(
      await screen.findByRole("button", { name: "Fox in a raincoat" })
    )
    expect(
      await within(screen.getByRole("main")).findByRole("heading", {
        name: "Fox in a raincoat",
      })
    ).toBeInTheDocument()
  })

  it("deletes a thread only after a confirm that says it can't be undone", async () => {
    render(<ChatPage />)
    await userEvent.click(
      await screen.findByRole("button", { name: "Delete Fox in a raincoat" })
    )
    const dialog = await screen.findByRole("alertdialog")
    expect(dialog).toHaveTextContent("It can't be undone.")
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" })
    )
    expect(host.deleteChatThread).not.toHaveBeenCalled()

    await userEvent.click(
      screen.getByRole("button", { name: "Delete Fox in a raincoat" })
    )
    await userEvent.click(
      within(await screen.findByRole("alertdialog")).getByRole("button", {
        name: "Delete",
      })
    )
    expect(host.deleteChatThread).toHaveBeenCalledWith("t1")
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: "Fox in a raincoat" })
      ).not.toBeInTheDocument()
    )
  })

  it("shows the model gate instead of the thread rail while Chat can't run yet", async () => {
    const none = makePromptToolsModels()
    host.listPromptToolsModels.mockResolvedValue(none)
    useStudioStore.setState({ promptToolsModels: none })
    render(<ChatPage />)
    expect(
      screen.getByRole("heading", { name: "Install the chat model" })
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("complementary", { name: "Chats" })
    ).not.toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: /Go to Image mode/ })
    )
    expect(router.push).toHaveBeenCalledWith("/image")
  })

  it("has no axe violations with Chat forced on", async () => {
    query.thread = "t1"
    render(<ChatPage />)
    await within(screen.getByRole("main")).findByRole("heading", {
      name: "Fox in a raincoat",
    })
    await expectNoAxeViolations()
  })
})
