/** @vitest-environment jsdom */
import { act, render, screen, waitFor } from "@testing-library/react"
import { holdExitAnimations } from "@/test/exit-animations"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"

const openExternalUrl = vi.hoisted(() => vi.fn(async () => {}))
const notifyError = vi.hoisted(() => vi.fn())

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({ openExternalUrl })
})

vi.mock("@/lib/notify", () => ({
  notifyError,
  notify: vi.fn(),
  notifySuccess: vi.fn(),
  notifyInfo: vi.fn(),
  notifyProgress: vi.fn(),
  notifyDismiss: vi.fn(),
}))

import { TokenDialog } from "./token-dialog"

describe("TokenDialog", () => {
  beforeEach(() => {
    openExternalUrl.mockReset().mockResolvedValue(undefined)
    notifyError.mockReset()
  })

  it("saves token via button and Enter; skips empty", async () => {
    const user = userEvent.setup()
    const onConfirm = vi.fn(async () => {})
    const onOpenChange = vi.fn()
    render(
      <TokenDialog
        open
        onOpenChange={onOpenChange}
        onConfirm={onConfirm}
        title="Token"
        description="Desc"
        externalUrl="https://example.com"
        externalLabel="Open site"
        tokenLabel="Access token"
        tokenPlaceholder="paste…"
        footerHint="hint"
      />
    )

    const input = screen.getByPlaceholderText("paste…")
    await user.type(input, "{Enter}")
    expect(onConfirm).not.toHaveBeenCalled()

    await user.type(input, "  secret  ")
    await user.keyboard("{Enter}")
    await waitFor(() => expect(onConfirm).toHaveBeenCalledWith("secret"))

    onConfirm.mockClear()
    await user.clear(input)
    await user.type(input, "abc")
    await user.click(screen.getByRole("button", { name: "Save & download" }))
    await waitFor(() => expect(onConfirm).toHaveBeenCalledWith("abc"))
  })

  it("opens external url and reports errors", async () => {
    const user = userEvent.setup()
    render(
      <TokenDialog
        open
        onOpenChange={() => {}}
        onConfirm={async () => {}}
        title="Token"
        description="Desc"
        externalUrl="https://example.com/t"
        externalLabel="Open site"
        tokenLabel="Access token"
        tokenPlaceholder="paste…"
        footerHint="hint"
      />
    )

    await user.click(screen.getByRole("button", { name: /Open site/i }))
    expect(openExternalUrl).toHaveBeenCalledWith("https://example.com/t")

    openExternalUrl.mockRejectedValueOnce(new Error("blocked"))
    await user.click(screen.getByRole("button", { name: /Open site/i }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("blocked"),
        "Could not open browser"
      )
    )

    openExternalUrl.mockRejectedValueOnce("nope")
    await user.click(screen.getByRole("button", { name: /Open site/i }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("nope"),
        "Could not open browser"
      )
    )
  })

  it("shows a refused or failed save next to the field and keeps the dialog", async () => {
    const user = userEvent.setup()
    const onConfirm = vi.fn(async () => {
      throw new Error("Hugging Face did not accept this token.")
    })
    render(
      <TokenDialog
        open
        onOpenChange={() => {}}
        onConfirm={onConfirm}
        title="Token"
        description="Desc"
        externalUrl="https://example.com"
        externalLabel="Open site"
        tokenLabel="Access token"
        tokenPlaceholder="fail-paste…"
        footerHint="hint"
      />
    )
    await user.type(screen.getByPlaceholderText("fail-paste…"), "tok")
    await user.click(screen.getByRole("button", { name: "Save & download" }))
    expect((await screen.findByRole("alert")).textContent).toBe(
      "Hugging Face did not accept this token."
    )
    expect(screen.getByPlaceholderText("fail-paste…")).toHaveAttribute(
      "aria-invalid",
      "true"
    )
    expect(
      screen.getByRole("button", { name: "Save & download" })
    ).toBeEnabled()
    // Editing the token clears the message.
    await user.type(screen.getByPlaceholderText("fail-paste…"), "2")
    expect(screen.queryByRole("alert")).toBeNull()
    expect(notifyError).not.toHaveBeenCalled()
  })

  it("shows Checking… while confirm is in flight", async () => {
    const user = userEvent.setup()
    let resolve!: () => void
    const onConfirm = vi.fn(
      () =>
        new Promise<void>((r) => {
          resolve = r
        })
    )
    render(
      <TokenDialog
        open
        onOpenChange={() => {}}
        onConfirm={onConfirm}
        title="Busy token"
        description="Desc"
        externalUrl="https://example.com"
        externalLabel="Open site"
        tokenLabel="Access token"
        tokenPlaceholder="busy-paste…"
        footerHint="hint"
      />
    )
    await user.type(screen.getByPlaceholderText("busy-paste…"), "tok")
    await user.click(screen.getByRole("button", { name: "Save & download" }))
    expect(screen.getByRole("button", { name: "Checking…" })).toBeDisabled()
    resolve()
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Save & download" })
      ).toBeEnabled()
    )
  })

  it("keeps its content through the close animation and starts empty when reopened", async () => {
    const user = userEvent.setup()
    const animations = holdExitAnimations()
    try {
      const dialog = (open: boolean) => (
        <TokenDialog
          open={open}
          onOpenChange={() => {}}
          onConfirm={async () => {}}
          title="Fresh token"
          description="Desc"
          externalUrl="https://example.com"
          externalLabel="Open site"
          tokenLabel="Access token"
          tokenPlaceholder="fresh-paste…"
          footerHint="hint"
        />
      )
      const { rerender } = render(dialog(true))
      await user.type(screen.getByPlaceholderText("fresh-paste…"), "draft")

      // Closing: the popup fades out with its title and field still in it, not empty.
      rerender(dialog(false))
      expect(screen.getByText("Fresh token")).toBeInTheDocument()
      expect(screen.getByPlaceholderText("fresh-paste…")).toHaveValue("draft")

      await act(() => animations.finish())
      await waitFor(() =>
        expect(screen.queryByText("Fresh token")).not.toBeInTheDocument()
      )

      // A new opening never shows the old draft.
      rerender(dialog(true))
      expect(await screen.findByPlaceholderText("fresh-paste…")).toHaveValue("")
    } finally {
      animations.restore()
    }
  })
})
