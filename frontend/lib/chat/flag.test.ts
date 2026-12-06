/** @vitest-environment jsdom */
import { afterEach, describe, expect, it, vi } from "vitest"
import { memoryStorage, throwingStorage } from "@/test/memory-storage"
import { CHAT_ENABLED, CHAT_FLAG_KEY, chatEnabled } from "./flag"

describe("chatEnabled", () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it("ships off", () => {
    vi.stubGlobal("localStorage", memoryStorage())
    expect(CHAT_ENABLED).toBe(false)
    expect(chatEnabled()).toBe(false)
  })

  it("turns on only for ogs.chat=1", () => {
    const storage = memoryStorage()
    vi.stubGlobal("localStorage", storage)
    storage.setItem(CHAT_FLAG_KEY, "1")
    expect(chatEnabled()).toBe(true)
    storage.setItem(CHAT_FLAG_KEY, "0")
    expect(chatEnabled()).toBe(false)
    storage.setItem(CHAT_FLAG_KEY, "true")
    expect(chatEnabled()).toBe(false)
  })

  it("counts storage that throws, or none at all, as off", () => {
    vi.stubGlobal("localStorage", throwingStorage())
    expect(chatEnabled()).toBe(false)
    vi.stubGlobal("localStorage", undefined)
    expect(chatEnabled()).toBe(false)
  })

  it("is off while prerendering, without touching storage", () => {
    const storage = memoryStorage()
    storage.setItem(CHAT_FLAG_KEY, "1")
    vi.stubGlobal("localStorage", storage)
    vi.stubGlobal("window", undefined)
    expect(chatEnabled()).toBe(false)
    expect(storage.getItem).not.toHaveBeenCalled()
  })
})
