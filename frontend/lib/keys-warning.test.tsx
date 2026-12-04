/** @vitest-environment jsdom */
import { act, render, screen } from "@testing-library/react"
import { hydrateRoot } from "react-dom/client"
import { renderToString } from "react-dom/server"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import {
  dismissKeysWarning,
  KEYS_WARNING_DISMISS,
  resetKeysWarningForTests,
  useKeysWarningDismissed,
} from "./keys-warning"

/** In-memory localStorage (Node's own global can shadow jsdom's with a stub). */
function memoryStorage() {
  const items = new Map<string, string>()
  return {
    getItem: vi.fn((key: string) => items.get(key) ?? null),
    setItem: vi.fn((key: string, value: string) => {
      items.set(key, value)
    }),
    removeItem: vi.fn((key: string) => {
      items.delete(key)
    }),
  }
}

let storage: ReturnType<typeof memoryStorage>

function Probe() {
  return <p>{useKeysWarningDismissed() ? "hidden" : "shown"}</p>
}

beforeEach(() => {
  storage = memoryStorage()
  vi.stubGlobal("localStorage", storage)
})

afterEach(() => {
  resetKeysWarningForTests()
  vi.unstubAllGlobals()
})

describe("useKeysWarningDismissed", () => {
  it("hydrates without a mismatch, then reads the saved answer", async () => {
    // The prerendered HTML can't know what this browser saved.
    const html = renderToString(<Probe />)
    expect(html).toContain("hidden")

    const container = document.createElement("div")
    container.innerHTML = html
    document.body.append(container)
    const onRecoverableError = vi.fn()
    await act(async () => {
      hydrateRoot(container, <Probe />, { onRecoverableError })
    })
    expect(onRecoverableError).not.toHaveBeenCalled()
    // Nothing saved: after hydration the warning shows.
    expect(container.textContent).toBe("shown")
    container.remove()
  })

  it("remembers a dismissal and updates every reader", () => {
    render(<Probe />)
    expect(screen.getByText("shown")).toBeInTheDocument()
    act(() => dismissKeysWarning())
    expect(screen.getByText("hidden")).toBeInTheDocument()
    expect(storage.setItem).toHaveBeenCalledWith(KEYS_WARNING_DISMISS, "1")
  })

  it("still hides the warning for this session when storage is blocked", () => {
    storage.setItem.mockImplementation(() => {
      throw new Error("blocked")
    })
    render(<Probe />)
    act(() => dismissKeysWarning())
    expect(screen.getByText("hidden")).toBeInTheDocument()
  })

  it("shows the warning when storage can't be read", () => {
    storage.getItem.mockImplementation(() => {
      throw new Error("blocked")
    })
    render(<Probe />)
    expect(screen.getByText("shown")).toBeInTheDocument()
  })
})
