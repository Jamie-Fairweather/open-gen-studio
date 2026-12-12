/** @vitest-environment jsdom */
import type React from "react"
import { act, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { renderToString } from "react-dom/server"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

const host = vi.hoisted(() => {
  let progressHandler: ((p: unknown) => void) | null = null
  let closeHandler: ((m: string) => void) | null = null
  return {
    isTauri: vi.fn(() => true),
    onDataDirProgress: vi.fn(async (handler: (p: unknown) => void) => {
      progressHandler = handler
      return () => {
        progressHandler = null
      }
    }),
    onDataDirCloseBlocked: vi.fn(async (handler: (m: string) => void) => {
      closeHandler = handler
      return () => {
        closeHandler = null
      }
    }),
    isDataDirMoving: vi.fn(async () => false),
    getDataDirInfo: vi.fn(async () => ({ path: "D:/Library" })),
    relaunchApp: vi.fn(async () => {}),
    emitProgress: (p: unknown) => progressHandler?.(p),
    emitCloseBlocked: (m: string) => closeHandler?.(m),
  }
})

const notifyError = vi.hoisted(() => vi.fn())

vi.mock("@/lib/host", () => ({
  isTauri: () => host.isTauri(),
  onDataDirProgress: (...a: unknown[]) =>
    host.onDataDirProgress(...(a as [never])),
  onDataDirCloseBlocked: (...a: unknown[]) =>
    host.onDataDirCloseBlocked(...(a as [never])),
  isDataDirMoving: () => host.isDataDirMoving(),
  getDataDirInfo: () => host.getDataDirInfo(),
  relaunchApp: () => host.relaunchApp(),
}))

vi.mock("@/lib/notify", () => ({
  notifyError,
}))

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/components/shell/titlebar", () => ({
  Titlebar: ({ leading }: { leading?: React.ReactNode }) => (
    <div data-testid="titlebar">{leading}</div>
  ),
}))

const win = vi.hoisted(() => ({ close: vi.fn(async () => {}) }))

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => win,
}))

import {
  beginDataDirMove,
  endDataDirMove,
  markDataDirMoveRestartNeeded,
  updateDataDirMove,
} from "@/lib/data-dir-move"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { DataDirMoveOverlay } from "./data-dir-move-overlay"

