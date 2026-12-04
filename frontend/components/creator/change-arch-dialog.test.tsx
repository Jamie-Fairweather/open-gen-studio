/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { ChangeArchDialog } from "./change-arch-dialog"

describe("ChangeArchDialog", () => {
  it("stays closed with no pending arch", () => {
    render(
      <ChangeArchDialog
        nextArchLabel={null}
        onConfirm={vi.fn()}
        onClose={vi.fn()}
      />
    )
    expect(screen.queryByText(/Change model family/)).toBeNull()
  })

  it("names the arch and confirms the switch, or keeps the current one", async () => {
    const onConfirm = vi.fn()
    const onClose = vi.fn()
    render(
      <ChangeArchDialog
        nextArchLabel="SDXL"
        onConfirm={onConfirm}
        onClose={onClose}
      />
    )
    expect(
      await screen.findByText("Change model family to SDXL?")
    ).toBeInTheDocument()
    expect(screen.getByText(/model URLs you entered/)).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Keep current" }))
    expect(onConfirm).not.toHaveBeenCalled()
    expect(onClose).toHaveBeenCalledTimes(1)

    await userEvent.click(
      screen.getByRole("button", { name: "Change and clear URLs" })
    )
    expect(onConfirm).toHaveBeenCalledTimes(1)
  })
})
