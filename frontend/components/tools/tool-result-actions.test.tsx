import { beforeEach, describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen, waitFor } from "@testing-library/react"

const notifySuccess = vi.fn()
const notifyError = vi.fn()

vi.mock("@/lib/notify", () => ({
  notifySuccess: (...a: Parameters<typeof notifySuccess>) =>
    notifySuccess(...a),
  notifyError: (...a: Parameters<typeof notifyError>) => notifyError(...a),
}))

import { COPY_REFUSED_MESSAGE } from "@/lib/clipboard"
import { ToolResultActions } from "./tool-result-actions"

function setClipboard(value: unknown) {
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value,
  })
}

function renderActions(onUse = vi.fn()) {
  render(
    <ToolResultActions
      copyText="hi"
      copyDisabled={false}
      useInStudioDisabled={false}
      onUseInStudio={onUse}
    />
  )
  return onUse
}

describe("ToolResultActions", () => {
  beforeEach(() => {
    notifySuccess.mockReset()
    notifyError.mockReset()
  })

  it("copies and sends to studio", async () => {
    const writeText = vi.fn(async () => {})
    setClipboard({ writeText })
    const onUse = renderActions()
    fireEvent.click(screen.getByRole("button", { name: /Copy/i }))
    await waitFor(() => expect(notifySuccess).toHaveBeenCalledWith("Copied"))
    expect(writeText).toHaveBeenCalledWith("hi")
    expect(notifyError).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole("button", { name: /Use in Studio/i }))
    expect(onUse).toHaveBeenCalled()
  })

  it("says the copy failed instead of Copied when the clipboard refuses", async () => {
    setClipboard({
      writeText: async () => {
        throw new Error("Document is not focused.")
      },
    })
    renderActions()
    fireEvent.click(screen.getByRole("button", { name: /Copy/i }))
    await waitFor(() =>
      // Plain words, not the browser's "Document is not focused."
      expect(notifyError).toHaveBeenCalledWith(
        COPY_REFUSED_MESSAGE,
        "Could not copy"
      )
    )
    expect(notifySuccess).not.toHaveBeenCalled()
  })

  it("says the copy failed when there is no clipboard at all", async () => {
    setClipboard(undefined)
    renderActions()
    fireEvent.click(screen.getByRole("button", { name: /Copy/i }))
    await waitFor(() => expect(notifyError).toHaveBeenCalled())
    expect(notifyError.mock.calls[0]?.[1]).toBe("Could not copy")
    expect(notifySuccess).not.toHaveBeenCalled()
  })
})
