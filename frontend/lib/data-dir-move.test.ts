import { afterEach, describe, expect, it, vi } from "vitest"
import {
  beginDataDirMove,
  endDataDirMove,
  getDataDirMoveActive,
  getDataDirMoveProgress,
  getDataDirMoveRestartNeeded,
  markDataDirMoveRestartNeeded,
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
      stage: "moving",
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
      stage: "moving",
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
