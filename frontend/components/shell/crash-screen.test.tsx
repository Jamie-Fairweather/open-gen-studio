/** @vitest-environment jsdom */
import { fireEvent, render, screen } from "@testing-library/react"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

vi.mock("@/components/shell/titlebar", () => ({
  Titlebar: ({ leading }: { leading?: React.ReactNode }) => (
    <div data-testid="titlebar">{leading}</div>
  ),
}))

import { CrashScreen } from "./crash-screen"

describe("CrashScreen", () => {
  const reload = vi.fn()

  beforeEach(() => {
    reload.mockReset()
    vi.spyOn(console, "error").mockImplementation(() => {})
    vi.stubGlobal("location", { ...window.location, reload })
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  it("covers the window with a titlebar, the error text and Reload", () => {
    const error = Object.assign(new Error("Cannot read 'seed' of undefined"), {
      digest: "abc123",
    })
    const { container } = render(<CrashScreen error={error} />)

    // The titlebar sits at the top of a full-window cover.
    const cover = container.firstElementChild!
    expect(cover).toHaveClass("fixed", "inset-0", "z-(--z-crash)")
    expect(cover.firstElementChild).toBe(screen.getByTestId("titlebar"))

    // The message is an alert (selectable via the global rule) with the full error text.
    const alert = screen.getByRole("alert")
    expect(alert).toHaveTextContent("Something went wrong")
    expect(alert).toHaveTextContent("Cannot read 'seed' of undefined")
    expect(alert).toHaveTextContent("Digest: abc123")
    expect(console.error).toHaveBeenCalledWith("[crash]", error)

    fireEvent.click(screen.getByRole("button", { name: /Reload/ }))
    expect(reload).toHaveBeenCalledTimes(1)
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull()
  })

  it("offers Try again when the boundary can retry", () => {
    const retry = vi.fn()
    render(<CrashScreen error={new Error("boom")} onRetry={retry} />)
    fireEvent.click(screen.getByRole("button", { name: "Try again" }))
    expect(retry).toHaveBeenCalledTimes(1)
    expect(reload).not.toHaveBeenCalled()
  })

  it("fills only the page area in the panel variant, keeping the studio titlebar", () => {
    render(<CrashScreen error={new Error("page broke")} variant="panel" />)
    expect(screen.queryByTestId("titlebar")).toBeNull()
    expect(screen.getByRole("alert")).toHaveTextContent("This page hit")
    expect(screen.getByRole("button", { name: /Reload/ })).toBeInTheDocument()
  })
})
