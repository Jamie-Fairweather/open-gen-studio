/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { CHAT_FLAG_KEY } from "@/lib/chat/flag"
import { memoryStorage, throwingStorage } from "@/test/memory-storage"
import {
  CHAT_TAB,
  MEDIA_TABS,
  SETTINGS_TAB,
  STUDIO_TABS,
  UTILITY_TABS,
  tabFromPath,
  titlebarTabs,
} from "./studio-tabs"

describe("studio-tabs", () => {
  let storage: ReturnType<typeof memoryStorage>

  beforeEach(() => {
    storage = memoryStorage()
    vi.stubGlobal("localStorage", storage)
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it("shows only the media kinds that can generate", () => {
    // Video and Audio stay hidden until a Blueprint of that kind can run.
    expect(MEDIA_TABS.map((tab) => tab.id)).toEqual(["image"])
    expect(UTILITY_TABS.length).toBe(3)
    expect(SETTINGS_TAB.id).toBe("settings")
    // Chat is listed for its label even while its flag hides it.
    expect(STUDIO_TABS.map((tab) => tab.id)).toEqual([
      "chat",
      "image",
      "tools",
      "creator",
      "downloads",
      "settings",
    ])
  })

  it("maps path segments to tabs, landing anything without a tab on Image", () => {
    expect(tabFromPath("/")).toBe("image")
    expect(tabFromPath("/image")).toBe("image")
    expect(tabFromPath("/creator")).toBe("creator")
    expect(tabFromPath("/downloads")).toBe("downloads")
    expect(tabFromPath("/tools")).toBe("tools")
    expect(tabFromPath("/tools/image-to-prompt")).toBe("tools")
    expect(tabFromPath("/settings")).toBe("settings")
    expect(tabFromPath("/video")).toBe("image")
    expect(tabFromPath("/audio/x")).toBe("image")
    expect(tabFromPath("/nope")).toBe("image")
  })

  it("keeps the Studio nav as it was before Chat: no Chat tab in it", () => {
    const studio = titlebarTabs("studio")
    expect(studio.pages).toEqual(MEDIA_TABS)
    expect(studio.pages.map((tab) => tab.id)).not.toContain(CHAT_TAB.id)
    expect(studio.utility.map((tab) => tab.id)).toEqual([
      "tools",
      "creator",
      "downloads",
    ])
  })

  it("shows a Chat item and only the shared icons in Chat mode", () => {
    const chat = titlebarTabs("chat")
    // The Chat item is the way back from Downloads or Settings, which keep Chat mode.
    expect(chat.pages).toEqual([CHAT_TAB])
    expect(chat.utility.map((tab) => tab.id)).toEqual(["downloads"])
  })

  it("lands /chat on Image with the flag off", () => {
    expect(tabFromPath("/chat", false)).toBe("image")
  })

  it("routes /chat to Chat with the flag on", () => {
    expect(tabFromPath("/chat", true)).toBe("chat")
    // The default route stays Studio's; the saved start mode picks the page at launch.
    expect(tabFromPath("/", true)).toBe("image")
  })

  it("routes /chat to Chat in a shipped build, with no override set", () => {
    expect(storage.getItem(CHAT_FLAG_KEY)).toBeNull()
    expect(tabFromPath("/chat")).toBe("chat")
    expect(tabFromPath("/")).toBe("image")
    // Storage that throws doesn't matter: Chat is on in the build itself.
    vi.stubGlobal("localStorage", throwingStorage())
    expect(tabFromPath("/chat")).toBe("chat")
  })
})
