import { afterEach, describe, expect, it, vi } from "vitest"
import {
  createDownloadSpeedTracker,
  SPEED_IDLE_MS,
  SPEED_MIN_MS,
  STALL_MS,
} from "./download-speed"

afterEach(() => {
  vi.restoreAllMocks()
})

describe("createDownloadSpeedTracker", () => {
  it("tracks EMA speed, resets on done, and ignores finished totals", () => {
    const onSpeed = vi.fn()
    const t = createDownloadSpeedTracker(onSpeed)
    let now = 0
    vi.spyOn(performance, "now").mockImplementation(() => now)

    t.update({ status: "downloading", downloaded: 0, total: null, url: "a" })
    t.update({ status: "downloading", downloaded: 100, total: 50, url: "a" })
    expect(onSpeed).not.toHaveBeenCalled()

    now = 0
    t.update({
      status: "downloading",
      downloaded: 0,
      total: 1_000_000,
      url: "a",
    })
    now = SPEED_MIN_MS - 1
    t.update({
      status: "downloading",
      downloaded: 10_000,
      total: 1_000_000,
      url: "a",
    })
    expect(onSpeed).not.toHaveBeenCalled()

    now = SPEED_MIN_MS
    t.update({
      status: "downloading",
      downloaded: 50_000,
      total: 1_000_000,
      url: "a",
    })
    expect(onSpeed).toHaveBeenCalled()
    expect(t.getEmaSpeed()).toBeGreaterThan(0)

    const first = onSpeed.mock.calls.at(-1)![0] as number
    now = SPEED_MIN_MS + 100
    t.update({
      status: "downloading",
      downloaded: 50_100,
      total: 1_000_000,
      url: "a",
    })
    // tiny delta should not republish
    expect(onSpeed.mock.calls.at(-1)![0]).toBe(first)

    t.update({
      status: "downloading",
      downloaded: 0,
      total: 1_000_000,
      url: "b",
    })
    now = SPEED_MIN_MS * 2
    t.update({
      status: "downloading",
      downloaded: 80_000,
      total: 1_000_000,
      url: "b",
    })
    expect(t.getEmaSpeed()).toBeGreaterThan(0)

    t.update({
      status: "done",
      downloaded: 1_000_000,
      total: 1_000_000,
      url: "b",
    })
    expect(t.getEmaSpeed()).toBe(0)
    expect(onSpeed).toHaveBeenLastCalledWith(0)
  })

  it("drops stale samples outside the window and descending bytes", () => {
    const onSpeed = vi.fn()
    const t = createDownloadSpeedTracker(onSpeed)
    let now = 0
    vi.spyOn(performance, "now").mockImplementation(() => now)

    // descending bytes while both samples stay in the window
    t.update({ status: "downloading", downloaded: 1000, total: 1e9, url: "a" })
    now = 100
    t.update({ status: "downloading", downloaded: 500, total: 1e9, url: "a" })

    // stale sample outside SPEED_WINDOW_MS
    now = 0
    t.update({ status: "downloading", downloaded: 0, total: 1e9, url: "c" })
    now = 25_000
    t.update({
      status: "downloading",
      downloaded: 10_000,
      total: 1e9,
      url: "c",
    })
    now = 25_000 + SPEED_MIN_MS
    t.update({
      status: "downloading",
      downloaded: 50_000,
      total: 1e9,
      url: "c",
    })
    expect(onSpeed).toHaveBeenCalled()
  })

  it("lets the speed fall, then reads stalled, while no bytes arrive (INSTALL-22)", () => {
    const onSpeed = vi.fn()
    const onStalled = vi.fn()
    const t = createDownloadSpeedTracker(onSpeed, onStalled)
    let now = 0
    vi.spyOn(performance, "now").mockImplementation(() => now)
    const at = (ms: number, bytes: number) => {
      now = ms
      t.update({
        status: "downloading",
        downloaded: bytes,
        total: 1e9,
        url: "a",
      })
    }

    // 1 MB/s for 10 s.
    for (let s = 0; s <= 10; s++) at(s * 1000, s * 1_000_000)
    const steady = t.getEmaSpeed()
    expect(steady).toBeCloseTo(1_000_000, -4)

    // Bytes stop. Just after the last event nothing changes.
    now = 10_000 + SPEED_IDLE_MS - 1
    t.tick()
    expect(t.getEmaSpeed()).toBe(steady)

    // A few seconds on, the speed has dropped without any new event.
    now = 15_000
    t.tick()
    expect(t.getEmaSpeed()).toBeLessThan(steady)
    expect(t.getEmaSpeed()).toBeGreaterThan(0)
    expect(t.isStalled()).toBe(false)

    // Long enough and it is stalled: no speed, so no ETA.
    now = 10_000 + STALL_MS
    t.tick()
    expect(t.isStalled()).toBe(true)
    expect(t.getEmaSpeed()).toBe(0)
    expect(onSpeed).toHaveBeenLastCalledWith(0)
    expect(onStalled).toHaveBeenLastCalledWith(true)

    // Bytes again: no longer stalled.
    at(now + 500, 11_000_000)
    expect(t.isStalled()).toBe(false)
    expect(onStalled).toHaveBeenLastCalledWith(false)
  })

  it("never reads stalled when no transfer is running", () => {
    const onStalled = vi.fn()
    const t = createDownloadSpeedTracker(() => {}, onStalled)
    let now = 0
    vi.spyOn(performance, "now").mockImplementation(() => now)
    now = STALL_MS * 3
    t.tick()
    t.update({ status: "downloading", downloaded: 5, total: 100, url: "a" })
    t.update({ status: "paused", downloaded: 5, total: 100, url: "a" })
    now = STALL_MS * 10
    t.tick()
    expect(t.isStalled()).toBe(false)
    expect(onStalled).not.toHaveBeenCalled()
  })
})
