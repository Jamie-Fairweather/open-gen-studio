/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { act, fireEvent, render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { ChatThreadView, PromptToolsModels } from "@/lib/host"

/**
 * Chat across a restart: the page as the user sees it and the real store and session
 * writer, against a host that keeps settings and the thinking switch like the database
 * does. "Closing" flushes the writer as the window close does; "launching" starts a fresh
 * store from what was saved, as startup does.
 */
const { router, host } = await vi.hoisted(async () => {
  const {
    makeChatAsset,
    makeChatMessageView,
    makeChatThread,
    makeChatThreadView,
    makeGalleryItem,
    makePromptToolsModels,
  } = await import("@/test/fixtures")
  const t1 = makeChatThread({ id: "t1", title: "Fox" })
  const t2 = makeChatThread({ id: "t2", title: "Cat" })
  const fox = makeChatThreadView(t1, [
    makeChatMessageView({ id: "u1", role: "user", content: "a fox" }),
    makeChatMessageView({ id: "m1", parentId: "u1", content: "Here it is." }, [
      makeChatAsset({ galleryItem: makeGalleryItem({ id: "g-fox" }) }),
    ]),
  ])
  const db = {
    settings: {} as Record<string, string>,
    thinking: true,
    threads: [t1, t2],
  }
  return {
    router: { replace: vi.fn(), push: vi.fn() },
    host: {
      db,
      isTauri: vi.fn(() => true),
      listPromptToolsModels: vi.fn(async (): Promise<PromptToolsModels> =>
        makePromptToolsModels({ installed: ["qwen3.5-4b"] })
      ),
      listChatThreads: vi.fn(async () => db.threads),
      getChatThread: vi.fn(async (id: string): Promise<ChatThreadView> =>
        id === "t1" ? fox : makeChatThreadView(t2)
      ),
      setSetting: vi.fn(async (key: string, value: string) => {
        db.settings[key] = value
      }),
      getChatThinking: vi.fn(async () => db.thinking),
      setChatThinking: vi.fn(async (on: boolean) => {
        db.thinking = on
      }),
      pasteToolImage: vi.fn(
        async (): Promise<string | null> =>
          "C:/lib/prompt-tools/upload_paste.png"
      ),
    },
  }
})

vi.mock("next/navigation", () => ({
  useRouter: () => router,
  useSearchParams: () => ({ get: () => null }),
}))

vi.mock("@/lib/chat/flag", () => ({ chatEnabled: () => true }))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    isTauri: host.isTauri,
    listPromptToolsModels: host.listPromptToolsModels,
    listChatThreads: host.listChatThreads,
    getChatThread: host.getChatThread,
    setSetting: host.setSetting,
    getChatThinking: host.getChatThinking,
    setChatThinking: host.setChatThinking,
    pasteToolImage: host.pasteToolImage,
  })
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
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

import {
  flushPendingChatSessionWrite,
  watchChatSession,
} from "@/components/studio/slices/chat-session-persist"
import { useStudioStore } from "@/components/studio/store"
import { notifyHostError } from "@/lib/host-error"
import { parseChatSession, SETTING_CHAT_SESSION } from "@/lib/chat/session"
import { makeBlueprint, makePromptToolsModels } from "@/test/fixtures"
import ChatPage from "@/app/(studio)/chat/page"

const initial = useStudioStore.getState()
let unwatch = () => {}

/** Start the app: a fresh store with what the last run saved, as startup does. */
async function launch() {
  unwatch()
  useStudioStore.setState(initial, true)
  useStudioStore.setState({
    studioTab: "chat",
    promptToolsModels: makePromptToolsModels({ installed: ["qwen3.5-4b"] }),
    blueprints: [makeBlueprint({ id: "img1" })],
    blueprintsLoaded: true,
  })
  unwatch = watchChatSession(useStudioStore)
  await act(async () => {
    await useStudioStore
      .getState()
      .restoreChatSession(
        parseChatSession(host.db.settings[SETTING_CHAT_SESSION])
      )
  })
  return render(<ChatPage />)
}

/** Close the window: what waits in the debounce is written, as the close flush does. */
async function close(unmount: () => void) {
  await act(async () => {
    await flushPendingChatSessionWrite()
  })
  unmount()
}

const message = () => screen.getByRole("textbox", { name: "Message" })
const composer = () => screen.getByTestId("chat-composer")
const thinking = () => screen.getByRole("switch", { name: "Thinking" })

beforeEach(() => {
  vi.clearAllMocks()
  host.db.settings = {}
  host.db.thinking = true
  host.db.threads = host.db.threads.slice(0, 2)
})

