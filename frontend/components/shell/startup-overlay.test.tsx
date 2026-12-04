/** @vitest-environment jsdom */
import { act, render, screen, waitFor } from "@testing-library/react"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

const store = vi.hoisted(() => ({
  startupHydrated: false,
  blueprintsLoaded: true,
  firstRunCoverReady: false,
  firstRunComplete: true as boolean | null,
}))

vi.mock("@/components/studio/store", () => ({
  useStudioStore: (sel: (s: typeof store) => unknown) => sel(store),
}))

vi.mock("@/hooks/use-media-query", () => ({
  useMediaQuery: vi.fn(() => false),
}))

vi.mock("@/lib/host", () => ({
  isTauri: vi.fn(() => true),
}))

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    show: vi.fn(async () => {}),
  }),
}))

vi.mock("@/components/shell/titlebar", () => ({
  Titlebar: ({ leading }: { leading?: React.ReactNode }) => (
    <div data-testid="titlebar">{leading}</div>
  ),
}))

import { useMediaQuery } from "@/hooks/use-media-query"
import { isTauri } from "@/lib/host"
import {
  canDismissStartupOverlay,
  canForceDismissStartupOverlay,
  StartupOverlay,
} from "./startup-overlay"

function stubMatchMedia(reduced: boolean) {
  window.matchMedia = vi.fn((query: string) => {
    const matches = reduced && query.includes("prefers-reduced-motion")
    return {
      matches,
      media: query,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
    } as MediaQueryList
  })
}

describe("canDismissStartupOverlay", () => {
  it("waits for first-run cover when first-run is required", () => {
    expect(
      canDismissStartupOverlay({
        startupHydrated: true,
        blueprintsLoaded: true,
        firstRunCoverReady: false,
        firstRunComplete: false,
        needsFirstRun: true,
        tauri: true,
      })
    ).toBe(false)
    expect(
      canDismissStartupOverlay({
        startupHydrated: true,
        blueprintsLoaded: true,
        firstRunCoverReady: true,
        firstRunComplete: false,
        needsFirstRun: true,
        tauri: true,
      })
    ).toBe(true)
  })

  it("dismisses after hydrate when first-run is not needed", () => {
    expect(
      canDismissStartupOverlay({
        startupHydrated: true,
        blueprintsLoaded: true,
        firstRunCoverReady: false,
        firstRunComplete: true,
        needsFirstRun: false,
        tauri: true,
      })
    ).toBe(true)
  })

  it("keeps covering until the first-run flag has been read", () => {
    expect(
      canDismissStartupOverlay({
        startupHydrated: true,
        blueprintsLoaded: true,
        firstRunCoverReady: false,
        firstRunComplete: null,
        needsFirstRun: false,
        tauri: true,
      })
    ).toBe(false)
  })

  it("keeps covering while the blueprint catalog is still loading", () => {
    expect(
      canDismissStartupOverlay({
        startupHydrated: true,
        blueprintsLoaded: false,
        firstRunCoverReady: false,
        firstRunComplete: false,
        needsFirstRun: true,
        tauri: true,
      })
    ).toBe(false)
  })
})

describe("canForceDismissStartupOverlay", () => {
  it("lets the safety timer lift the splash only when setup is known to be done", () => {
    expect(
      canForceDismissStartupOverlay({
        firstRunComplete: true,
        needsFirstRun: false,
        tauri: true,
      })
    ).toBe(true)
    expect(
      canForceDismissStartupOverlay({
        firstRunComplete: null,
        needsFirstRun: false,
        tauri: true,
      })
    ).toBe(false)
    expect(
      canForceDismissStartupOverlay({
        firstRunComplete: false,
        needsFirstRun: true,
        tauri: true,
      })
    ).toBe(false)
    expect(
      canForceDismissStartupOverlay({
        firstRunComplete: null,
        needsFirstRun: false,
        tauri: false,
      })
    ).toBe(true)
  })
})

describe("StartupOverlay", () => {
  beforeEach(() => {
    store.startupHydrated = false
    store.blueprintsLoaded = true
    store.firstRunCoverReady = false
    store.firstRunComplete = true
    vi.mocked(useMediaQuery).mockReturnValue(false)
    vi.mocked(isTauri).mockReturnValue(true)
    stubMatchMedia(false)
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it("keeps a titlebar on top so the window can be moved or closed", () => {
    render(<StartupOverlay />)
    const cover = screen.getByLabelText("Open Gen Studio is starting")
    expect(cover.firstElementChild).toBe(screen.getByTestId("titlebar"))
  })

  it("animates in, ignores duplicate dismiss, then exits", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    const { rerender } = render(<StartupOverlay />)
    expect(
      screen.getByLabelText("Open Gen Studio is starting")
    ).toBeInTheDocument()

    await act(async () => {
      await new Promise((r) => requestAnimationFrame(() => r(null)))
    })

    store.startupHydrated = true
    rerender(<StartupOverlay />)
    store.startupHydrated = true
    rerender(<StartupOverlay />)

    await act(async () => {
      vi.advanceTimersByTime(600)
    })

    await waitFor(
      () => {
        expect(
          screen.queryByLabelText("Open Gen Studio is starting")
        ).toBeNull()
      },
      { timeout: 2000 }
    )
    vi.useRealTimers()
  })

  it("stays up until first-run cover is ready when setup is required", async () => {
    store.firstRunComplete = false
    store.startupHydrated = true
    store.firstRunCoverReady = false
    const { rerender } = render(<StartupOverlay />)
    expect(
      screen.getByLabelText("Open Gen Studio is starting")
    ).toBeInTheDocument()

    await act(async () => {
      await new Promise((r) => setTimeout(r, 600))
    })
    expect(
      screen.getByLabelText("Open Gen Studio is starting")
    ).toBeInTheDocument()

    store.firstRunCoverReady = true
    rerender(<StartupOverlay />)
    await waitFor(() => {
      expect(screen.queryByLabelText("Open Gen Studio is starting")).toBeNull()
    })
  })

  it("never lets the safety timer show the studio while setup is needed or unknown", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      for (const firstRunComplete of [false, null]) {
        store.firstRunComplete = firstRunComplete
        // Slow GPU detection: the setup cover isn't ready yet.
        store.startupHydrated = true
        store.firstRunCoverReady = false
        const { unmount } = render(<StartupOverlay />)
        await act(async () => {
          vi.advanceTimersByTime(25_000)
        })
        expect(
          screen.getByLabelText("Open Gen Studio is starting")
        ).toBeInTheDocument()
        unmount()
      }
    } finally {
      vi.useRealTimers()
    }
  })

  it("still lifts after the safety timer once first-run is known to be done", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      // Hydrate hangs, but setup is done: showing the studio is safe.
      store.firstRunComplete = true
      store.startupHydrated = false
      render(<StartupOverlay />)
      await act(async () => {
        vi.advanceTimersByTime(25_000)
      })
      await waitFor(() => {
        expect(
          screen.queryByLabelText("Open Gen Studio is starting")
        ).toBeNull()
      })
    } finally {
      vi.useRealTimers()
    }
  })

  it("skips exit animation under reduced motion", async () => {
    vi.mocked(useMediaQuery).mockReturnValue(true)
    stubMatchMedia(true)

    store.startupHydrated = true
    render(<StartupOverlay />)
    await waitFor(
      () => {
        expect(
          screen.queryByLabelText("Open Gen Studio is starting")
        ).toBeNull()
      },
      { timeout: 2000 }
    )
  })
})
