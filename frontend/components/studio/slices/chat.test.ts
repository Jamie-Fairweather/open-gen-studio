import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type {
  ChatSendRequest,
  ChatThread,
  ChatThreadView,
  JobProgress,
} from "@/lib/host"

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
    sendChatMessage: vi.fn(async (req: ChatSendRequest) => ({
      threadId: req.threadId ?? "new",
      userMessageId: "u1",
      messageId: "m1",
    })),
    retryChatMessage: vi.fn(async (_messageId: string) => ({
      threadId: "t1",
      userMessageId: "u1",
      messageId: "m2",
    })),
    editChatMessage: vi.fn(async (_messageId: string, _text: string) => ({
      threadId: "t1",
      userMessageId: "u2",
      messageId: "m2",
    })),
    deleteChatBranch: vi.fn(
      async (_messageId: string): Promise<ChatThreadView> =>
        makeChatThreadView(makeChatThread({ id: "t1", title: "After delete" }))
    ),
    stopChatTurn: vi.fn(async (_threadId: string) => {}),
    getChatThinking: vi.fn(async () => true),
    setChatThinking: vi.fn(async (_on: boolean) => {}),
    getChatLastBlueprint: vi.fn(async (): Promise<string | null> => null),
    setChatThreadBlueprint: vi.fn(
      async (_threadId: string | null, _blueprintId: string) => {}
    ),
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
import {
  NEW_CHAT_DRAFT,
  uploadDraftPicture,
  type ChatComposerDraft,
} from "@/lib/chat/session"
import { createTestStudioStore } from "@/test/create-test-store"
import { selectChatContinueFrom, selectOpenChatDraft } from "./chat"
import {
  makeBlueprint,
  makeChatAsset,
  makeChatMessage,
  makeChatMessageView,
  makeChatThread,
  makeChatThreadView,
  makeGalleryItem,
  makeJob,
} from "@/test/fixtures"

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
      previewRev: 1,
    })
    // Each new frame (written to the same file) gets a new revision.
    handleChatJobProgress(
      progress({ stage: "preview", previewPath: "C:/tmp/p.png" })
    )
    expect(store.getState().chatJobs.j1?.previewRev).toBe(2)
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

describe("chat slice: send and stop", () => {
  it("sends in the open thread and reads it again", async () => {
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    vi.clearAllMocks()
    const images = [{ kind: "gallery" as const, id: "g1" }]
    const sent = await store
      .getState()
      .submitChatMessage({ text: "a fox", images })
    expect(sent).toBe(true)
    expect(host.sendChatMessage).toHaveBeenCalledWith({
      threadId: "t1",
      text: "a fox",
      images,
    })
    expect(host.getChatThread).toHaveBeenCalledWith("t1")
  })

  it("starts and opens a new thread when none is open", async () => {
    const store = createTestStudioStore()
    await store.getState().loadChatThreads()
    vi.clearAllMocks()
    await store.getState().submitChatMessage({ text: "a fox", images: [] })
    expect(host.sendChatMessage).toHaveBeenCalledWith({
      threadId: null,
      text: "a fox",
      images: [],
      // No Image tab Blueprint to fall back on.
      imageBlueprintId: null,
    })
    expect(store.getState().activeChatThreadId).toBe("new")
    expect(host.getChatThread).toHaveBeenCalledWith("new")
    // The loaded list picks the new thread up.
    expect(host.listChatThreads).toHaveBeenCalledTimes(1)
  })

  it("keeps the draft when the host refuses, and says so", async () => {
    host.sendChatMessage.mockRejectedValueOnce(new Error("busy"))
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    expect(
      await store.getState().submitChatMessage({ text: "a fox", images: [] })
    ).toBe(false)
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't send the message"
    )
  })

  it("stops the open thread's turn", async () => {
    const store = createTestStudioStore()
    await store.getState().stopChat()
    // No thread open: nothing to stop.
    expect(host.stopChatTurn).not.toHaveBeenCalled()
    await store.getState().openChatThread("t1")
    await store.getState().stopChat()
    expect(host.stopChatTurn).toHaveBeenCalledWith("t1")

    host.stopChatTurn.mockRejectedValueOnce(new Error("gone"))
    await store.getState().stopChat()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't stop the chat"
    )
  })
})