afterEach(() => {
  unwatch()
  useStudioStore.setState(initial, true)
})

describe("Chat across a restart", () => {
  it("reopens the thread with its draft, pictures, Continue from here and Thinking", async () => {
    const first = await launch()
    await userEvent.click(await screen.findByRole("button", { name: /^Fox/ }))
    await screen.findByText("Here it is.")
    await userEvent.type(message(), "make it blue")
    await userEvent.click(
      screen.getByRole("button", { name: "Paste a picture" })
    )
    act(() =>
      useStudioStore.getState().continueChatFrom({ messageId: "m1", idx: 0 })
    )
    await userEvent.click(thinking())
    expect(thinking()).not.toBeChecked()
    await close(first.unmount)

    await launch()
    // The same thread, at once, with the same words and picture.
    expect(
      await within(screen.getByRole("main")).findByRole("heading", {
        name: "Fox",
      })
    ).toBeInTheDocument()
    expect(await screen.findByText("Here it is.")).toBeInTheDocument()
    expect(message()).toHaveValue("make it blue")
    const waiting = within(composer()).getByRole("list", {
      name: "Pictures to send",
    })
    expect(within(waiting).getAllByRole("img")).toHaveLength(1)
    expect(composer()).toHaveTextContent(
      "Your next message continues from this picture."
    )
    expect(
      await screen.findByRole("switch", { name: "Thinking" })
    ).not.toBeChecked()
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("keeps each thread's draft apart, and the one for a new chat", async () => {
    const first = await launch()
    await userEvent.type(message(), "a new idea")
    await userEvent.click(await screen.findByRole("button", { name: /^Fox/ }))
    await screen.findByText("Here it is.")
    expect(message()).toHaveValue("")
    await userEvent.type(message(), "make it blue")
    await userEvent.click(screen.getByRole("button", { name: /^Cat/ }))
    expect(message()).toHaveValue("")
    await userEvent.type(message(), "a cat")
    await close(first.unmount)

    await launch()
    // Cat was open last.
    await screen.findByText("No messages yet.")
    expect(message()).toHaveValue("a cat")
    await userEvent.click(screen.getByRole("button", { name: /^Fox/ }))
    expect(message()).toHaveValue("make it blue")
  })

  it("forgets a draft once it is sent, or its thread is deleted elsewhere", async () => {
    const first = await launch()
    await userEvent.click(await screen.findByRole("button", { name: /^Fox/ }))
    await screen.findByText("Here it is.")
    await userEvent.type(message(), "make it blue{Enter}")
    await userEvent.click(screen.getByRole("button", { name: /^Cat/ }))
    await userEvent.type(message(), "a cat")
    await close(first.unmount)
    expect(
      parseChatSession(host.db.settings[SETTING_CHAT_SESSION])?.drafts
    ).toEqual({ t2: { text: "a cat", pictures: [], continueFrom: null } })

    // Cat is deleted before the next launch: its draft goes quietly, and nothing opens.
    host.db.threads = host.db.threads.filter((t) => t.id !== "t2")
    await launch()
    expect(
      await screen.findByText("Start a new chat, or open one from the list.")
    ).toBeInTheDocument()
    expect(message()).toHaveValue("")
    expect(useStudioStore.getState().chatDrafts).toEqual({})
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("drops a picture that is gone from disk, quietly", async () => {
    host.db.settings[SETTING_CHAT_SESSION] = JSON.stringify({
      v: 1,
      threadId: "t1",
      drafts: {
        t1: {
          text: "these",
          pictures: [
            {
              input: { kind: "file", path: "C:/lib/prompt-tools/upload_a.png" },
              path: "C:/lib/prompt-tools/upload_a.png",
              version: null,
            },
            {
              input: { kind: "file", path: "C:/lib/prompt-tools/upload_b.png" },
              path: "C:/lib/prompt-tools/upload_b.png",
              version: null,
            },
          ],
        },
      },
    })
    await launch()
    await screen.findByText("Here it is.")
    const pictures = within(composer()).getAllByRole("img")
    expect(pictures).toHaveLength(2)
    fireEvent.error(pictures[0]!)
    expect(within(composer()).getAllByRole("img")).toHaveLength(1)
    expect(message()).toHaveValue("these")
    expect(useStudioStore.getState().chatDrafts.t1?.pictures).toEqual([
      {
        input: { kind: "file", path: "C:/lib/prompt-tools/upload_b.png" },
        path: "C:/lib/prompt-tools/upload_b.png",
        version: null,
      },
    ])
  })
})
