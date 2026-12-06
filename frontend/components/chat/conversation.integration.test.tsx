/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type {
  ChatMessageUpdated,
  ChatMessageView,
  ChatSendRequest,
  ChatThreadView,
  JobProgress,
  JobQueueItem,
  JobQueueSnapshot,
  JobUpdated,
  PromptToolsModels,
} from "@/lib/host"

/**
 * A whole chat turn against a mocked host: the page as the user sees it, the real store
 * and the real event listeners, with a host that keeps one thread and lets the test play
 * the GPU worker by firing the events a real turn sends.
 */
const { router, host, cbs } = await vi.hoisted(async () => {
  const { makeChatThread, makeChatThreadView, makePromptToolsModels } =
    await import("@/test/fixtures")
  const thread = makeChatThread({ id: "t1", title: "Fox" })
  const state = { messages: [] as ChatMessageView[] }
  return {
    router: { replace: vi.fn(), push: vi.fn() },
    cbs: {
      progress: null as ((p: JobProgress) => void) | null,
      updated: null as ((job: JobUpdated) => void) | null,
      queue: null as ((snap: JobQueueSnapshot) => void) | null,
      message: null as ((update: ChatMessageUpdated) => void) | null,
    },
    host: {
      state,
      thread,
      isTauri: vi.fn(() => true),
      listPromptToolsModels: vi.fn(async (): Promise<PromptToolsModels> =>
        makePromptToolsModels({ installed: ["qwen3.5-4b"] })
      ),
      listChatThreads: vi.fn(async () => [thread]),
      getChatThread: vi.fn(async (_id: string): Promise<ChatThreadView> =>
        makeChatThreadView(thread, state.messages)
      ),
      sendChatMessage: vi.fn(async (_req: ChatSendRequest) => ({
        threadId: "t1",
        userMessageId: "u1",
        messageId: "m1",
      })),
      stopChatTurn: vi.fn(async (_threadId: string) => {}),
      getChatThinking: vi.fn(async () => true),
    },
  }
})

vi.mock("next/navigation", () => ({
  useRouter: () => router,
  useSearchParams: () => ({
    get: (k: string) => (k === "thread" ? "t1" : null),
  }),
}))

vi.mock("@/lib/chat/flag", () => ({ chatEnabled: () => true }))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    isTauri: host.isTauri,
    listPromptToolsModels: host.listPromptToolsModels,
    listChatThreads: host.listChatThreads,
    getChatThread: host.getChatThread,
    sendChatMessage: host.sendChatMessage,
    stopChatTurn: host.stopChatTurn,
    getChatThinking: host.getChatThinking,
    onJobProgress: vi.fn(async (fn: (p: JobProgress) => void) => {
      cbs.progress = fn
      return () => {}
    }),
    onJobsUpdated: vi.fn(async (fn: (job: JobUpdated) => void) => {
      cbs.updated = fn
      return () => {}
    }),
    onJobQueue: vi.fn(async (fn: (snap: JobQueueSnapshot) => void) => {
      cbs.queue = fn
      return () => {}
    }),
    onChatMessageUpdated: vi.fn(
      async (fn: (update: ChatMessageUpdated) => void) => {
        cbs.message = fn
        return () => {}
      }
    ),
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

import { registerChatListeners } from "@/components/studio/bootstrap/host-listeners-chat"
import { registerJobListeners } from "@/components/studio/bootstrap/host-listeners-jobs"
import { useStudioStore } from "@/components/studio/store"
import { createListenerScope } from "@/lib/host/listener-scope"
import { expectNoAxeViolations } from "@/test/axe"
import {
  makeBlueprint,
  makeChatAsset,
  makeChatMessageView,
  makeGalleryItem,
  makeJob,
  makePromptToolsModels,
} from "@/test/fixtures"
import ChatPage from "@/app/(studio)/chat/page"

const CHAT = { threadId: "t1", messageId: "m1" }
const initial = useStudioStore.getState()

/** A `jobs://queue` item. */
function item(partial: Partial<JobQueueItem>): JobQueueItem {
  return {
    jobId: "j",
    kind: "generate",
    label: "Img",
    status: "queued",
    stopping: null,
    prompt: null,
    meta: null,
    batch: null,
    chat: null,
    ...partial,
  }
}

let seq = 0
/** The host sends a `jobs://queue` snapshot. */
const queue = (...items: JobQueueItem[]) =>
  act(() => cbs.queue!({ seq: ++seq, items }))
/** The host sends a `jobs://progress` event for a job of the turn. */
const progress = (p: Partial<JobProgress> & Pick<JobProgress, "jobId">) =>
  act(() =>
    cbs.progress!({
      kind: "chat",
      stage: "run",
      message: "",
      chat: CHAT,
      ...p,
    })
  )
/** The host sends a `jobs://updated` event for a job of the turn. */
const updated = (
  id: string,
  kind: JobUpdated["kind"],
  status: JobUpdated["status"]
) => act(() => cbs.updated!({ ...makeJob({ id, kind, status }), chat: CHAT }))

/** The turn writes reply `m1` (as the host stores it), then says so. */
async function writeReply(reply: ChatMessageView) {
  host.state.messages = [host.state.messages[0]!, reply]
  await act(async () =>
    cbs.message!({ threadId: "t1", message: reply.message })
  )
}

const status = () =>
  within(screen.getByRole("article", { name: "Reply" })).getByRole("status")

