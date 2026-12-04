import { afterEach, describe, expect, it, vi } from "vitest"
import {
  beginDataDirMove,
  endDataDirMove,
  getDataDirMoveActive,
  getDataDirMoveProgress,
  getDataDirMoveRestartNeeded,
  markDataDirMoveRestartNeeded,
  rejoinDataDirMove,
  relaunchAfterDataDirMove,
  subscribeDataDirMove,
  updateDataDirMove,
} from "./data-dir-move"

afterEach(() => {
  endDataDirMove()
})

describe("data-dir-move", () => {
  it("begins, updates, and ends move state for subscribers", () => {
    const listener = vi.fn()
    const unsub = subscribeDataDirMove(listener)

    beginDataDirMove("Starting…")
    expect(getDataDirMoveActive()).toBe(true)
    expect(getDataDirMoveProgress()).toEqual({
      stage: "preparing",
      message: "Starting…",
      current: 0,
      total: 0,
    })
    expect(listener).toHaveBeenCalled()

    listener.mockClear()
    updateDataDirMove({
      stage: "copying",
      message: "Moving models…",
      current: 1,
      total: 3,
    })
    expect(getDataDirMoveProgress()?.message).toBe("Moving models…")
    expect(listener).toHaveBeenCalledTimes(1)

    listener.mockClear()
    endDataDirMove()
    expect(getDataDirMoveActive()).toBe(false)
    expect(getDataDirMoveProgress()).toBeNull()
    expect(listener).toHaveBeenCalledTimes(1)

    unsub()
  })

  it("ignores progress updates when not active", () => {
    expect(getDataDirMoveActive()).toBe(false)
    updateDataDirMove({
      stage: "copying",
      message: "noop",
      current: 1,
      total: 1,
    })
    expect(getDataDirMoveProgress()).toBeNull()
  })

  it("switches to a closable restart notice when the restart fails", async () => {
    beginDataDirMove()
    await relaunchAfterDataDirMove("D:/Library", async () => {
      throw new Error("spawn failed")
    })
    expect(getDataDirMoveActive()).toBe(false)
    expect(getDataDirMoveRestartNeeded()).toBe(true)
    expect(getDataDirMoveProgress()).toMatchObject({ stage: "restart" })
    expect(getDataDirMoveProgress()?.message).toContain("D:/Library")
    // Late host ticks don't overwrite the notice.
    updateDataDirMove({ stage: "copying", message: "x", current: 1, total: 2 })
    expect(getDataDirMoveProgress()?.stage).toBe("restart")

    beginDataDirMove()
    expect(getDataDirMoveRestartNeeded()).toBe(false)
  })

  it("leaves the overlay alone when the restart goes ahead", async () => {
    beginDataDirMove()
    const relaunch = vi.fn(async () => {})
    await relaunchAfterDataDirMove("D:/Library", relaunch)
    expect(relaunch).toHaveBeenCalled()
    expect(getDataDirMoveActive()).toBe(true)
    expect(getDataDirMoveRestartNeeded()).toBe(false)
  })

  it("endDataDirMove clears the restart notice", () => {
    markDataDirMoveRestartNeeded("D:/Library")
    endDataDirMove()
    expect(getDataDirMoveRestartNeeded()).toBe(false)
    expect(getDataDirMoveProgress()).toBeNull()
  })

  it("uses the default begin message", () => {
    beginDataDirMove()
    expect(getDataDirMoveProgress()?.message).toBe("Preparing to move library…")
  })
})

describe("rejoinDataDirMove", () => {
  /** Host fakes; the move runs until the test calls `end()`. */
  function fakeHost(moving = true) {
    const state = { moving, failNext: false }
    return {
      state,
      end: () => {
        state.moving = false
      },
      isMoving: vi.fn(async () => {
        if (state.failNext) {
          state.failNext = false
          throw new Error("ipc")
        }
        return state.moving
      }),
      dataDirPath: vi.fn(async () => "E:/Library"),
      relaunch: vi.fn(async () => {}),
      onError: vi.fn(),
      pollMs: 1,
    }
  }

  it("does nothing when no move is running", async () => {
    const host = fakeHost(false)
    await rejoinDataDirMove(host)
    expect(getDataDirMoveActive()).toBe(false)
    expect(host.relaunch).not.toHaveBeenCalled()
  })

  it("puts the overlay back and restarts once a move that is still running ends", async () => {
    const host = fakeHost()
    const done = rejoinDataDirMove(host)
    await vi.waitFor(() => expect(getDataDirMoveActive()).toBe(true))
    updateDataDirMove({ stage: "copying", message: "c", current: 1, total: 2 })
    expect(host.relaunch).not.toHaveBeenCalled()
    host.end()
    await done
    expect(host.relaunch).toHaveBeenCalledTimes(1)
    expect(host.onError).not.toHaveBeenCalled()
  })

  it("closes the overlay and reports the error when the move failed", async () => {
    const host = fakeHost()
    const done = rejoinDataDirMove(host)
    await vi.waitFor(() => expect(getDataDirMoveActive()).toBe(true))
    host.end()
    // The last event lands just after the flag clears.
    updateDataDirMove({
      stage: "error",
      message: "Not enough space",
      current: 0,
      total: 0,
    })
    await done
    expect(getDataDirMoveActive()).toBe(false)
    expect(host.onError).toHaveBeenCalledWith("Not enough space")
    expect(host.relaunch).not.toHaveBeenCalled()
  })

  it("keeps waiting through a failed check instead of restarting mid-move", async () => {
    const host = fakeHost()
    const done = rejoinDataDirMove(host)
    await vi.waitFor(() => expect(getDataDirMoveActive()).toBe(true))
    host.state.failNext = true
    await vi.waitFor(() => expect(host.state.failNext).toBe(false))
    expect(host.relaunch).not.toHaveBeenCalled()
    host.end()
    await done
    expect(host.relaunch).toHaveBeenCalledTimes(1)
  })

  it("shows the restart notice when the restart itself fails", async () => {
    const host = fakeHost()
    host.relaunch.mockRejectedValueOnce(new Error("spawn failed"))
    const done = rejoinDataDirMove(host)
    await vi.waitFor(() => expect(getDataDirMoveActive()).toBe(true))
    host.end()
    await done
    expect(getDataDirMoveRestartNeeded()).toBe(true)
    expect(getDataDirMoveProgress()?.message).toContain("E:/Library")
  })

  it("leaves a move this window started alone", async () => {
    beginDataDirMove("Pausing queue…")
    const host = fakeHost()
    await rejoinDataDirMove(host)
    expect(host.isMoving).toHaveBeenCalledTimes(1)
    expect(getDataDirMoveProgress()?.message).toBe("Pausing queue…")
  })

  it("stops quietly once cancelled", async () => {
    let cancelled = false
    const host = fakeHost()
    const done = rejoinDataDirMove({ ...host, isCancelled: () => cancelled })
    await vi.waitFor(() => expect(getDataDirMoveActive()).toBe(true))
    cancelled = true
    await done
    host.end()
    expect(host.relaunch).not.toHaveBeenCalled()
  })
})
