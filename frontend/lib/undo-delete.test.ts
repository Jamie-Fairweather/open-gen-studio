import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"

const toastManager = vi.hoisted(() => ({
  add: vi.fn(),
  close: vi.fn(),
}))
vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/components/ui/toast", () => ({ toastManager }))

const notifyError = vi.hoisted(() => vi.fn())
vi.mock("@/lib/notify", () => ({ notifyError }))

import {
  UNDO_DELETE_MS,
  commitPendingDeletes,
  isDeletePending,
  scheduleUndoableDelete,
  undoDelete,
} from "./undo-delete"

/** Click the Undo button on the toast that was added last. */
function clickUndo() {
  const toast = toastManager.add.mock.calls.at(-1)![0]
  toast.actionProps.onClick()
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.clearAllMocks()
})

afterEach(() => {
  vi.useRealTimers()
})

describe("scheduleUndoableDelete", () => {
  it("shows an Undo toast and commits after the window", async () => {
    const commit = vi.fn(async () => {})
    const restore = vi.fn()
    scheduleUndoableDelete({
      key: "a",
      title: "Image deleted",
      commit,
      restore,
    })

    expect(toastManager.add).toHaveBeenCalledWith(
      expect.objectContaining({
        id: "undo-delete:a",
        title: "Image deleted",
        timeout: 0,
        actionProps: expect.objectContaining({ children: "Undo" }),
      })
    )
    expect(isDeletePending("a")).toBe(true)
    expect(commit).not.toHaveBeenCalled()

    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    expect(commit).toHaveBeenCalledTimes(1)
    expect(restore).not.toHaveBeenCalled()
    expect(toastManager.close).toHaveBeenCalledWith("undo-delete:a")
    expect(isDeletePending("a")).toBe(false)
  })

  it("Undo restores and never commits", async () => {
    const commit = vi.fn(async () => {})
    const restore = vi.fn()
    scheduleUndoableDelete({ key: "b", title: "x", commit, restore })

    clickUndo()
    expect(restore).toHaveBeenCalledTimes(1)
    expect(toastManager.close).toHaveBeenCalledWith("undo-delete:b")
    expect(isDeletePending("b")).toBe(false)

    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS * 2)
    expect(commit).not.toHaveBeenCalled()
    expect(undoDelete("b")).toBe(false)
  })

  it("a failed commit restores and shows an error toast", async () => {
    const restore = vi.fn()
    scheduleUndoableDelete({
      key: "c",
      title: "x",
      commit: () => Promise.reject(new Error("disk said no")),
      restore,
    })
    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    expect(restore).toHaveBeenCalledTimes(1)
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("disk said no"),
      "Delete failed"
    )

    scheduleUndoableDelete({
      key: "d",
      title: "x",
      commit: () => Promise.reject("plain"),
      restore,
      errorTitle: "Nope",
      delayMs: 10,
    })
    await vi.advanceTimersByTimeAsync(10)
    expect(notifyHostError).toHaveBeenCalledWith(withErrorText("plain"), "Nope")
  })

  it("scheduling the same key again replaces the first", async () => {
    const first = vi.fn(async () => {})
    const second = vi.fn(async () => {})
    scheduleUndoableDelete({
      key: "e",
      title: "x",
      commit: first,
      restore: vi.fn(),
    })
    scheduleUndoableDelete({
      key: "e",
      title: "x",
      commit: second,
      restore: vi.fn(),
    })
    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    expect(first).not.toHaveBeenCalled()
    expect(second).toHaveBeenCalledTimes(1)
  })

  it("keeps every member of a bulk delete pending until it commits", async () => {
    const commit = vi.fn(async () => {})
    scheduleUndoableDelete({
      key: "batch",
      members: ["gallery:a", "gallery:b"],
      title: "2 images deleted",
      commit,
      restore: vi.fn(),
    })
    expect(isDeletePending("batch")).toBe(true)
    expect(isDeletePending("gallery:a")).toBe(true)
    expect(isDeletePending("gallery:b")).toBe(true)
    expect(isDeletePending("gallery:c")).toBe(false)

    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    expect(commit).toHaveBeenCalledTimes(1)
    expect(isDeletePending("gallery:a")).toBe(false)
    expect(isDeletePending("gallery:b")).toBe(false)
  })

  it("undoing a bulk delete restores once and frees its members", () => {
    const restore = vi.fn()
    scheduleUndoableDelete({
      key: "batch2",
      members: ["gallery:x"],
      title: "x",
      commit: vi.fn(async () => {}),
      restore,
    })
    // A member that is also its own pending delete stays held by that one.
    scheduleUndoableDelete({
      key: "gallery:x",
      title: "x",
      commit: vi.fn(async () => {}),
      restore: vi.fn(),
    })
    expect(undoDelete("batch2")).toBe(true)
    expect(restore).toHaveBeenCalledTimes(1)
    expect(isDeletePending("batch2")).toBe(false)
    expect(isDeletePending("gallery:x")).toBe(true)
    undoDelete("gallery:x")
    expect(isDeletePending("gallery:x")).toBe(false)
  })
})

