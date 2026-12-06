import { beforeEach, describe, expect, it, vi } from "vitest"
import type { ChatThread, ChatThreadView, JobProgress } from "@/lib/host"

const host = await vi.hoisted(async () => {
  const { makeChatThread, makeChatThreadView } = await import("@/test/fixtures")
  return {
    createChatThread: vi.fn(async (_blueprintId: string | null) =>
      makeChatThread({ id: "new" })
    ),
    listChatThreads: vi.fn(async (): Promise<ChatThread[]> => [
      makeChatThread({ id: "t1", title: "Fox" }),
      makeChatThread({ id: "t2", title: "Cat" }),
    ]),
    getChatThread: vi.fn(async (id: string): Promise<ChatThreadView> =>
      makeChatThreadView(makeChatThread({ id, title: `Thread ${id}` }))
    ),
    switchChatBranch: vi.fn(
      async (threadId: string, messageId: string): Promise<ChatThreadView> =>
        makeChatThreadView(
          makeChatThread({ id: threadId, headMessageId: messageId })
        )
    ),
    deleteChatThread: vi.fn(async (_id: string) => {}),
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

import { notifyHostError } from "@/lib/host-error"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeBlueprint, makeChatThread, makeJob } from "@/test/fixtures"

/** A promise and the functions that settle it, to hold a host answer back. */
function deferred<T>() {
  let resolve!: (v: T) => void
  let reject!: (e: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

beforeEach(() => {
  vi.clearAllMocks()
})

describe("chat slice: threads", () => {
  it("loads the thread list", async () => {
    const store = createTestStudioStore()
    expect(store.getState().chatThreadsLoaded).toBe(false)
    await store.getState().loadChatThreads()
    const s = store.getState()
    expect(s.chatThreadsLoaded).toBe(true)
    expect(s.chatThreads.map((t) => t.id)).toEqual(["t1", "t2"])
  })

  it("shows a failed list load once, and keeps the list unloaded", async () => {
    host.listChatThreads.mockRejectedValueOnce(new Error("db locked"))
    const store = createTestStudioStore()
    await store.getState().loadChatThreads()
    expect(store.getState().chatThreadsLoaded).toBe(false)
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't load your chats",
      { id: "chat-threads" }
    )
  })

  it("opens a thread and reads its branch on screen", async () => {
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    const s = store.getState()
    expect(s.activeChatThreadId).toBe("t1")
    expect(s.chatThreadView?.thread.title).toBe("Thread t1")
    await store.getState().openChatThread(null)
    expect(store.getState().activeChatThreadId).toBeNull()
    expect(store.getState().chatThreadView).toBeNull()
  })

  it("keeps the newest open when an older read lands late", async () => {
    const slow = deferred<ChatThreadView>()
    host.getChatThread.mockImplementationOnce(() => slow.promise)
    const store = createTestStudioStore()
    const first = store.getState().openChatThread("t1")
    await store.getState().openChatThread("t2")
    slow.resolve({
      thread: makeChatThread({ id: "t1" }),
      settings: { blueprintId: null, keepUntouched: true },
      messages: [],
    })
    await first
    expect(store.getState().activeChatThreadId).toBe("t2")
    expect(store.getState().chatThreadView?.thread.id).toBe("t2")
  })

  it("closes a thread that can't be read, and says so", async () => {
    host.getChatThread.mockRejectedValueOnce(new Error("no such thread"))
    const store = createTestStudioStore()
    await store.getState().openChatThread("gone")
    expect(store.getState().activeChatThreadId).toBeNull()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't open the chat"
    )
  })

  it("starts a thread with the Image tab's active Blueprint and opens it", async () => {
    const store = createTestStudioStore()
    store.setState({
      // Chat is open, but the Blueprint comes from the Image tab's list.
      studioTab: "chat",
      blueprints: [
        makeBlueprint({ id: "vid", category: "video" }),
        makeBlueprint({ id: "img1", category: "image" }),
        makeBlueprint({ id: "img2", category: "image" }),
      ],
      selectedId: "img2",
      chatThreads: [makeChatThread({ id: "t1" })],
    })
    const thread = await store.getState().startChatThread()
    expect(host.createChatThread).toHaveBeenCalledWith("img2")
    expect(thread?.id).toBe("new")
    const s = store.getState()
    expect(s.chatThreads.map((t) => t.id)).toEqual(["new", "t1"])
    expect(s.activeChatThreadId).toBe("new")
    expect(s.chatThreadView?.thread.id).toBe("new")
  })

  it("starts a thread with no Blueprint when the Image tab has none", async () => {
    const store = createTestStudioStore()
    await store.getState().startChatThread()
    expect(host.createChatThread).toHaveBeenCalledWith(null)
  })

  it("shows a refused new thread, leaving the list alone", async () => {
    host.createChatThread.mockRejectedValueOnce(new Error("disk full"))
    const store = createTestStudioStore()
    expect(await store.getState().startChatThread()).toBeNull()
    expect(store.getState().chatThreads).toEqual([])
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't start a new chat"
    )
  })

  it("deletes a thread, closing it when it was open", async () => {
    const store = createTestStudioStore()
    await store.getState().loadChatThreads()
    await store.getState().openChatThread("t1")
    await store.getState().removeChatThread("t1")
    expect(host.deleteChatThread).toHaveBeenCalledWith("t1")
    const s = store.getState()
    expect(s.chatThreads.map((t) => t.id)).toEqual(["t2"])
    expect(s.activeChatThreadId).toBeNull()
    expect(s.chatThreadView).toBeNull()
  })

  it("keeps a thread the host failed to delete", async () => {
    host.deleteChatThread.mockRejectedValueOnce(new Error("locked"))
    const store = createTestStudioStore()
    await store.getState().loadChatThreads()
    await store.getState().removeChatThread("t1")
    expect(store.getState().chatThreads).toHaveLength(2)
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't delete the chat"
    )
  })

  it("switches the open thread's branch", async () => {
    const store = createTestStudioStore()
    await store.getState().showChatBranch("m1")
    // No thread open: nothing to switch.
    expect(host.switchChatBranch).not.toHaveBeenCalled()
    await store.getState().openChatThread("t1")
    await store.getState().showChatBranch("m2")
    expect(host.switchChatBranch).toHaveBeenCalledWith("t1", "m2")
    expect(store.getState().chatThreadView?.thread.headMessageId).toBe("m2")
  })
})

