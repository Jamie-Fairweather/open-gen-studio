/** @vitest-environment jsdom */
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { renderToString } from "react-dom/server"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"

const win = vi.hoisted(() => {
  let resizedCb: (() => void) | null = null
  return {
    isMaximized: vi.fn(async () => false),
    unmaximize: vi.fn(async () => {}),
    maximize: vi.fn(async () => {}),
    setFullscreen: vi.fn(async () => {}),
    minimize: vi.fn(async () => {}),
    toggleMaximize: vi.fn(async () => {}),
    close: vi.fn(async () => {}),
    onResized: vi.fn(async (cb: () => void) => {
      resizedCb = cb
      return () => {
        resizedCb = null
      }
    }),
    emitResized: () => resizedCb?.(),
  }
})

const isTauri = vi.hoisted(() => vi.fn(() => false))
const showSnapLayouts = vi.hoisted(() => vi.fn(async () => {}))
const notifyError = vi.hoisted(() => vi.fn())

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

const getCurrentWindow = vi.hoisted(() => vi.fn(() => win))

vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow }))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({ isTauri, showSnapLayouts })
})

vi.mock("@/lib/notify", () => ({
  notifyError,
  notify: vi.fn(),
  notifySuccess: vi.fn(),
  notifyInfo: vi.fn(),
  notifyProgress: vi.fn(),
  notifyDismiss: vi.fn(),
}))

import { beginDataDirMove, endDataDirMove } from "@/lib/data-dir-move"
import {
  resetTitlebarFullscreenForTests,
  SNAP_LAYOUTS_HOVER_MS,
  Titlebar,
} from "./titlebar"

/** A promise the test settles by hand, to hold a window call mid-flight. */
function deferred() {
  let resolve!: () => void
  const promise = new Promise<void>((r) => {
    resolve = r
  })
  return { promise, resolve }
}

function pressF11() {
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "F11", bubbles: true })
  )
}

