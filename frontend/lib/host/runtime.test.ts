/**
 * @vitest-environment jsdom
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  openExternalUrl: vi.fn(async () => {}),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))

import { isTauri, openExternalUrl } from "./runtime"

beforeEach(() => {
  vi.clearAllMocks()
  delete (window as Window & { __TAURI__?: unknown }).__TAURI__
  delete (window as Window & { __TAURI_INTERNALS__?: unknown })
    .__TAURI_INTERNALS__
})

afterEach(() => {
  delete (window as Window & { __TAURI__?: unknown }).__TAURI__
  delete (window as Window & { __TAURI_INTERNALS__?: unknown })
    .__TAURI_INTERNALS__
})

describe("isTauri", () => {
  it("detects Tauri globals on window", () => {
    expect(isTauri()).toBe(false)
    ;(window as Window & { __TAURI__?: unknown }).__TAURI__ = {}
    expect(isTauri()).toBe(true)
    delete (window as Window & { __TAURI__?: unknown }).__TAURI__
    ;(
      window as Window & { __TAURI_INTERNALS__?: unknown }
    ).__TAURI_INTERNALS__ = {}
    expect(isTauri()).toBe(true)
  })
})

describe("openExternalUrl", () => {
  it("opens a link in a new browser tab on the web, and through the host in the app", async () => {
    const open = vi.spyOn(window, "open").mockImplementation(() => null)
    await openExternalUrl("https://example.com")
    expect(open).toHaveBeenCalledWith(
      "https://example.com",
      "_blank",
      "noopener,noreferrer"
    )
    expect(commands.openExternalUrl).not.toHaveBeenCalled()

    ;(window as Window & { __TAURI__?: unknown }).__TAURI__ = {}
    await openExternalUrl("https://tauri.dev")
    expect(commands.openExternalUrl).toHaveBeenCalledWith("https://tauri.dev")
    open.mockRestore()
  })
})
