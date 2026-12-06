import { beforeEach, describe, expect, it, vi } from "vitest"

const { commands, events, listen } = vi.hoisted(() => {
  const listen = vi.fn(async (handler: (e: { payload: unknown }) => void) => {
    handler({ payload: { threadId: "t1", deleted: true } })
    return () => {}
  })
  return {
    listen,
    commands: {
      chatCreateThread: vi.fn(async () => ({ id: "t1" })),
      chatListThreads: vi.fn(async () => [{ id: "t1" }]),
      chatGetThread: vi.fn(async () => ({ thread: { id: "t1" } })),
      chatSwitchBranch: vi.fn(async () => ({ thread: { id: "t1" } })),
      chatDeleteThread: vi.fn(async () => null),
      chatDeleteBranch: vi.fn(async () => ({ thread: { id: "t1" } })),
    },
    events: { chatThreadUpdated: { listen } },
  }
})

vi.mock("@/lib/generated/bindings", () => ({ commands, events }))

import {
  createChatThread,
  deleteChatBranch,
  deleteChatThread,
  getChatThread,
  listChatThreads,
  onChatThreadUpdated,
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

  it("hands chat://thread-updated payloads to the handler", async () => {
    const handler = vi.fn()
    await onChatThreadUpdated(handler)
    expect(listen).toHaveBeenCalledOnce()
    expect(handler).toHaveBeenCalledWith({ threadId: "t1", deleted: true })
  })
})
