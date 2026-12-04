/** @vitest-environment jsdom */
import { act, renderHook } from "@testing-library/react"
import { afterEach, describe, expect, it, vi } from "vitest"

const setNarrowWindow = vi.hoisted(() => vi.fn())

vi.mock("@/components/studio/store", () => ({
  useStudioStore: <T,>(pick: (s: { setNarrowWindow: () => void }) => T) =>
    pick({ setNarrowWindow }),
}))

import { useRailsFitWindow } from "./use-rails-fit-window"

/** A `matchMedia` whose single answer the test flips. */
function stubMatchMedia(initial: boolean) {
  const listeners = new Set<() => void>()
  const queries: string[] = []
  const mql = {
    matches: initial,
    addEventListener: (_type: string, cb: () => void) => listeners.add(cb),
    removeEventListener: (_type: string, cb: () => void) =>
      listeners.delete(cb),
  }
  const original = window.matchMedia
  window.matchMedia = vi.fn((query: string) => {
    queries.push(query)
    return mql as unknown as MediaQueryList
  })
  return {
    queries,
    resize(narrow: boolean) {
      mql.matches = narrow
      listeners.forEach((cb) => cb())
    },
    restore() {
      window.matchMedia = original
    },
  }
}

describe("useRailsFitWindow", () => {
  let media: ReturnType<typeof stubMatchMedia> | null = null

  afterEach(() => {
    media?.restore()
    media = null
    setNarrowWindow.mockReset()
  })

  it("tells the store when the window narrows below two rails and widens again", () => {
    media = stubMatchMedia(false)
    renderHook(() => useRailsFitWindow())
    expect(media.queries).toContain("(max-width: 1023px)")
    expect(setNarrowWindow).toHaveBeenLastCalledWith(false)

    act(() => media!.resize(true))
    expect(setNarrowWindow).toHaveBeenLastCalledWith(true)

    act(() => media!.resize(false))
    expect(setNarrowWindow).toHaveBeenLastCalledWith(false)
  })
})