describe("Titlebar", () => {
  beforeEach(() => {
    resetTitlebarFullscreenForTests()
    endDataDirMove()
    isTauri.mockReset().mockReturnValue(false)
    showSnapLayouts.mockReset().mockResolvedValue(undefined)
    notifyError.mockReset()
    vi.mocked(notifyHostError).mockClear()
    win.isMaximized.mockReset().mockResolvedValue(false)
    win.unmaximize.mockReset().mockResolvedValue(undefined)
    win.maximize.mockReset().mockResolvedValue(undefined)
    win.setFullscreen.mockReset().mockResolvedValue(undefined)
    win.minimize.mockReset().mockResolvedValue(undefined)
    win.toggleMaximize.mockReset().mockResolvedValue(undefined)
    win.close.mockReset().mockResolvedValue(undefined)
    win.onResized.mockClear()
  })

  it("uses the SSR fullscreen snapshot", () => {
    const html = renderToString(<Titlebar />)
    expect(html).toContain("Fullscreen")
  })

  it("renders slots and window controls without Tauri hydrate", async () => {
    const user = userEvent.setup()
    render(
      <Titlebar leading={<span>Lead</span>} trailing={<span>Trail</span>}>
        <span>Center</span>
      </Titlebar>
    )
    expect(screen.getByText("Lead")).toBeInTheDocument()
    expect(screen.getByText("Center")).toBeInTheDocument()
    expect(screen.getByText("Trail")).toBeInTheDocument()
    expect(win.onResized).not.toHaveBeenCalled()

    await user.click(screen.getByRole("button", { name: "Minimize" }))
    expect(win.minimize).toHaveBeenCalled()
    await user.click(screen.getByRole("button", { name: "Maximize" }))
    expect(win.toggleMaximize).toHaveBeenCalled()
    await user.click(screen.getByRole("button", { name: "Close" }))
    expect(win.close).toHaveBeenCalled()
  })

  it("says why when Minimize fails", async () => {
    const user = userEvent.setup()
    render(<Titlebar />)
    win.minimize.mockRejectedValueOnce(new Error("denied"))
    await user.click(screen.getByRole("button", { name: "Minimize" }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("denied"),
        "Couldn't minimize the window"
      )
    )
  })

  it("blocks close while a data folder move is in progress", async () => {
    const user = userEvent.setup()
    beginDataDirMove("Moving…")
    render(<Titlebar />)
    await user.click(screen.getByRole("button", { name: "Close" }))
    expect(win.close).not.toHaveBeenCalled()
    expect(notifyError).toHaveBeenCalledWith(
      "Wait for the data folder move to finish before closing.",
      "Can't close yet"
    )
    endDataDirMove()
  })

  it("shows Restore or Maximize as the window is resized in and out of maximize", async () => {
    isTauri.mockReturnValue(true)
    win.isMaximized.mockResolvedValue(true)

    render(<Titlebar />)
    await waitFor(() => expect(win.onResized).toHaveBeenCalled())
    expect(
      await screen.findByRole("button", { name: "Restore" })
    ).toBeInTheDocument()

    win.isMaximized.mockResolvedValue(false)
    act(() => win.emitResized())
    expect(
      await screen.findByRole("button", { name: "Maximize" })
    ).toBeInTheDocument()
  })

  it("fullscreen from a maximized window unmaximizes first, and leaving it maximizes again", async () => {
    const user = userEvent.setup()
    isTauri.mockReturnValue(true)
    win.isMaximized.mockResolvedValue(true)
    render(<Titlebar />)
    await screen.findByRole("button", { name: "Restore" })

    await user.click(screen.getByRole("button", { name: "Fullscreen" }))
    await waitFor(() => expect(win.setFullscreen).toHaveBeenCalledWith(true))
    // Maximized + fullscreen leaves a taskbar gap, so it unmaximizes first.
    expect(win.unmaximize.mock.invocationCallOrder[0]).toBeLessThan(
      win.setFullscreen.mock.invocationCallOrder[0]!
    )
    // Both the Fullscreen button and the maximize caption now leave fullscreen.
    await waitFor(() =>
      expect(
        screen.getAllByRole("button", { name: "Exit fullscreen" })
      ).toHaveLength(2)
    )

    await user.click(
      screen.getAllByRole("button", { name: "Exit fullscreen" })[1]!
    )
    await waitFor(() => expect(win.setFullscreen).toHaveBeenCalledWith(false))
    await waitFor(() => expect(win.maximize).toHaveBeenCalledTimes(1))
    expect(
      await screen.findByRole("button", { name: "Fullscreen" })
    ).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Restore" })).toBeInTheDocument()
  })

  it("can't drag the window by its titlebar while fullscreen", async () => {
    const user = userEvent.setup()
    isTauri.mockReturnValue(true)
    render(<Titlebar />)
    expect(
      document.querySelectorAll('[data-tauri-drag-region="true"]').length
    ).toBeGreaterThan(0)

    await user.click(screen.getByRole("button", { name: "Fullscreen" }))
    await waitFor(() =>
      expect(
        screen.getAllByRole("button", { name: "Exit fullscreen" })
      ).toHaveLength(2)
    )
    // Explicitly false: Tauri and the app-region CSS both need it.
    expect(
      document.querySelectorAll('[data-tauri-drag-region="false"]').length
    ).toBeGreaterThan(0)
    expect(
      document.querySelectorAll('[data-tauri-drag-region="true"]')
    ).toHaveLength(0)
  })

  it("F11 enters and leaves fullscreen, and a window that wasn't maximized isn't maximized after", async () => {
    isTauri.mockReturnValue(true)
    render(<Titlebar />)
    await waitFor(() => expect(win.onResized).toHaveBeenCalled())

    await act(async () => {
      pressF11()
    })
    await waitFor(() => expect(win.setFullscreen).toHaveBeenCalledWith(true))
    await waitFor(() =>
      expect(
        screen.getAllByRole("button", { name: "Exit fullscreen" })
      ).toHaveLength(2)
    )

    await act(async () => {
      pressF11()
    })
    await waitFor(() => expect(win.setFullscreen).toHaveBeenCalledWith(false))
    expect(
      await screen.findByRole("button", { name: "Fullscreen" })
    ).toBeInTheDocument()
    expect(win.unmaximize).not.toHaveBeenCalled()
    expect(win.maximize).not.toHaveBeenCalled()
  })

  it("Escape doesn't toggle fullscreen; only F11 does", async () => {
    isTauri.mockReturnValue(true)
    render(<Titlebar />)
    await waitFor(() => expect(win.onResized).toHaveBeenCalled())
    await act(async () => {
      window.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true })
      )
    })
    expect(win.setFullscreen).not.toHaveBeenCalled()
  })

  it("a fullscreen change that fails says why and leaves the window as it was", async () => {
    const user = userEvent.setup()
    isTauri.mockReturnValue(true)
    render(<Titlebar />)

    win.setFullscreen.mockRejectedValueOnce(new Error("fs"))
    await user.click(screen.getByRole("button", { name: "Fullscreen" }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("fs"),
        "Couldn't change full screen"
      )
    )
    expect(screen.getByRole("button", { name: "Fullscreen" })).toBeEnabled()
    expect(screen.queryByRole("button", { name: "Exit fullscreen" })).toBeNull()

    // A rejection that isn't an Error is explained the same way.
    win.setFullscreen.mockRejectedValueOnce("x")
    await user.click(screen.getByRole("button", { name: "Fullscreen" }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("x"),
        "Couldn't change full screen"
      )
    )
    expect(screen.queryByRole("button", { name: "Exit fullscreen" })).toBeNull()
  })

  it("ignores a second F11 while the first toggle is still under way", async () => {
    isTauri.mockReturnValue(true)
    win.isMaximized.mockResolvedValue(true)
    const held = deferred()
    win.setFullscreen.mockImplementationOnce(() => held.promise)

    render(<Titlebar />)
    await waitFor(() => expect(win.onResized).toHaveBeenCalled())
    win.isMaximized.mockClear()

    await act(async () => {
      pressF11()
    })
    await waitFor(() => expect(win.setFullscreen).toHaveBeenCalledWith(true))
    // The second press lands while the window is unmaximized but not yet fullscreen.
    win.isMaximized.mockResolvedValue(false)
    await act(async () => {
      pressF11()
    })
    await act(async () => {
      held.resolve()
    })
    await waitFor(() =>
      expect(
        screen.getAllByRole("button", { name: "Exit fullscreen" }).length
      ).toBe(2)
    )
    expect(win.setFullscreen).toHaveBeenCalledTimes(1)
    expect(win.isMaximized).toHaveBeenCalledTimes(1)

    // The maximize memory survived: leaving fullscreen maximizes again.
    await act(async () => {
      pressF11()
    })
    await waitFor(() => expect(win.setFullscreen).toHaveBeenCalledWith(false))
    await waitFor(() => expect(win.maximize).toHaveBeenCalledTimes(1))
  })

  it("restores maximize when a different titlebar exits fullscreen", async () => {
    const user = userEvent.setup()
    isTauri.mockReturnValue(true)
    win.isMaximized.mockResolvedValue(true)

    // E.g. fullscreen entered on the first-run overlay, left from the studio.
    const first = render(<Titlebar />)
    await user.click(screen.getByRole("button", { name: "Fullscreen" }))
    await waitFor(() => expect(win.unmaximize).toHaveBeenCalled())
    await waitFor(() =>
      expect(
        screen.getAllByRole("button", { name: "Exit fullscreen" }).length
      ).toBe(2)
    )
    first.unmount()

    render(<Titlebar />)
    await user.click(
      screen.getAllByRole("button", { name: "Exit fullscreen" })[0]!
    )
    await waitFor(() => expect(win.setFullscreen).toHaveBeenCalledWith(false))
    await waitFor(() => expect(win.maximize).toHaveBeenCalledTimes(1))
  })

  it("opens Snap Layouts when the mouse rests on maximize", async () => {
    vi.useFakeTimers()
    try {
      isTauri.mockReturnValue(true)
      render(<Titlebar />)
      const maximize = screen.getByRole("button", { name: "Maximize" })

      // Passing over the button is not resting on it.
      fireEvent.pointerEnter(maximize, { pointerType: "mouse" })
      act(() => {
        vi.advanceTimersByTime(SNAP_LAYOUTS_HOVER_MS - 1)
      })
      fireEvent.pointerLeave(maximize, { pointerType: "mouse" })
      act(() => {
        vi.advanceTimersByTime(SNAP_LAYOUTS_HOVER_MS)
      })
      expect(showSnapLayouts).not.toHaveBeenCalled()

      // Clicking maximizes instead.
      fireEvent.pointerEnter(maximize, { pointerType: "mouse" })
      fireEvent.pointerDown(maximize, { pointerType: "mouse" })
      act(() => {
        vi.advanceTimersByTime(SNAP_LAYOUTS_HOVER_MS)
      })
      expect(showSnapLayouts).not.toHaveBeenCalled()

      // Touch has no hover.
      fireEvent.pointerEnter(maximize, { pointerType: "touch" })
      act(() => {
        vi.advanceTimersByTime(SNAP_LAYOUTS_HOVER_MS)
      })
      expect(showSnapLayouts).not.toHaveBeenCalled()

      showSnapLayouts.mockRejectedValueOnce(new Error("no flyout"))
      fireEvent.pointerEnter(maximize, { pointerType: "mouse" })
      act(() => {
        vi.advanceTimersByTime(SNAP_LAYOUTS_HOVER_MS)
      })
      expect(showSnapLayouts).toHaveBeenCalledTimes(1)
      // A failure only means no flyout: nothing is shown to the user.
      await act(async () => {})
      expect(notifyError).not.toHaveBeenCalled()
      expect(notifyHostError).not.toHaveBeenCalled()
    } finally {
      vi.useRealTimers()
    }
  })

  it("lets the next toggle run after one that fails to reach the window", async () => {
    const user = userEvent.setup()
    render(<Titlebar />)
    // E.g. no Tauri window in a plain browser: the guard must not stay stuck.
    getCurrentWindow.mockImplementationOnce(() => {
      throw new Error("no window")
    })
    await user.click(screen.getByRole("button", { name: "Fullscreen" }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("no window"),
        "Couldn't change full screen"
      )
    )

    await user.click(screen.getByRole("button", { name: "Fullscreen" }))
    await waitFor(() => expect(win.setFullscreen).toHaveBeenCalledWith(true))
  })

  it("drops Snap Layouts when fullscreen starts during the wait", async () => {
    vi.useFakeTimers()
    try {
      isTauri.mockReturnValue(true)
      render(<Titlebar />)
      fireEvent.pointerEnter(screen.getByRole("button", { name: "Maximize" }), {
        pointerType: "mouse",
      })
      await act(async () => {
        pressF11()
        await vi.advanceTimersByTimeAsync(SNAP_LAYOUTS_HOVER_MS)
      })
      expect(win.setFullscreen).toHaveBeenCalledWith(true)
      expect(showSnapLayouts).not.toHaveBeenCalled()
    } finally {
      vi.useRealTimers()
    }
  })

  it("never asks for Snap Layouts outside the desktop app", () => {
    vi.useFakeTimers()
    try {
      render(<Titlebar />)
      const maximize = screen.getByRole("button", { name: "Maximize" })
      fireEvent.pointerEnter(maximize, { pointerType: "mouse" })
      act(() => {
        vi.advanceTimersByTime(SNAP_LAYOUTS_HOVER_MS)
      })
      expect(showSnapLayouts).not.toHaveBeenCalled()
    } finally {
      vi.useRealTimers()
    }
  })
})
