import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { createStore } from "zustand/vanilla"

const host = vi.hoisted(() => ({
  isTauri: vi.fn(() => true),
  setSetting: vi.fn(async (_key: string, _value: string) => {}),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

import {
  EMPTY_CHAT_DRAFT,
  SETTING_CHAT_SESSION,
  type ChatComposerDraft,
} from "@/lib/chat/session"
import {
  flushPendingChatSessionWrite,
  watchChatSession,
  type ChatSessionPersistSource,
} from "./chat-session-persist"

const draft = (text: string): ChatComposerDraft => ({
  ...EMPTY_CHAT_DRAFT,
  text,
})

function makeStore() {
  return createStore<ChatSessionPersistSource>(() => ({
    activeChatThreadId: null,
    chatDrafts: {},
    chatSessionLoaded: false,
  }))
}

const writes = () =>
  host.setSetting.mock.calls
    .filter(([key]) => key === SETTING_CHAT_SESSION)
    .map(([, value]) => JSON.parse(value) as unknown)

let unwatch = () => {}

beforeEach(() => {
  vi.useFakeTimers()
  vi.clearAllMocks()
  host.isTauri.mockReturnValue(true)
})

afterEach(() => {
  unwatch()
  vi.useRealTimers()
})

describe("chat session writer", () => {
  it("writes nothing until the saved session has been read", async () => {
    const store = makeStore()
    unwatch = watchChatSession(store)
    store.setState({ chatDrafts: { t1: draft("early") } })
    await vi.runAllTimersAsync()
    expect(writes()).toEqual([])
  })

  it("saves the open thread and the drafts once a burst of changes settles", async () => {
    const store = makeStore()
    unwatch = watchChatSession(store)
    store.setState({ chatSessionLoaded: true })
    store.setState({ chatDrafts: { t1: draft("m") } })
    store.setState({ chatDrafts: { t1: draft("ma") } })
    store.setState({ activeChatThreadId: "t1" })
    await vi.advanceTimersByTimeAsync(399)
    expect(writes()).toEqual([])
    await vi.advanceTimersByTimeAsync(1)
    expect(writes()).toEqual([
      { v: 1, threadId: "t1", drafts: { t1: draft("ma") } },
    ])
  })

  it("writes a change still waiting when the window closes, and nothing when none is", async () => {
    const store = makeStore()
    unwatch = watchChatSession(store)
    store.setState({ chatSessionLoaded: true })
    await flushPendingChatSessionWrite()
    expect(writes()).toEqual([])

    store.setState({ chatDrafts: { t1: draft("closing") } })
    await flushPendingChatSessionWrite()
    expect(writes()).toEqual([
      { v: 1, threadId: null, drafts: { t1: draft("closing") } },
    ])
    // The flush took it: the timer writes nothing more.
    await vi.runAllTimersAsync()
    expect(writes()).toHaveLength(1)
  })

  it("stays quiet when a save fails, and the next change saves the whole session", async () => {
    const store = makeStore()
    unwatch = watchChatSession(store)
    store.setState({ chatSessionLoaded: true })
    host.setSetting.mockRejectedValueOnce(new Error("disk"))
    store.setState({ chatDrafts: { t1: draft("a") } })
    await vi.runAllTimersAsync()
    store.setState({ chatDrafts: { t1: draft("a"), t2: draft("b") } })
    await vi.runAllTimersAsync()
    expect(writes().at(-1)).toEqual({
      v: 1,
      threadId: null,
      drafts: { t1: draft("a"), t2: draft("b") },
    })
  })

  it("writes nothing in the browser preview, or once unwatched", async () => {
    const store = makeStore()
    unwatch = watchChatSession(store)
    store.setState({ chatSessionLoaded: true })
    host.isTauri.mockReturnValue(false)
    store.setState({ chatDrafts: { t1: draft("web") } })
    await vi.runAllTimersAsync()
    expect(writes()).toEqual([])

    host.isTauri.mockReturnValue(true)
    store.setState({ chatDrafts: { t1: draft("later") } })
    unwatch()
    await vi.runAllTimersAsync()
    await flushPendingChatSessionWrite()
    expect(writes()).toEqual([])
  })
})
