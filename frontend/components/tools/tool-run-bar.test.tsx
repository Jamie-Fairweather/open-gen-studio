import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { ToolRunBar } from "./tool-run-bar"

describe("ToolRunBar", () => {
  it("idle / busy / error states", async () => {
    const user = userEvent.setup()
    const onRun = vi.fn()
    const onCancel = vi.fn()
    const { rerender } = render(
      <ToolRunBar
        label="Go"
        busy={false}
        cancelling={false}
        disabled={false}
        status={null}
        error={null}
        onRun={onRun}
        onCancel={onCancel}
      />
    )
    expect(screen.queryByRole("button", { name: /Cancel/i })).toBeNull()
    await user.click(screen.getByRole("button", { name: /Go/i }))
    expect(onRun).toHaveBeenCalled()

    rerender(
      <ToolRunBar
        label="Go"
        busy
        cancelling={false}
        disabled={false}
        status="Working"
        error="boom"
        onRun={onRun}
        onCancel={onCancel}
      />
    )
    expect(screen.getByText("Working")).toBeTruthy()
    expect(screen.getByText("boom")).toBeTruthy()
    await user.click(screen.getByRole("button", { name: /Cancel/i }))
    expect(onCancel).toHaveBeenCalled()
  })

  it("offers Cancel as soon as a run starts, and only once", () => {
    const { rerender } = render(
      <ToolRunBar
        label="Go"
        busy
        cancelling={false}
        disabled={false}
        status="Queued…"
        error={null}
        onRun={() => {}}
        onCancel={() => {}}
      />
    )
    const cancel = screen.getByRole("button", { name: /Cancel/i })
    expect((cancel as HTMLButtonElement).disabled).toBe(false)
    rerender(
      <ToolRunBar
        label="Go"
        busy
        cancelling
        disabled={false}
        status="Cancelling…"
        error={null}
        onRun={() => {}}
        onCancel={() => {}}
      />
    )
    expect(
      (screen.getByRole("button", { name: /Cancel/i }) as HTMLButtonElement)
        .disabled
    ).toBe(true)
  })
})