describe("chat slice: branching", () => {
  /** Thread t1 with a reply `m1` that lists a picture, open. */
  async function openWithPicture() {
    const view = makeChatThreadView(makeChatThread({ id: "t1" }), [
      makeChatMessageView({ id: "u1", role: "user", content: "a fox" }),
      makeChatMessageView({ id: "m1", parentId: "u1" }),
    ])
    host.getChatThread.mockResolvedValue(view)
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    return { store, view }
  }

  // openWithPicture's answer would outlive its test.
  afterEach(() => {
    host.getChatThread.mockImplementation(async (id: string) =>
      makeChatThreadView(makeChatThread({ id, title: `Thread ${id}` }))
    )
  })

  it("retries a reply and reads the open thread again", async () => {
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    vi.clearAllMocks()
    expect(await store.getState().retryChatReply("m1")).toBe(true)
    expect(host.retryChatMessage).toHaveBeenCalledWith("m1")
    expect(host.getChatThread).toHaveBeenCalledWith("t1")
  })

  it("says so when a retry is refused", async () => {
    host.retryChatMessage.mockRejectedValueOnce(new Error("busy"))
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    vi.clearAllMocks()
    expect(await store.getState().retryChatReply("m1")).toBe(false)
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't retry the reply"
    )
    expect(host.getChatThread).not.toHaveBeenCalled()
  })

  it("edits a message and reads the open thread again", async () => {
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    vi.clearAllMocks()
    expect(await store.getState().reviseChatMessage("u1", "a cat")).toBe(true)
    expect(host.editChatMessage).toHaveBeenCalledWith("u1", "a cat")
    expect(host.getChatThread).toHaveBeenCalledWith("t1")
  })

  it("keeps the edit open when the host refuses it, and says so", async () => {
    host.editChatMessage.mockRejectedValueOnce(new Error("busy"))
    const store = createTestStudioStore()
    expect(await store.getState().reviseChatMessage("u1", "a cat")).toBe(false)
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't edit the message"
    )
  })

  it("shows the thread as the host left it after deleting a version", async () => {
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    await store.getState().removeChatBranch("m2")
    expect(host.deleteChatBranch).toHaveBeenCalledWith("m2")
    expect(store.getState().chatThreadView?.thread.title).toBe("After delete")

    host.deleteChatBranch.mockRejectedValueOnce(new Error("gone"))
    await store.getState().removeChatBranch("m3")
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't delete that version"
    )
    expect(store.getState().chatThreadView?.thread.title).toBe("After delete")
  })

  it("falls back on the version before a deleted one, else the one after", async () => {
    const store = createTestStudioStore()
    const versions = (id: string) =>
      makeChatThreadView(makeChatThread({ id: "t1" }), [
        {
          ...makeChatMessageView({ id }),
          siblingIds: ["a", "b", "c"],
          siblingIndex: ["a", "b", "c"].indexOf(id),
          siblingCount: 3,
        },
      ])
    await store.getState().openChatThread("t1")

    store.setState({ chatThreadView: versions("b") })
    await store.getState().removeChatBranch("b")
    expect(host.deleteChatBranch).toHaveBeenLastCalledWith("b")
    expect(host.switchChatBranch).toHaveBeenLastCalledWith("t1", "a")

    store.setState({ chatThreadView: versions("a") })
    await store.getState().removeChatBranch("a")
    expect(host.switchChatBranch).toHaveBeenLastCalledWith("t1", "b")
  })

  it("ignores a deleted version's answer once another thread is open", async () => {
    const slow = deferred<ChatThreadView>()
    host.deleteChatBranch.mockImplementationOnce(() => slow.promise)
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    const removing = store.getState().removeChatBranch("m2")
    await store.getState().openChatThread("t2")
    slow.resolve(makeChatThreadView(makeChatThread({ id: "t1" })))
    await removing
    expect(store.getState().chatThreadView?.thread.id).toBe("t2")
  })

  it("sends the picked picture once, then follows the branch again", async () => {
    const { store } = await openWithPicture()
    store.getState().continueChatFrom({ messageId: "m1", idx: 0 })
    await store.getState().submitChatMessage({ text: "blue", images: [] })
    expect(host.sendChatMessage).toHaveBeenLastCalledWith({
      threadId: "t1",
      text: "blue",
      images: [],
      continueFrom: { messageId: "m1", idx: 0 },
    })
    expect(selectChatContinueFrom(store.getState())).toBeNull()
    await store.getState().submitChatMessage({ text: "bigger", images: [] })
    expect(host.sendChatMessage).toHaveBeenLastCalledWith({
      threadId: "t1",
      text: "bigger",
      images: [],
    })
  })

  it("keeps the picked picture when the send is refused", async () => {
    const { store } = await openWithPicture()
    store.getState().continueChatFrom({ messageId: "m1", idx: 0 })
    host.sendChatMessage.mockRejectedValueOnce(new Error("busy"))
    await store.getState().submitChatMessage({ text: "blue", images: [] })
    expect(selectChatContinueFrom(store.getState())).toEqual({
      messageId: "m1",
      idx: 0,
    })
  })

  it("drops the picked picture when its message leaves the branch on screen", async () => {
    const { store, view } = await openWithPicture()
    store.getState().continueChatFrom({ messageId: "m1", idx: 0 })
    // Still on screen after a fresh read: kept.
    host.getChatThread.mockResolvedValueOnce(view)
    store.getState().handleChatThreadUpdated({ threadId: "t1", deleted: false })
    await vi.waitFor(() => expect(host.getChatThread).toHaveBeenCalledTimes(2))
    expect(selectChatContinueFrom(store.getState())).not.toBeNull()
    // Another version on screen, without m1: dropped.
    host.switchChatBranch.mockResolvedValueOnce(
      makeChatThreadView(makeChatThread({ id: "t1" }), [
        makeChatMessageView({ id: "u9", role: "user" }),
      ])
    )
    await store.getState().showChatBranch("u9")
    expect(selectChatContinueFrom(store.getState())).toBeNull()
  })

  it("keeps the picked picture with its thread while another one is open", async () => {
    const { store } = await openWithPicture()
    store.getState().continueChatFrom({ messageId: "m1", idx: 0 })
    host.getChatThread.mockResolvedValueOnce(
      makeChatThreadView(makeChatThread({ id: "t2" }))
    )
    await store.getState().openChatThread("t2")
    expect(selectChatContinueFrom(store.getState())).toBeNull()
    await store.getState().openChatThread(null)
    expect(selectChatContinueFrom(store.getState())).toBeNull()

    // Back in its thread, with its message on screen: still picked.
    await store.getState().openChatThread("t1")
    expect(selectChatContinueFrom(store.getState())).toEqual({
      messageId: "m1",
      idx: 0,
    })
  })
})