beforeEach(() => {
  vi.clearAllMocks()
  useStudioStore.setState(initial, true)
  useStudioStore.setState({
    studioTab: "chat",
    promptToolsModels: makePromptToolsModels({ installed: ["qwen3.5-4b"] }),
    blueprints: [makeBlueprint({ id: "img1" })],
    blueprintsLoaded: true,
  })
  host.state.messages = []
  const scope = createListenerScope()
  registerJobListeners(scope, () => useStudioStore.getState())
  registerChatListeners(scope, () => useStudioStore.getState())
})

afterEach(() => {
  useStudioStore.setState(initial, true)
})

describe("conversation", () => {
  it("runs a whole turn against the mocked host", async () => {
    render(<ChatPage />)
    const main = screen.getByRole("main")
    await within(main).findByRole("heading", { name: "Fox" })
    expect(within(main).getByText("No messages yet.")).toBeInTheDocument()
    await waitFor(() => {
      expect(
        cbs.progress && cbs.updated && cbs.queue && cbs.message
      ).toBeTruthy()
    })

    // Send. The host writes the message and an empty reply, and the turn starts.
    host.sendChatMessage.mockImplementationOnce(async (req) => {
      host.state.messages = [
        makeChatMessageView({
          id: "u1",
          role: "user",
          status: "done",
          content: req.text,
        }),
        makeChatMessageView({ id: "m1", parentId: "u1", status: "pending" }),
      ]
      return { threadId: "t1", userMessageId: "u1", messageId: "m1" }
    })
    await userEvent.type(
      screen.getByRole("textbox", { name: "Message" }),
      "make a fox in the snow{Enter}"
    )
    expect(host.sendChatMessage).toHaveBeenCalledWith({
      threadId: "t1",
      text: "make a fox in the snow",
      images: [],
    })
    expect(
      await screen.findByText("make a fox in the snow")
    ).toBeInTheDocument()
    expect(status()).toHaveTextContent("Getting ready…")
    // While the turn runs, Stop takes Send's place.
    expect(
      screen.queryByRole("button", { name: "Send" })
    ).not.toBeInTheDocument()

    // The chat model call waits behind an Image job holding the GPU.
    await updated("c1", "chat", "queued")
    await queue(
      item({ jobId: "img", status: "running" }),
      item({ jobId: "c1", kind: "chat", label: "Chat", chat: CHAT })
    )
    expect(status()).toHaveTextContent("Waiting for 1 job ahead…")

    // Its turn comes: the model loads, reads, then thinks.
    await queue(
      item({ jobId: "c1", kind: "chat", status: "running", chat: CHAT })
    )
    await updated("c1", "chat", "running")
    await progress({ jobId: "c1", stage: "start", message: "Loading models…" })
    expect(status()).toHaveTextContent("Loading models…")
    await progress({
      jobId: "c1",
      stage: "run",
      message: "Reading the conversation…",
    })
    expect(status()).toHaveTextContent("Reading the conversation…")
    await progress({
      jobId: "c1",
      stage: "step",
      message: "Thinking…",
      step: 12,
      max: 4096,
    })
    expect(status()).toHaveTextContent("Thinking… 12 tokens")

    // Stop during the turn calls chat_stop for the open thread.
    await userEvent.click(screen.getByRole("button", { name: "Stop" }))
    expect(host.stopChatTurn).toHaveBeenCalledWith("t1")

    // The model answered with a generate: its words show, and the picture is made.
    await updated("c1", "chat", "completed")
    await writeReply(
      makeChatMessageView({
        id: "m1",
        parentId: "u1",
        status: "running",
        content: "Making a fox in the snow.",
      })
    )
    expect(
      await screen.findByText("Making a fox in the snow.")
    ).toBeInTheDocument()
    await updated("g1", "generate", "running")
    await progress({
      jobId: "g1",
      kind: "generate",
      stage: "step",
      message: "Running",
      step: 3,
      max: 8,
    })
    expect(status()).toHaveTextContent("Making… step 3 of 8")
    expect(
      screen.getByRole("progressbar", { name: "Making the picture" })
    ).toHaveAttribute("aria-valuenow", "3")
    await progress({
      jobId: "g1",
      kind: "generate",
      stage: "preview",
      message: "Running",
      previewPath: "C:/tmp/preview.png",
    })
    expect(screen.getByRole("img", { name: "Live preview" })).toHaveAttribute(
      "src",
      "asset://C:/tmp/preview.png"
    )

    // Done: the picture appears large, the status line goes, and Send comes back.
    await updated("g1", "generate", "completed")
    await writeReply(
      makeChatMessageView(
        {
          id: "m1",
          parentId: "u1",
          status: "done",
          content: "Making a fox in the snow.",
        },
        [makeChatAsset({ galleryItem: makeGalleryItem({ id: "fox" }) })]
      )
    )
    expect(
      await screen.findByRole("img", { name: "Made in this chat" })
    ).toHaveAttribute("src", "asset://C:/gallery/g1.png")
    expect(
      screen.queryByRole("img", { name: "Live preview" })
    ).not.toBeInTheDocument()
    expect(
      within(screen.getByRole("article", { name: "Reply" })).queryByRole(
        "status"
      )
    ).not.toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Send" })).toBeInTheDocument()
    expect(useStudioStore.getState().chatJobs).toEqual({})

    await expectNoAxeViolations()
  })
})
