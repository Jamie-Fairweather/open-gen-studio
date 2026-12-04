/** @vitest-environment jsdom */
import { readFileSync } from "node:fs"
import { join } from "node:path"
import { act, renderHook } from "@testing-library/react"
import { renderToString } from "react-dom/server"
import { afterEach, describe, expect, it, vi } from "vitest"
import {
  BREAKPOINTS,
  getMediaQuerySnapshot,
  subscribeMediaQuery,
  useIsMobile,
  useMediaQuery,
} from "./use-media-query"

type Mql = {
  matches: boolean
  media: string
  addEventListener: (type: string, cb: () => void) => void
  removeEventListener: (type: string, cb: () => void) => void
}

function stubMatchMedia(initial = false) {
  const listeners = new Set<() => void>()
  const mql: Mql = {
    matches: initial,
    media: "",
    addEventListener: (_t, cb) => {
      listeners.add(cb)
    },
    removeEventListener: (_t, cb) => {
      listeners.delete(cb)
    },
  }
  window.matchMedia = vi.fn((query: string) => {
    mql.media = query
    return mql as MediaQueryList
  })
  return {
    mql,
    setMatches(next: boolean) {
      mql.matches = next
      listeners.forEach((cb) => cb())
    },
  }
}

describe("useMediaQuery", () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it("parses breakpoint strings, objects, and raw queries", () => {
    const { mql } = stubMatchMedia(true)
    const cases: Array<[Parameters<typeof useMediaQuery>[0], string]> = [
      ["md", "(min-width: 768px)"],
      ["max-md", "(max-width: 767px)"],
      ["md:max-xl", "(min-width: 768px) and (max-width: 1279px)"],
      ["md:unknown", "(min-width: 768px)"],
      ["max-unknown", "max-unknown"],
      ["(orientation: portrait)", "(orientation: portrait)"],
      ["not-a-bp", "not-a-bp"],
      [{}, "(min-width: 0px)"],
      [{ min: "lg" }, "(min-width: 1024px)"],
      [{ max: 900 }, "(max-width: 899px)"],
      [
        { min: 100, max: "xl", pointer: "coarse" },
        "(min-width: 100px) and (max-width: 1279px) and (pointer: coarse)",
      ],
      [{ pointer: "fine" }, "(pointer: fine)"],
    ]

    for (const [query, expected] of cases) {
      const { unmount } = renderHook(() => useMediaQuery(query))
      expect(mql.media).toBe(expected)
      expect(renderHook(() => useMediaQuery(query)).result.current).toBe(true)
      unmount()
    }
  })

  it("subscribes to changes and supports useIsMobile", () => {
    const { setMatches } = stubMatchMedia(false)
    const { result } = renderHook(() => useIsMobile())
    expect(result.current).toBe(false)
    act(() => setMatches(true))
    expect(result.current).toBe(true)
  })

  it("flips at the same widths as Tailwind's breakpoint classes", () => {
    const root = process.cwd()
    const theme = readFileSync(
      join(root, "node_modules/tailwindcss/theme.css"),
      "utf8"
    )
    const tailwind = Object.fromEntries(
      [...theme.matchAll(/--breakpoint-([\w-]+):\s*([\d.]+)rem;/g)].map(
        ([, name, rem]) => [name, Number(rem) * 16]
      )
    )
    expect(BREAKPOINTS).toEqual(tailwind)
    // The app doesn't move them in its own theme, or the table would be stale.
    const globals = readFileSync(join(root, "frontend/app/globals.css"), "utf8")
    expect(globals).not.toMatch(/--breakpoint-/)
  })

  it("uses getServerSnapshot during SSR", () => {
    stubMatchMedia(true)
    function Probe() {
      return <>{String(useMediaQuery("md"))}</>
    }
    expect(renderToString(<Probe />)).toBe("false")
  })

  it("subscribe and getSnapshot no-op when window is undefined", () => {
    const prev = globalThis.window
    // @ts-expect-error — exercise SSR branch
    delete globalThis.window
    try {
      const unsub = subscribeMediaQuery("(min-width: 768px)", () => {})
      unsub()
      expect(getMediaQuerySnapshot("(min-width: 768px)")).toBe(false)
    } finally {
      globalThis.window = prev
    }
  })
})
