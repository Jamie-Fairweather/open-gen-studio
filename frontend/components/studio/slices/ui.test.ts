import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { studioRefs } from "../studio-refs"

const host = vi.hoisted(() => ({
  setSetting: vi.fn(async () => {}),
  gallerySrc: vi.fn((p: string) => `g://${p}`),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

import { createTestStudioStore } from "@/test/create-test-store"

beforeEach(() => {
  vi.clearAllMocks()
  vi.useFakeTimers()
  studioRefs.navigateTab = vi.fn()
  studioRefs.pushPath = vi.fn()
  studioRefs.toolsHandoff = null
})

afterEach(() => vi.useRealTimers())

describe("createUiSlice", () => {
  it("switching tab goes through the app's router", () => {
    const store = createTestStudioStore()
    store.getState().navigateTab("video")
    expect(studioRefs.navigateTab).toHaveBeenCalledWith("video")
  })

  it("opening or closing a rail remembers it for the next launch; a failed save stays quiet", async () => {
    const store = createTestStudioStore()
    const s = store.getState()
    s.setGalleryOpen(true)
    expect(host.setSetting).toHaveBeenLastCalledWith("ui_gallery_open", "1")
    s.setAdvancedOpen(false)
    expect(host.setSetting).toHaveBeenLastCalledWith("ui_advanced_open", "0")

    host.setSetting.mockRejectedValueOnce(new Error("x"))
    s.setGalleryOpen(false)
    await vi.runAllTimersAsync()
    expect(store.getState().galleryOpen).toBe(false)
  })

  it("a hand-off to the tools is read once", () => {
    const store = createTestStudioStore()
    const s = store.getState()
    s.setToolsHandoff({ prompt: "hi" })
    expect(studioRefs.toolsHandoff).toEqual({ prompt: "hi" })
    expect(s.consumeToolsHandoff()).toEqual({ prompt: "hi" })
    expect(store.getState().toolsHandoff).toBeNull()
    expect(store.getState().consumeToolsHandoff()).toBeNull()
  })

  it("opening a tool goes to its page and hands it the prompt or image", () => {
    const store = createTestStudioStore()
    const s = store.getState()
    s.openImageToPrompt({ prompt: "a" })
    expect(studioRefs.pushPath).toHaveBeenCalledWith("/tools/image-to-prompt")

    s.openPromptEnhancer({ prompt: "enhance me" })
    expect(studioRefs.pushPath).toHaveBeenLastCalledWith(
      "/tools/prompt-enhancer"
    )
    expect(store.getState().promptEnhance.input).toBe("enhance me")

    s.openPromptEnhancer({ imagePath: "/x.png" })
    expect(studioRefs.toolsHandoff).toEqual({ imagePath: "/x.png" })
  })

  it("the queued-job chip shows the newest job for two seconds, unless another job replaced it", () => {
    const store = createTestStudioStore()
    const s = store.getState()
    s.acknowledgeQueuedJob("q1")
    expect(store.getState().lastQueuedJobId).toBe("q1")
    s.acknowledgeQueuedJob("q2")
    expect(store.getState().lastQueuedJobId).toBe("q2")
    vi.advanceTimersByTime(2000)
    expect(store.getState().lastQueuedJobId).toBeNull()

    s.acknowledgeQueuedJob("q3")
    store.setState({ lastQueuedJobId: "other" })
    vi.advanceTimersByTime(2000)
    expect(store.getState().lastQueuedJobId).toBe("other")
  })

  it("markFirstRunComplete saves the flag and clears wizard progress", async () => {
    const store = createTestStudioStore()
    const s = store.getState()
    expect(store.getState().firstRunComplete).toBeNull()
    s.setFirstRunComplete(false)
    expect(store.getState().firstRunComplete).toBe(false)

    await s.markFirstRunComplete()
    expect(store.getState().firstRunComplete).toBe(true)
    expect(host.setSetting).toHaveBeenNthCalledWith(
      1,
      "first_run_complete",
      "1"
    )
    expect(host.setSetting).toHaveBeenNthCalledWith(2, "ui_onboarding_v1", "")

    // A failed save still finishes this session.
    host.setSetting.mockRejectedValue(new Error("db locked"))
    s.setFirstRunComplete(false)
    await expect(s.markFirstRunComplete()).resolves.toBeUndefined()
    expect(store.getState().firstRunComplete).toBe(true)
    host.setSetting.mockResolvedValue(undefined)
  })

  it("remembers which rail opened last and tracks a narrow window", () => {
    const store = createTestStudioStore()
    const s = store.getState()
    expect(store.getState().lastRailOpened).toBeNull()
    expect(store.getState().narrowWindow).toBe(false)

    s.setAdvancedOpen(true)
    expect(store.getState().lastRailOpened).toBe("advanced")
    s.setGalleryOpen((open) => !open)
    expect(store.getState().lastRailOpened).toBe("gallery")
    // Closing a rail doesn't change which one was opened last.
    s.setGalleryOpen(false)
    expect(store.getState().lastRailOpened).toBe("gallery")
    // Opening a rail that is already open (but collapsed) brings it to the front.
    s.setAdvancedOpen(true)
    expect(store.getState().lastRailOpened).toBe("advanced")

    s.setNarrowWindow(true)
    expect(store.getState().narrowWindow).toBe(true)
    s.setNarrowWindow(false)
    expect(store.getState().narrowWindow).toBe(false)
  })
})
