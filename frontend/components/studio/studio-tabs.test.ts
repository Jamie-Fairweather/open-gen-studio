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
  navTabs,
  tabFromPath,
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

  it("hides Chat with the flag off: not in the nav, and /chat lands on Image", () => {
    expect(navTabs().map((tab) => tab.id)).toEqual(["image"])
    expect(navTabs(false)).toEqual(MEDIA_TABS)
    expect(tabFromPath("/chat")).toBe("image")
    expect(tabFromPath("/chat", false)).toBe("image")
  })

  it("puts Chat first with the flag on, and routes /chat to it", () => {
    expect(navTabs(true).map((tab) => tab.id)).toEqual(["chat", "image"])
    expect(navTabs(true)[0]).toBe(CHAT_TAB)
    expect(tabFromPath("/chat", true)).toBe("chat")
    // The default route doesn't change yet.
    expect(tabFromPath("/", true)).toBe("image")
  })

  it("turns Chat on from the ogs.chat localStorage override", () => {
    storage.setItem(CHAT_FLAG_KEY, "1")
    expect(navTabs().map((tab) => tab.id)).toEqual(["chat", "image"])
    expect(tabFromPath("/chat")).toBe("chat")
  })

  it("counts storage that throws as off", () => {
    vi.stubGlobal("localStorage", throwingStorage())
    expect(navTabs().map((tab) => tab.id)).toEqual(["image"])
    expect(tabFromPath("/chat")).toBe("image")
  })
})
