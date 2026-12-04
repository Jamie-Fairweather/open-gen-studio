/** @vitest-environment jsdom */
import { act, render, screen, waitFor } from "@testing-library/react"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

const store = vi.hoisted(() => ({
  startupHydrated: false,
  blueprintsLoaded: true,
  onboardingCoverReady: false,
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
  it("waits for onboarding cover when first-run is required", () => {
    expect(
      canDismissStartupOverlay({
        startupHydrated: true,
        blueprintsLoaded: true,
        onboardingCoverReady: false,
        firstRunComplete: false,
        needsOnboarding: true,
        tauri: true,
      })
    ).toBe(false)
    expect(
      canDismissStartupOverlay({
        startupHydrated: true,
        blueprintsLoaded: true,
        onboardingCoverReady: true,
        firstRunComplete: false,
        needsOnboarding: true,
        tauri: true,
      })
    ).toBe(true)
  })

  it("dismisses after hydrate when onboarding is not needed", () => {
    expect(
      canDismissStartupOverlay({
        startupHydrated: true,
        blueprintsLoaded: true,
        onboardingCoverReady: false,
        firstRunComplete: true,
        needsOnboarding: false,
        tauri: true,
      })
    ).toBe(true)
  })

  it("keeps covering until the first-run flag has been read", () => {
    expect(
      canDismissStartupOverlay({
        startupHydrated: true,
        blueprintsLoaded: true,
        onboardingCoverReady: false,
        firstRunComplete: null,
        needsOnboarding: false,
        tauri: true,
      })
    ).toBe(false)
  })

  it("keeps covering while the blueprint catalog is still loading", () => {
    expect(
      canDismissStartupOverlay({
        startupHydrated: true,
        blueprintsLoaded: false,
        onboardingCoverReady: false,
        firstRunComplete: false,
        needsOnboarding: true,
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
        needsOnboarding: false,
        tauri: true,
      })
    ).toBe(true)
    expect(
      canForceDismissStartupOverlay({
        firstRunComplete: null,
        needsOnboarding: false,
        tauri: true,
      })
    ).toBe(false)
    expect(
      canForceDismissStartupOverlay({
        firstRunComplete: false,
        needsOnboarding: true,
        tauri: true,
      })
    ).toBe(false)
    expect(
      canForceDismissStartupOverlay({
        firstRunComplete: null,
        needsOnboarding: false,
        tauri: false,
      })
    ).toBe(true)
  })
})

describe("StartupOverlay", () => {
  beforeEach(() => {
    store.startupHydrated = false
    store.blueprintsLoaded = true
    store.onboardingCoverReady = false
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

  it("stays up until onboarding cover is ready when setup is required", async () => {
    store.firstRunComplete = false
    store.startupHydrated = true
    store.onboardingCoverReady = false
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

    store.onboardingCoverReady = true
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
        store.onboardingCoverReady = false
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
