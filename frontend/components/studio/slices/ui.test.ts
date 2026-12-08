import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { bindStudioRouter } from "../studio-router"

const host = vi.hoisted(() => ({
  setSetting: vi.fn(async () => {}),
}))
const push = vi.fn()

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

import { createTestStudioStore } from "@/test/create-test-store"

beforeEach(() => {
  vi.clearAllMocks()
  vi.useFakeTimers()
  bindStudioRouter({ push })
})

afterEach(() => vi.useRealTimers())

describe("createUiSlice", () => {
  it("switching tab goes through the app's router", () => {
    const store = createTestStudioStore()
    store.getState().navigateTab("video")
    expect(push).toHaveBeenCalledWith("/video")
  })

  it("follows the route: the mode and the last Studio page come from the page", () => {
    const store = createTestStudioStore()
    const s = () => store.getState()
    expect(s().appMode).toBe("studio")
    expect(s().lastStudioPath).toBe("/image")

    s().followRoute("tools", "/tools/prompt-enhancer")
    expect(s()).toMatchObject({
      studioTab: "tools",
      appMode: "studio",
      lastStudioPath: "/tools/prompt-enhancer",
    })

    // A hand-off into Chat (or the toggle) switches the mode; Studio's page is kept.
    s().followRoute("chat", "/chat")
    expect(s()).toMatchObject({
      studioTab: "chat",
      appMode: "chat",
      lastStudioPath: "/tools/prompt-enhancer",
    })

    // Downloads and Settings belong to both modes: the mode stays Chat.
    s().followRoute("settings", "/settings")
    expect(s()).toMatchObject({ studioTab: "settings", appMode: "chat" })
    s().followRoute("downloads", "/downloads")
    expect(s().appMode).toBe("chat")

    // "Open in Image mode" from Chat lands in Studio.
    s().followRoute("image", "/image")
    expect(s()).toMatchObject({ appMode: "studio", lastStudioPath: "/image" })
    s().followRoute("settings", "/settings")
    expect(s().appMode).toBe("studio")
    expect(s().lastStudioPath).toBe("/image")
  })

  it("remembers the mode for the next launch once startup has read the settings", async () => {
    const store = createTestStudioStore()
    const s = () => store.getState()
    const lastModes = () =>
      host.setSetting.mock.calls.filter(
        ([key]: unknown[]) => key === "ui_last_mode"
      )
    // The page the app opens on first is not where the user was: nothing saved.
    s().followRoute("chat", "/chat")
    expect(lastModes()).toEqual([])

    store.setState({ sessionLoaded: true })
    s().followRoute("image", "/image")
    expect(lastModes()).toEqual([["ui_last_mode", "studio"]])
    // Another page of the same mode, or a page both modes share: no change to save.
    s().followRoute("tools", "/tools")
    s().followRoute("settings", "/settings")
    expect(lastModes()).toHaveLength(1)
    s().followRoute("chat", "/chat")
    expect(lastModes().at(-1)).toEqual(["ui_last_mode", "chat"])

    host.setSetting.mockRejectedValueOnce(new Error("disk"))
    s().followRoute("image", "/image")
    await vi.runAllTimersAsync()
    expect(s().appMode).toBe("studio")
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
    expect(store.getState().toolsHandoff).toEqual({ prompt: "hi" })
    expect(s.consumeToolsHandoff()).toEqual({ prompt: "hi" })
    expect(store.getState().toolsHandoff).toBeNull()
    expect(store.getState().consumeToolsHandoff()).toBeNull()
  })

  it("opening a tool goes to its page and hands it the prompt or image", () => {
    const store = createTestStudioStore()
    const s = store.getState()
    s.openImageToPrompt({ prompt: "a" })
    expect(push).toHaveBeenCalledWith("/tools/image-to-prompt")

    s.openPromptEnhancer({ prompt: "enhance me" })
    expect(push).toHaveBeenLastCalledWith("/tools/prompt-enhancer")
    expect(store.getState().promptEnhance.input).toBe("enhance me")

    s.openPromptEnhancer({ imagePath: "/x.png" })
    expect(store.getState().toolsHandoff).toEqual({ imagePath: "/x.png" })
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
    expect(host.setSetting).toHaveBeenNthCalledWith(2, "ui_first_run_v1", "")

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
