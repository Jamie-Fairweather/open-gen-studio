import { act, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import { toastManager, ToastProvider } from "./toast"

describe("toast actions", () => {
  it("renders each action as a button under the text and runs it on click", async () => {
    const user = userEvent.setup()
    const openLogs = vi.fn()
    const copy = vi.fn()
    render(<ToastProvider>{null}</ToastProvider>)

    act(() => {
      toastManager.add({
        id: "err",
        title: "Your GPU ran out of memory",
        description: "Try a smaller image size.",
        type: "error",
        data: {
          actions: [
            { label: "Open logs", onClick: openLogs },
            { label: "Copy diagnostics", onClick: copy },
          ],
        },
      })
    })

    expect(await screen.findByText("Your GPU ran out of memory")).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Copy diagnostics" }))
    expect(copy).toHaveBeenCalledTimes(1)
    await user.click(screen.getByRole("button", { name: "Open logs" }))
    expect(openLogs).toHaveBeenCalledTimes(1)
    // Clicking an action leaves the toast up.
    expect(screen.getByText("Your GPU ran out of memory")).toBeTruthy()
    act(() => toastManager.close("err"))
  })
})
