import { beforeEach, describe, expect, it, vi } from "vitest"

const { commands, events, listen, listenMessage } = vi.hoisted(() => {
  const listen = vi.fn(async (handler: (e: { payload: unknown }) => void) => {
    handler({ payload: { threadId: "t1", deleted: true } })
    return () => {}
  })
  const listenMessage = vi.fn(
    async (handler: (e: { payload: unknown }) => void) => {
      handler({ payload: { threadId: "t1", message: { id: "m1" } } })
      return () => {}
    }
  )
  const started = { threadId: "t1", userMessageId: "u1", messageId: "m1" }
  return {
    listen,
    listenMessage,
    commands: {
      chatCreateThread: vi.fn(async () => ({ id: "t1" })),
      chatListThreads: vi.fn(async () => [{ id: "t1" }]),
      chatGetThread: vi.fn(async () => ({ thread: { id: "t1" } })),
      chatSwitchBranch: vi.fn(async () => ({ thread: { id: "t1" } })),
      chatDeleteThread: vi.fn(async () => null),
      chatDeleteBranch: vi.fn(async () => ({ thread: { id: "t1" } })),
      chatSendMessage: vi.fn(async () => started),
      chatRetry: vi.fn(async () => started),
      chatEditMessage: vi.fn(async () => started),
      chatStop: vi.fn(async () => null),
      chatGetThinking: vi.fn(async () => true),
      chatSetThinking: vi.fn(async () => null),
      chatGetLastBlueprint: vi.fn(async () => "flux2-klein-4b"),
      chatSetThreadBlueprint: vi.fn(async () => null),
      chatEditBlueprintToInstall: vi.fn(async () => null),
    },
    events: {
      chatThreadUpdated: { listen },
      chatMessageUpdated: { listen: listenMessage },
    },
  }
})

vi.mock("@/lib/generated/bindings", () => ({ commands, events }))

import {
  createChatThread,
  deleteChatBranch,
  deleteChatThread,
  editChatMessage,
  getChatEditInstall,
  getChatLastBlueprint,
  getChatThinking,
  getChatThread,
  listChatThreads,
  onChatMessageUpdated,
  onChatThreadUpdated,
  retryChatMessage,
  sendChatMessage,
  setChatThinking,
  setChatThreadBlueprint,
  stopChatTurn,
  switchChatBranch,
} from "./chat"

describe("chat host calls", () => {
  beforeEach(() => vi.clearAllMocks())

  it("makes, lists and reads threads", async () => {
    await expect(createChatThread("bp1")).resolves.toEqual({ id: "t1" })
    expect(commands.chatCreateThread).toHaveBeenCalledWith("bp1")
    await createChatThread(null)
    expect(commands.chatCreateThread).toHaveBeenLastCalledWith(null)
    await expect(listChatThreads()).resolves.toEqual([{ id: "t1" }])
    await expect(getChatThread("t1")).resolves.toEqual({ thread: { id: "t1" } })
    expect(commands.chatGetThread).toHaveBeenCalledWith("t1")
  })

  it("switches and deletes branches, and deletes threads", async () => {
    await switchChatBranch("t1", "m2")
    expect(commands.chatSwitchBranch).toHaveBeenCalledWith("t1", "m2")
    await deleteChatBranch("m3")
    expect(commands.chatDeleteBranch).toHaveBeenCalledWith("m3")
    await expect(deleteChatThread("t1")).resolves.toBeUndefined()
    expect(commands.chatDeleteThread).toHaveBeenCalledWith("t1")
  })

  it("sends with the optional fields left null", async () => {
    await expect(
      sendChatMessage({
        threadId: null,
        text: "a fox",
        images: [{ kind: "gallery", id: "g1" }],
      })
    ).resolves.toEqual({ threadId: "t1", userMessageId: "u1", messageId: "m1" })
    expect(commands.chatSendMessage).toHaveBeenCalledWith(
      null,
      null,
      "a fox",
      [{ kind: "gallery", id: "g1" }],
      null,
      null,
      null
    )
    await sendChatMessage({
      threadId: "t1",
      parentId: "p1",
      text: "yes",
      images: [],
      continueFrom: { messageId: "m0", idx: 1 },
      approvedBlueprintId: "bp2",
      imageBlueprintId: "bp3",
    })
    expect(commands.chatSendMessage).toHaveBeenLastCalledWith(
      "t1",
      "p1",
      "yes",
      [],
      { messageId: "m0", idx: 1 },
      "bp2",
      "bp3"
    )
  })

  it("retries, edits and stops", async () => {
    await retryChatMessage("m1")
    expect(commands.chatRetry).toHaveBeenCalledWith("m1")
    await editChatMessage("u1", "a cat")
    expect(commands.chatEditMessage).toHaveBeenCalledWith("u1", "a cat")
    await expect(stopChatTurn("t1")).resolves.toBeUndefined()
    expect(commands.chatStop).toHaveBeenCalledWith("t1")
  })

  it("reads and writes the thinking switch", async () => {
    await expect(getChatThinking()).resolves.toBe(true)
    await expect(setChatThinking(false)).resolves.toBeUndefined()
    expect(commands.chatSetThinking).toHaveBeenCalledWith(false)
  })

  it("reads and picks the chat's model, and asks what to install", async () => {
    await expect(getChatLastBlueprint()).resolves.toBe("flux2-klein-4b")
    await expect(
      setChatThreadBlueprint("t1", "qwen-image-edit-2511")
    ).resolves.toBeUndefined()
    expect(commands.chatSetThreadBlueprint).toHaveBeenCalledWith(
      "t1",
      "qwen-image-edit-2511"
    )
    await setChatThreadBlueprint(null, "flux2-klein-4b")
    expect(commands.chatSetThreadBlueprint).toHaveBeenLastCalledWith(
      null,
      "flux2-klein-4b"
    )
    await expect(getChatEditInstall(null)).resolves.toBeNull()
    expect(commands.chatEditBlueprintToInstall).toHaveBeenCalledWith(null)
  })

  it("hands chat://thread-updated payloads to the handler", async () => {
    const handler = vi.fn()
    await onChatThreadUpdated(handler)
    expect(listen).toHaveBeenCalledOnce()
    expect(handler).toHaveBeenCalledWith({ threadId: "t1", deleted: true })
  })

  it("hands chat://message-updated payloads to the handler", async () => {
    const handler = vi.fn()
    await onChatMessageUpdated(handler)
    expect(listenMessage).toHaveBeenCalledOnce()
    expect(handler).toHaveBeenCalledWith({
      threadId: "t1",
      message: { id: "m1" },
    })
  })
})