describe("chat slice: drafts", () => {
  const typed = (text: string) => (draft: ChatComposerDraft) => ({
    ...draft,
    text,
  })

  it("keeps a draft per thread, and one for a new thread", async () => {
    const store = createTestStudioStore()
    store.getState().updateChatDraft(null, typed("a new idea"))
    await store.getState().openChatThread("t1")
    expect(selectOpenChatDraft(store.getState()).text).toBe("")
    store.getState().updateChatDraft("t1", typed("make it blue"))
    await store.getState().openChatThread("t2")
    store.getState().updateChatDraft("t2", typed("a cat"))

    await store.getState().openChatThread("t1")
    expect(selectOpenChatDraft(store.getState()).text).toBe("make it blue")
    await store.getState().openChatThread(null)
    expect(selectOpenChatDraft(store.getState()).text).toBe("a new idea")
    expect(Object.keys(store.getState().chatDrafts).sort()).toEqual(
      [NEW_CHAT_DRAFT, "t1", "t2"].sort()
    )
    // Emptied: nothing is kept for it.
    store.getState().updateChatDraft(null, typed(""))
    expect(store.getState().chatDrafts).not.toHaveProperty(NEW_CHAT_DRAFT)
  })

  it("drops a thread's draft when the thread is deleted, here or elsewhere", async () => {
    const store = createTestStudioStore()
    store.getState().updateChatDraft("t1", typed("one"))
    store.getState().updateChatDraft("t2", typed("two"))
    await store.getState().removeChatThread("t1")
    expect(store.getState().chatDrafts).not.toHaveProperty("t1")
    store.getState().handleChatThreadUpdated({ threadId: "t2", deleted: true })
    expect(store.getState().chatDrafts).toEqual({})
  })

  it("keeps the draft of a thread the host failed to delete", async () => {
    host.deleteChatThread.mockRejectedValueOnce(new Error("locked"))
    const store = createTestStudioStore()
    store.getState().updateChatDraft("t1", typed("one"))
    await store.getState().removeChatThread("t1")
    expect(store.getState().chatDrafts.t1?.text).toBe("one")
  })

  it("takes a deleted Gallery picture out of every draft", () => {
    const store = createTestStudioStore()
    const gallery = {
      input: { kind: "gallery" as const, id: "g1" },
      path: "C:/lib/thumbs/g1.webp",
      version: "g1.0",
    }
    const upload = uploadDraftPicture("C:/lib/prompt-tools/upload_a.png")
    store.getState().updateChatDraft("t1", (d) => ({
      ...d,
      pictures: [gallery, upload],
    }))
    store.getState().updateChatDraft(null, (d) => ({
      ...d,
      pictures: [gallery],
    }))
    store.getState().handleChatGalleryDeleted("g1")
    expect(store.getState().chatDrafts).toEqual({
      t1: { text: "", pictures: [upload], continueFrom: null },
    })
  })

  it("puts Edit this picture in an empty draft, and keeps words already there", async () => {
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    store.getState().editChatPicture({ messageId: "m1", idx: 0 })
    expect(selectOpenChatDraft(store.getState())).toMatchObject({
      text: "Edit this picture: ",
      continueFrom: { messageId: "m1", idx: 0 },
    })
    store.getState().updateChatDraft("t1", typed("my own words"))
    store.getState().editChatPicture({ messageId: "m1", idx: 1 })
    expect(selectOpenChatDraft(store.getState())).toMatchObject({
      text: "my own words",
      continueFrom: { messageId: "m1", idx: 1 },
    })
    expect(store.getState().chatComposerFill?.seq).toBe(2)
  })

  it("a licence answer leaves the words and pictures being written alone", async () => {
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    store.getState().updateChatDraft("t1", typed("half a thought"))
    await store.getState().submitChatMessage({
      text: "Yes, use it",
      images: [],
      approvedBlueprintId: "bp2",
    })
    expect(selectOpenChatDraft(store.getState()).text).toBe("half a thought")
  })
})

