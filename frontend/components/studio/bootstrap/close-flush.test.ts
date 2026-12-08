import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

type CloseHandler = (event: { preventDefault: () => void }) => Promise<void>

const win = vi.hoisted(() => ({
  handler: null as CloseHandler | null,
  unlisten: vi.fn(),
  onCloseRequested: vi.fn(),
}))
const host = vi.hoisted(() => ({
  isDataDirMoving: vi.fn(async () => false),
}))
const persist = vi.hoisted(() => ({
  flushPendingSessionWrites: vi.fn(async () => {}),
}))
const chatPersist = vi.hoisted(() => ({
  flushPendingChatSessionWrite: vi.fn(async () => {}),
}))
const undo = vi.hoisted(() => ({
  commitPendingDeletes: vi.fn(async () => {}),
}))

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ onCloseRequested: win.onCloseRequested }),
}))
vi.mock("@/lib/host", () => host)
vi.mock("@/components/studio/slices/session-persist", () => persist)
vi.mock("@/components/studio/slices/chat-session-persist", () => chatPersist)
vi.mock("@/lib/undo-delete", () => undo)

import { beginDataDirMove, endDataDirMove } from "@/lib/data-dir-move"
import {
  CLOSE_FLUSH_TIMEOUT_MS,
  flushBeforeExit,
  registerCloseFlush,
} from "./close-flush"

function closeEvent() {
  return { preventDefault: vi.fn() }
}

beforeEach(() => {
  vi.clearAllMocks()
  win.handler = null
  win.onCloseRequested.mockImplementation(async (handler: CloseHandler) => {
    win.handler = handler
    return win.unlisten
  })
  host.isDataDirMoving.mockResolvedValue(false)
  persist.flushPendingSessionWrites.mockResolvedValue(undefined)
  chatPersist.flushPendingChatSessionWrite.mockResolvedValue(undefined)
  undo.commitPendingDeletes.mockResolvedValue(undefined)
})

afterEach(() => {
  vi.useRealTimers()
  endDataDirMove()
})

describe("registerCloseFlush", () => {
  it("writes pending session edits before letting the window close", async () => {
    const stop = registerCloseFlush()
    await vi.waitFor(() => expect(win.handler).not.toBeNull())
    const event = closeEvent()
    await win.handler!(event)
    expect(persist.flushPendingSessionWrites).toHaveBeenCalledTimes(1)
    // Chat's draft typed just before closing too.
    expect(chatPersist.flushPendingChatSessionWrite).toHaveBeenCalledTimes(1)
    expect(event.preventDefault).not.toHaveBeenCalled()

    stop()
    expect(win.unlisten).toHaveBeenCalled()
  })

  it("sends deletes still in their Undo window and waits for them", async () => {
    let finish!: () => void
    undo.commitPendingDeletes.mockReturnValue(
      new Promise<void>((resolve) => {
        finish = resolve
      })
    )
    registerCloseFlush()
    await vi.waitFor(() => expect(win.handler).not.toBeNull())
    let closed = false
    const closing = win.handler!(closeEvent()).then(() => {
      closed = true
    })
    await vi.waitFor(() =>
      expect(undo.commitPendingDeletes).toHaveBeenCalledTimes(1)
    )
    await Promise.resolve()
    expect(closed).toBe(false)
    finish()
    await closing
    expect(closed).toBe(true)
  })

  it("keeps the close refused during a data-folder move", async () => {
    registerCloseFlush()
    await vi.waitFor(() => expect(win.handler).not.toBeNull())
    host.isDataDirMoving.mockResolvedValueOnce(true)
    const event = closeEvent()
    await win.handler!(event)
    expect(event.preventDefault).toHaveBeenCalled()
    expect(persist.flushPendingSessionWrites).not.toHaveBeenCalled()
    expect(undo.commitPendingDeletes).not.toHaveBeenCalled()

    // Host check unavailable: fall back to the overlay's own flag.
    host.isDataDirMoving.mockRejectedValueOnce(new Error("ipc"))
    beginDataDirMove()
    const second = closeEvent()
    await win.handler!(second)
    expect(second.preventDefault).toHaveBeenCalled()
  })

  it("does not hold the close on a stuck write or delete", async () => {
    vi.useFakeTimers()
    persist.flushPendingSessionWrites.mockReturnValue(new Promise(() => {}))
    undo.commitPendingDeletes.mockReturnValue(new Promise(() => {}))
    registerCloseFlush()
    await vi.waitFor(() => expect(win.handler).not.toBeNull())
    const closing = win.handler!(closeEvent())
    await vi.advanceTimersByTimeAsync(CLOSE_FLUSH_TIMEOUT_MS)
    await expect(closing).resolves.toBeUndefined()
  })

  it("unlistens when cleaned up before registration finishes", async () => {
    const stop = registerCloseFlush()
    stop()
    await vi.waitFor(() => expect(win.unlisten).toHaveBeenCalled())
  })
})

describe("flushBeforeExit", () => {
  it("writes the session and pending deletes, and never rejects", async () => {
    await flushBeforeExit()
    expect(persist.flushPendingSessionWrites).toHaveBeenCalledTimes(1)
    expect(undo.commitPendingDeletes).toHaveBeenCalledTimes(1)

    // A failed write must not stop a close or an update's installer.
    persist.flushPendingSessionWrites.mockRejectedValueOnce(new Error("db"))
    await expect(flushBeforeExit()).resolves.toBeUndefined()
  })
})