describe("commitPendingDeletes", () => {
  it("runs every pending delete now and leaves nothing for later", async () => {
    const one = vi.fn(async () => {})
    const bulk = vi.fn(async () => {})
    const undone = vi.fn(async () => {})
    scheduleUndoableDelete({
      key: "c1",
      title: "x",
      commit: one,
      restore: vi.fn(),
    })
    scheduleUndoableDelete({
      key: "c2",
      members: ["gallery:m"],
      title: "x",
      commit: bulk,
      restore: vi.fn(),
    })
    scheduleUndoableDelete({
      key: "c3",
      title: "x",
      commit: undone,
      restore: vi.fn(),
    })
    undoDelete("c3")

    await commitPendingDeletes()
    expect(one).toHaveBeenCalledTimes(1)
    expect(bulk).toHaveBeenCalledTimes(1)
    expect(undone).not.toHaveBeenCalled()
    expect(toastManager.close).toHaveBeenCalledWith("undo-delete:c1")
    expect(toastManager.close).toHaveBeenCalledWith("undo-delete:c2")
    expect(isDeletePending("c1")).toBe(false)
    expect(isDeletePending("gallery:m")).toBe(false)

    // The Undo window's own timer finds nothing left to run.
    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    expect(one).toHaveBeenCalledTimes(1)
    expect(bulk).toHaveBeenCalledTimes(1)
  })

  it("waits for each commit, and a failed one restores as usual", async () => {
    let finish!: () => void
    const slow = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve
        })
    )
    const restore = vi.fn()
    scheduleUndoableDelete({
      key: "d1",
      title: "x",
      commit: slow,
      restore: vi.fn(),
    })
    scheduleUndoableDelete({
      key: "d2",
      title: "x",
      commit: () => Promise.reject(new Error("disk said no")),
      restore,
      errorTitle: "Couldn't delete",
    })

    let done = false
    const flushing = commitPendingDeletes().then(() => {
      done = true
    })
    await vi.advanceTimersByTimeAsync(0)
    expect(done).toBe(false)
    expect(restore).toHaveBeenCalledTimes(1)
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("disk said no"),
      "Couldn't delete"
    )
    finish()
    await flushing
    expect(done).toBe(true)
  })

  it("also waits for a delete the host is still running from its own timer", async () => {
    let finish!: () => void
    scheduleUndoableDelete({
      key: "e1",
      title: "x",
      commit: () =>
        new Promise<void>((resolve) => {
          finish = resolve
        }),
      restore: vi.fn(),
    })
    // The Undo window ends just before the close: the delete is already on its way.
    await vi.advanceTimersByTimeAsync(UNDO_DELETE_MS)
    expect(isDeletePending("e1")).toBe(false)

    let done = false
    const flushing = commitPendingDeletes().then(() => {
      done = true
    })
    await vi.advanceTimersByTimeAsync(0)
    expect(done).toBe(false)
    finish()
    await flushing
    expect(done).toBe(true)
  })

  it("does nothing when no delete is pending", async () => {
    await expect(commitPendingDeletes()).resolves.toBeUndefined()
  })
})
