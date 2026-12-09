/** @vitest-environment jsdom */
import { afterEach, describe, expect, it, vi } from "vitest"
import { memoryStorage, throwingStorage } from "@/test/memory-storage"
import { CHAT_ENABLED, CHAT_FLAG_KEY, chatEnabled, chatOverride } from "./flag"

describe("chatEnabled", () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it("ships on for everyone, with no override set", () => {
    vi.stubGlobal("localStorage", memoryStorage())
    expect(CHAT_ENABLED).toBe(true)
    expect(chatEnabled()).toBe(true)
  })

  it("stays on whatever storage says, even when it throws or is missing", () => {
    const storage = memoryStorage()
    storage.setItem(CHAT_FLAG_KEY, "0")
    vi.stubGlobal("localStorage", storage)
    expect(chatEnabled()).toBe(true)
    vi.stubGlobal("localStorage", throwingStorage())
    expect(chatEnabled()).toBe(true)
    vi.stubGlobal("localStorage", undefined)
    expect(chatEnabled()).toBe(true)
  })
})

describe("chatOverride", () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it("turns on only for ogs.chat=1", () => {
    const storage = memoryStorage()
    vi.stubGlobal("localStorage", storage)
    expect(chatOverride()).toBe(false)
    storage.setItem(CHAT_FLAG_KEY, "1")
    expect(chatOverride()).toBe(true)
    storage.setItem(CHAT_FLAG_KEY, "0")
    expect(chatOverride()).toBe(false)
    storage.setItem(CHAT_FLAG_KEY, "true")
    expect(chatOverride()).toBe(false)
  })

  it("counts storage that throws, or none at all, as off", () => {
    vi.stubGlobal("localStorage", throwingStorage())
    expect(chatOverride()).toBe(false)
    vi.stubGlobal("localStorage", undefined)
    expect(chatOverride()).toBe(false)
  })

  it("is off while prerendering, without touching storage", () => {
    const storage = memoryStorage()
    storage.setItem(CHAT_FLAG_KEY, "1")
    vi.stubGlobal("localStorage", storage)
    vi.stubGlobal("window", undefined)
    expect(chatOverride()).toBe(false)
    expect(storage.getItem).not.toHaveBeenCalled()
  })
})