describe("chat slice: restoring the session", () => {
  const draft = (text: string): ChatComposerDraft => ({
    text,
    pictures: [],
    continueFrom: null,
  })

  it("brings back the drafts and reopens the thread that was open", async () => {
    const view = makeChatThreadView(makeChatThread({ id: "t1" }), [
      makeChatMessageView({ id: "u1", role: "user", content: "a fox" }),
      makeChatMessageView({ id: "m1", parentId: "u1" }),
    ])
    host.getChatThread.mockResolvedValueOnce(view)
    const store = createTestStudioStore()
    const restoring = store.getState().restoreChatSession({
      v: 1,
      threadId: "t1",
      drafts: {
        t1: {
          ...draft("make it blue"),
          continueFrom: { messageId: "m1", idx: 0 },
        },
        [NEW_CHAT_DRAFT]: draft("later"),
      },
    })
    // Open at once, so a save meanwhile still names it.
    expect(store.getState().activeChatThreadId).toBe("t1")
    expect(store.getState().chatSessionLoaded).toBe(true)
    await restoring
    expect(store.getState().chatThreadView).toBe(view)
    expect(selectOpenChatDraft(store.getState())).toEqual({
      text: "make it blue",
      pictures: [],
      continueFrom: { messageId: "m1", idx: 0 },
    })
    expect(store.getState().chatDrafts[NEW_CHAT_DRAFT]?.text).toBe("later")
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("drops drafts of threads that are gone, and a Continue from here off the branch, quietly", async () => {
    // t1 shows no messages now: the picked picture's message left the branch on screen.
    const store = createTestStudioStore()
    await store.getState().restoreChatSession({
      v: 1,
      threadId: "t1",
      drafts: {
        t1: { ...draft("blue"), continueFrom: { messageId: "m1", idx: 0 } },
        gone: draft("lost"),
        [NEW_CHAT_DRAFT]: draft("new"),
      },
    })
    expect(store.getState().chatDrafts).toEqual({
      t1: draft("blue"),
      [NEW_CHAT_DRAFT]: draft("new"),
    })
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("closes a thread that is gone, quietly", async () => {
    const store = createTestStudioStore()
    await store.getState().restoreChatSession({
      v: 1,
      threadId: "gone",
      drafts: { gone: draft("lost") },
    })
    expect(store.getState().activeChatThreadId).toBeNull()
    expect(store.getState().chatDrafts).toEqual({})
    expect(host.getChatThread).not.toHaveBeenCalled()
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("closes a listed thread that can't be read, quietly", async () => {
    host.getChatThread.mockRejectedValueOnce(new Error("gone"))
    const store = createTestStudioStore()
    await store.getState().restoreChatSession({
      v: 1,
      threadId: "t1",
      drafts: {},
    })
    expect(store.getState().activeChatThreadId).toBeNull()
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("keeps what was written since launch, and a thread opened meanwhile", async () => {
    const store = createTestStudioStore()
    store.getState().updateChatDraft("t2", (d) => ({ ...d, text: "newer" }))
    await store.getState().openChatThread("t2")
    await store.getState().restoreChatSession({
      v: 1,
      threadId: "t1",
      drafts: { t2: draft("older"), t1: draft("one") },
    })
    expect(store.getState().activeChatThreadId).toBe("t2")
    expect(store.getState().chatDrafts.t2?.text).toBe("newer")
    expect(store.getState().chatDrafts.t1?.text).toBe("one")
  })

  it("keeps the drafts when the thread list can't be read", async () => {
    host.listChatThreads.mockRejectedValueOnce(new Error("db locked"))
    const store = createTestStudioStore()
    await store.getState().restoreChatSession({
      v: 1,
      threadId: null,
      drafts: { maybe: draft("kept") },
    })
    expect(store.getState().chatDrafts.maybe?.text).toBe("kept")
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("with nothing saved, starts saving from an empty session", async () => {
    const store = createTestStudioStore()
    await store.getState().restoreChatSession(null)
    expect(store.getState().chatSessionLoaded).toBe(true)
    expect(store.getState().chatDrafts).toEqual({})
    expect(host.listChatThreads).not.toHaveBeenCalled()
  })
})

describe("chat slice: thinking switch", () => {
  it("reads the switch from the host and writes changes back", async () => {
    host.getChatThinking.mockResolvedValueOnce(false)
    const store = createTestStudioStore()
    expect(store.getState().chatThinking).toBeNull()
    await store.getState().loadChatThinking()
    expect(store.getState().chatThinking).toBe(false)
    await store.getState().changeChatThinking(true)
    expect(host.setChatThinking).toHaveBeenCalledWith(true)
    expect(store.getState().chatThinking).toBe(true)
  })

  it("moves the switch back when the host refuses", async () => {
    host.setChatThinking.mockRejectedValueOnce(new Error("db locked"))
    const store = createTestStudioStore()
    await store.getState().loadChatThinking()
    await store.getState().changeChatThinking(false)
    expect(store.getState().chatThinking).toBe(true)
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't change Thinking"
    )
  })
})

describe("chat slice: model picker", () => {
  it("reads the last model picked from the host", async () => {
    host.getChatLastBlueprint.mockResolvedValueOnce("flux2-klein-4b")
    const store = createTestStudioStore()
    expect(store.getState().chatLastBlueprintId).toBeNull()
    await store.getState().loadChatLastBlueprint()
    expect(store.getState().chatLastBlueprintId).toBe("flux2-klein-4b")
  })

  it("saves a pick to the open thread and for new chats", async () => {
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    await store.getState().pickChatBlueprint("qwen-image-edit-2511")
    expect(host.setChatThreadBlueprint).toHaveBeenCalledWith(
      "t1",
      "qwen-image-edit-2511"
    )
    const s = store.getState()
    expect(s.chatThreadView?.settings.blueprintId).toBe("qwen-image-edit-2511")
    expect(s.chatLastBlueprintId).toBe("qwen-image-edit-2511")
  })

  it("with no thread open, a pick only sets what new chats start with", async () => {
    const store = createTestStudioStore()
    await store.getState().pickChatBlueprint("flux2-klein-4b")
    expect(host.setChatThreadBlueprint).toHaveBeenCalledWith(
      null,
      "flux2-klein-4b"
    )
    expect(store.getState().chatLastBlueprintId).toBe("flux2-klein-4b")
    expect(store.getState().chatThreadView).toBeNull()
  })

  it("keeps the thread's model when the host refuses the pick, and says so", async () => {
    host.setChatThreadBlueprint.mockRejectedValueOnce(
      new Error("Chat is still answering in this thread.")
    )
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    const was = store.getState().chatThreadView?.settings.blueprintId
    await store.getState().pickChatBlueprint("flux2-klein-4b")
    expect(store.getState().chatThreadView?.settings.blueprintId).toBe(was)
    expect(store.getState().chatLastBlueprintId).toBeNull()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't change the model"
    )
  })

  it("selecting an installed Blueprint that can edit saves it at once", async () => {
    const store = createTestStudioStore()
    store.setState({
      blueprints: [makeBlueprint({ id: "klein", arch: "flux2" })],
    })
    await store.getState().openChatThread("t1")
    await store.getState().chooseChatBlueprint("klein")
    expect(host.setChatThreadBlueprint).toHaveBeenCalledWith("t1", "klein")
    expect(store.getState().chatBlueprintWanted).toBeNull()
  })

  it("selecting one that isn't installed waits for its install, then saves it", async () => {
    const store = createTestStudioStore()
    const dev = makeBlueprint({ id: "dev", arch: "flux2", modelsReady: 0 })
    store.setState({ blueprints: [dev] })
    await store.getState().openChatThread("t1")
    await store.getState().chooseChatBlueprint("dev")
    expect(host.setChatThreadBlueprint).not.toHaveBeenCalled()
    expect(store.getState().chatBlueprintWanted).toEqual({
      threadId: "t1",
      blueprintId: "dev",
    })

    // Still installing: it keeps waiting.
    await store.getState().settleChatBlueprintPick()
    expect(host.setChatThreadBlueprint).not.toHaveBeenCalled()

    store.setState({ blueprints: [{ ...dev, modelsReady: dev.modelCount }] })
    await store.getState().settleChatBlueprintPick()
    expect(host.setChatThreadBlueprint).toHaveBeenCalledWith("t1", "dev")
    expect(store.getState().chatBlueprintWanted).toBeNull()
    expect(store.getState().chatThreadView?.settings.blueprintId).toBe("dev")
  })

  it("a waiting pick is dropped once another chat is open, and by another pick", async () => {
    const store = createTestStudioStore()
    const dev = makeBlueprint({ id: "dev", arch: "flux2", modelsReady: 0 })
    const klein = makeBlueprint({ id: "klein", arch: "flux2" })
    store.setState({ blueprints: [dev, klein] })
    await store.getState().openChatThread("t1")
    await store.getState().chooseChatBlueprint("dev")
    await store.getState().openChatThread("t2")
    store.setState({
      blueprints: [{ ...dev, modelsReady: dev.modelCount }, klein],
    })
    await store.getState().settleChatBlueprintPick()
    expect(host.setChatThreadBlueprint).not.toHaveBeenCalled()
    expect(store.getState().chatBlueprintWanted).toBeNull()

    store.setState({ blueprints: [dev, klein] })
    await store.getState().chooseChatBlueprint("dev")
    await store.getState().chooseChatBlueprint("klein")
    expect(store.getState().chatBlueprintWanted).toBeNull()
    expect(host.setChatThreadBlueprint).toHaveBeenCalledWith("t2", "klein")
  })

  it("a Blueprint that can't edit never waits: the host says why not", async () => {
    const store = createTestStudioStore()
    store.setState({
      blueprints: [makeBlueprint({ id: "z", arch: "z-image", modelsReady: 0 })],
    })
    await store.getState().chooseChatBlueprint("z")
    expect(store.getState().chatBlueprintWanted).toBeNull()
    expect(host.setChatThreadBlueprint).toHaveBeenCalledWith(null, "z")
  })

  it("a send with no thread open names the Image tab's Blueprint to fall back on", async () => {
    const store = createTestStudioStore()
    store.setState({
      blueprints: [makeBlueprint({ id: "img1", category: "image" })],
      selectedId: "img1",
    })
    await store.getState().submitChatMessage({ text: "a fox", images: [] })
    expect(host.sendChatMessage).toHaveBeenCalledWith({
      threadId: null,
      text: "a fox",
      images: [],
      imageBlueprintId: "img1",
    })
    // A thread that exists has its own.
    await store.getState().submitChatMessage({ text: "again", images: [] })
    expect(host.sendChatMessage).toHaveBeenLastCalledWith({
      threadId: "new",
      text: "again",
      images: [],
    })
  })
})

describe("chat slice: gallery://deleted", () => {
  it("reads the open thread again when it shows the deleted picture", async () => {
    const thread = makeChatThread({ id: "t1" })
    const fox = makeGalleryItem({ id: "fox" })
    const shown = makeChatThreadView(thread, [
      makeChatMessageView({ id: "m1" }, [makeChatAsset({ galleryItem: fox })]),
    ])
    const gone = makeChatThreadView(thread, [
      makeChatMessageView({ id: "m1" }, [
        makeChatAsset({ galleryItem: null, deleted: true }),
      ]),
    ])
    host.getChatThread.mockResolvedValueOnce(shown)
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    host.getChatThread.mockResolvedValueOnce(gone)

    store.getState().handleChatGalleryDeleted("fox")
    await vi.waitFor(() =>
      expect(
        store.getState().chatThreadView?.messages[0]?.assets[0]?.deleted
      ).toBe(true)
    )
    expect(host.getChatThread).toHaveBeenLastCalledWith("t1")
  })

  it("leaves the open thread alone for a picture it doesn't show, or with none open", async () => {
    const store = createTestStudioStore()
    store.getState().handleChatGalleryDeleted("fox")
    host.getChatThread.mockResolvedValueOnce(
      makeChatThreadView(makeChatThread({ id: "t1" }), [
        makeChatMessageView({ id: "m1" }, [makeChatAsset()]),
      ])
    )
    await store.getState().openChatThread("t1")
    vi.clearAllMocks()
    store.getState().handleChatGalleryDeleted("someone-else")
    await Promise.resolve()
    expect(host.getChatThread).not.toHaveBeenCalled()
  })
})

describe("chat slice: chat://message-updated", () => {
  it("shows the open thread's message at once, then reads the thread again", async () => {
    const thread = makeChatThread({ id: "t1" })
    const running = makeChatMessageView({ id: "m1", status: "running" })
    host.getChatThread.mockResolvedValueOnce(
      makeChatThreadView(thread, [running])
    )
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    const slow = deferred<ChatThreadView>()
    host.getChatThread.mockImplementationOnce(() => slow.promise)

    const done = makeChatMessage({ id: "m1", status: "done", content: "Here." })
    store.getState().handleChatMessageUpdated({ threadId: "t1", message: done })
    expect(store.getState().chatThreadView?.messages[0]?.message).toEqual(done)
    expect(host.getChatThread).toHaveBeenLastCalledWith("t1")
    slow.resolve(makeChatThreadView(thread, [{ ...running, message: done }]))
    await vi.waitFor(() =>
      expect(store.getState().chatThreadView?.messages[0]?.message).toBe(done)
    )
  })

  it("leaves other threads alone", async () => {
    const store = createTestStudioStore()
    await store.getState().openChatThread("t1")
    vi.clearAllMocks()
    store.getState().handleChatMessageUpdated({
      threadId: "t2",
      message: makeChatMessage({ threadId: "t2" }),
    })
    expect(host.getChatThread).not.toHaveBeenCalled()
  })
})
