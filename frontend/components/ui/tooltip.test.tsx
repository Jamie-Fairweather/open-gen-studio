/** @vitest-environment jsdom */
import { fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import { Button } from "./button"
import { TooltipProvider, WithTooltip } from "./tooltip"

function renderWithTooltip(ui: React.ReactElement) {
  return render(<TooltipProvider delay={0}>{ui}</TooltipProvider>)
}

describe("WithTooltip on a disabled Button", () => {
  it("keeps the button hoverable and focusable, so the reason still shows", async () => {
    const user = userEvent.setup()
    const onClick = vi.fn()
    renderWithTooltip(
      <WithTooltip label="Downloading — see Downloads">
        <Button disabled aria-label="Download" onClick={onClick}>
          D
        </Button>
      </WithTooltip>
    )
    const button = screen.getByRole("button", { name: "Download" })
    // Not the native attribute: that takes away hover and focus, and the tooltip with them.
    expect(button).not.toHaveAttribute("disabled")
    expect(button).toHaveAttribute("aria-disabled", "true")
    expect(button).toHaveAttribute("data-disabled")

    await user.tab()
    expect(button).toHaveFocus()
    expect(
      await screen.findByText("Downloading — see Downloads")
    ).toBeInTheDocument()

    await user.click(button)
    await user.keyboard("{Enter}")
    await user.keyboard(" ")
    expect(onClick).not.toHaveBeenCalled()
  })

  it("shows the tooltip on hover", async () => {
    const user = userEvent.setup()
    renderWithTooltip(
      <WithTooltip label="Queued in Downloads">
        <Button disabled>Queued</Button>
      </WithTooltip>
    )
    await user.hover(screen.getByRole("button", { name: "Queued" }))
    expect(await screen.findByText("Queued in Downloads")).toBeInTheDocument()
  })

  it("does not submit its form while disabled", () => {
    const onSubmit = vi.fn((e: React.FormEvent) => e.preventDefault())
    renderWithTooltip(
      <form onSubmit={onSubmit}>
        <WithTooltip label="Fill in a name first">
          <Button type="submit" disabled>
            Save
          </Button>
        </WithTooltip>
      </form>
    )
    fireEvent.click(screen.getByRole("button", { name: "Save" }))
    expect(onSubmit).not.toHaveBeenCalled()
  })

  it("acts normally once enabled", async () => {
    const user = userEvent.setup()
    const onClick = vi.fn()
    renderWithTooltip(
      <WithTooltip label="Install">
        <Button onClick={onClick}>Install</Button>
      </WithTooltip>
    )
    const button = screen.getByRole("button", { name: "Install" })
    expect(button).not.toHaveAttribute("aria-disabled")
    await user.click(button)
    expect(onClick).toHaveBeenCalledTimes(1)
  })
})

describe("Button without a tooltip", () => {
  it("keeps the native disabled attribute", () => {
    render(<Button disabled>Plain</Button>)
    expect(screen.getByRole("button", { name: "Plain" })).toBeDisabled()
  })

  it("keeps native disabled while loading, even when asked to stay focusable", () => {
    render(
      <Button loading focusableWhenDisabled>
        Busy
      </Button>
    )
    expect(screen.getByRole("button")).toBeDisabled()
  })
})