describe("DataDirMoveOverlay", () => {
  beforeEach(() => {
    endDataDirMove()
    vi.clearAllMocks()
    host.isTauri.mockReturnValue(true)
    host.isDataDirMoving.mockResolvedValue(false)
  })

  afterEach(() => {
    endDataDirMove()
  })

  it("renders nothing, on the server or in the app, while no move is running", () => {
    expect(renderToString(<DataDirMoveOverlay />)).toBe("")
    const { container } = render(<DataDirMoveOverlay />)
    expect(container.firstChild).toBeNull()
  })

  it("shows progress and listens for host events while active", async () => {
    beginDataDirMove("Preparing…")
    render(<DataDirMoveOverlay />)

    expect(
      screen.getByRole("alertdialog", { name: "Moving data folder" })
    ).toBeInTheDocument()
    expect(screen.getByText("Moving your library")).toBeInTheDocument()
    expect(screen.getByText("Preparing…")).toBeInTheDocument()

    await waitFor(() => {
      expect(host.onDataDirProgress).toHaveBeenCalled()
      expect(host.onDataDirCloseBlocked).toHaveBeenCalled()
    })

    act(() => {
      host.emitProgress({
        stage: "copying",
        message: "Copying models…",
        current: 512 * 1024 ** 2,
        total: 2 * 1024 ** 3,
      })
    })
    expect(screen.getByText(/Copying models…/)).toBeInTheDocument()
    expect(screen.getByText(/\(512\.0 MB of 2\.00 GB\)/)).toBeInTheDocument()
    expect(screen.getByRole("progressbar")).toHaveAttribute(
      "aria-valuenow",
      "25"
    )

    act(() => {
      host.emitCloseBlocked("Wait for the data folder move to finish.")
    })
    expect(notifyError).toHaveBeenCalledWith(
      "Wait for the data folder move to finish.",
      "Can't close yet"
    )
  })

  it("puts the overlay back after a webview reload mid-move", async () => {
    host.isDataDirMoving.mockResolvedValue(true)
    render(<DataDirMoveOverlay />)
    expect(
      await screen.findByRole("alertdialog", { name: "Moving data folder" })
    ).toBeInTheDocument()
    expect(host.isDataDirMoving).toHaveBeenCalled()
    act(() => {
      host.emitProgress({
        stage: "copying",
        message: "Copying models…",
        current: 1,
        total: 4,
      })
    })
    expect(screen.getByText(/Copying models…/)).toBeInTheDocument()
  })

  it("makes the studio inert and takes focus during a move, then gives both back", () => {
    render(
      <>
        <button type="button">Generate</button>
        <DataDirMoveOverlay />
      </>
    )
    const generate = screen.getByRole("button", { name: "Generate" })
    generate.focus()

    act(() => beginDataDirMove())
    const dialog = screen.getByRole("alertdialog", {
      name: "Moving data folder",
    })
    expect(dialog).toHaveAttribute("aria-modal", "true")
    expect(generate).toHaveAttribute("inert")
    expect(dialog).toHaveFocus()

    act(() => endDataDirMove())
    expect(generate).not.toHaveAttribute("inert")
    expect(generate).toHaveFocus()
  })

  it("stays hidden on mount when no move is running", async () => {
    const { container } = render(<DataDirMoveOverlay />)
    await waitFor(() => expect(host.isDataDirMoving).toHaveBeenCalled())
    expect(container.firstChild).toBeNull()
  })

  it("shows a close button when the restart after a move failed", async () => {
    beginDataDirMove()
    render(<DataDirMoveOverlay />)
    act(() => {
      markDataDirMoveRestartNeeded("D:/Library")
    })
    expect(screen.getByText("Restart to finish")).toBeInTheDocument()
    expect(screen.getByText(/D:\/Library/)).toBeInTheDocument()
    expect(screen.queryByRole("progressbar")).toBeNull()
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Close Open Gen Studio" }))
    expect(win.close).toHaveBeenCalled()
  })

  it("says why when Close Open Gen Studio fails", async () => {
    win.close.mockRejectedValueOnce(new Error("denied"))
    beginDataDirMove()
    render(<DataDirMoveOverlay />)
    act(() => {
      markDataDirMoveRestartNeeded("D:/Library")
    })
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Close Open Gen Studio" }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("denied"),
        "Couldn't close the window"
      )
    )
  })

  it("pulses while a stage has nothing to count yet", () => {
    beginDataDirMove()
    render(<DataDirMoveOverlay />)
    expect(screen.getByRole("progressbar")).not.toHaveAttribute("aria-valuenow")
  })

  it("unsubscribes on unmount and ignores late events", async () => {
    beginDataDirMove()
    const { unmount } = render(<DataDirMoveOverlay />)
    await waitFor(() => expect(host.onDataDirProgress).toHaveBeenCalled())

    unmount()
    act(() => {
      host.emitProgress({
        stage: "copying",
        message: "late",
        current: 1,
        total: 1,
      })
      host.emitCloseBlocked("late close")
    })
    expect(notifyError).not.toHaveBeenCalled()
  })

  it("skips host listeners outside Tauri", () => {
    host.isTauri.mockReturnValue(false)
    beginDataDirMove()
    render(<DataDirMoveOverlay />)
    expect(host.onDataDirProgress).not.toHaveBeenCalled()
    expect(screen.getByText("Moving your library")).toBeInTheDocument()
  })

  it("falls back when progress is cleared mid-move", () => {
    beginDataDirMove()
    const { rerender } = render(<DataDirMoveOverlay />)
    act(() => {
      updateDataDirMove({
        stage: "copying",
        message: "Copying…",
        current: 1,
        total: 2,
      })
    })
    // Force a null progress while still active via internal update path
    // (active stays true; message falls back).
    act(() => {
      beginDataDirMove()
    })
    rerender(<DataDirMoveOverlay />)
    expect(screen.getByRole("progressbar")).toBeInTheDocument()
  })
})