describe("chat slice: chat://thread-updated", () => {
  it("refreshes a loaded list and the open thread", async () => {
    const store = createTestStudioStore()
    await store.getState().loadChatThreads()
    await store.getState().openChatThread("t1")
    vi.clearAllMocks()
    store.getState().handleChatThreadUpdated({ threadId: "t1", deleted: false })
    await vi.waitFor(() => {
      expect(host.listChatThreads).toHaveBeenCalledTimes(1)
      expect(host.getChatThread).toHaveBeenCalledWith("t1")
    })
  })

  it("leaves an unloaded list and other threads alone", async () => {
    const store = createTestStudioStore()
    store.getState().handleChatThreadUpdated({ threadId: "t1", deleted: false })
    await Promise.resolve()
    expect(host.listChatThreads).not.toHaveBeenCalled()
    expect(host.getChatThread).not.toHaveBeenCalled()
  })

  it("drops a deleted thread, closing it when it was open", async () => {
    const store = createTestStudioStore()
    await store.getState().loadChatThreads()
    await store.getState().openChatThread("t2")
    store.getState().handleChatThreadUpdated({ threadId: "t2", deleted: true })
    const s = store.getState()
    expect(s.chatThreads.map((t) => t.id)).toEqual(["t1"])
    expect(s.activeChatThreadId).toBeNull()
    expect(s.chatThreadView).toBeNull()
  })
})

describe("chat slice: job events", () => {
  const CHAT = { threadId: "t1", messageId: "m1" }
  const progress = (p: Partial<JobProgress>): JobProgress => ({
    jobId: "j1",
    kind: "generate",
    stage: "run",
    message: "Making…",
    chat: CHAT,
    ...p,
  })

  it("keeps each running chat job's latest step and preview", () => {
    const store = createTestStudioStore()
    const { handleChatJobProgress } = store.getState()
    handleChatJobProgress(progress({ stage: "start", message: "Starting" }))
    handleChatJobProgress(progress({ stage: "step", step: 3, max: 8 }))
    handleChatJobProgress(
      progress({ stage: "preview", previewPath: "C:/tmp/p.png" })
    )
    expect(store.getState().chatJobs.j1).toEqual({
      jobId: "j1",
      kind: "generate",
      chat: CHAT,
      status: "running",
      stage: "preview",
      message: "Making…",
      step: 3,
      max: 8,
      previewPath: "C:/tmp/p.png",
    })
  })

  it("tracks status from updates and drops the job once it ends", () => {
    const store = createTestStudioStore()
    const { handleChatJobUpdate } = store.getState()
    handleChatJobUpdate({
      ...makeJob({ id: "j2", kind: "chat", status: "queued" }),
      chat: null,
    })
    expect(store.getState().chatJobs.j2).toMatchObject({
      kind: "chat",
      chat: null,
      status: "queued",
      stage: null,
    })
    handleChatJobUpdate({
      ...makeJob({ id: "j2", kind: "chat", status: "running" }),
      chat: CHAT,
    })
    expect(store.getState().chatJobs.j2).toMatchObject({
      status: "running",
      chat: CHAT,
    })
    const before = store.getState().chatJobs
    // A finished job the slice never saw changes nothing.
    handleChatJobUpdate(makeJob({ id: "other", status: "completed" }))
    expect(store.getState().chatJobs).toBe(before)
    handleChatJobUpdate(makeJob({ id: "j2", kind: "chat", status: "failed" }))
    expect(store.getState().chatJobs).toEqual({})
  })
})
