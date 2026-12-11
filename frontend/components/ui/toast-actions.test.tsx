import { act, render, screen, waitFor } from "@testing-library/react"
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
            { label: "Copy diagnostics", onClick: copy, keepOpen: true },
          ],
        },
      })
    })

    expect(await screen.findByText("Your GPU ran out of memory")).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Copy diagnostics" }))
    expect(copy).toHaveBeenCalledTimes(1)
    // A keepOpen action leaves the toast up, so another can be pressed after it.
    expect(screen.getByText("Your GPU ran out of memory")).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Open logs" }))
    expect(openLogs).toHaveBeenCalledTimes(1)
    // Any other action closes the toast once it has run.
    await waitFor(() =>
      expect(screen.queryByText("Your GPU ran out of memory")).toBeNull()
    )
  })

  it("closes the toast after its main button runs", async () => {
    const user = userEvent.setup()
    const undo = vi.fn()
    render(<ToastProvider>{null}</ToastProvider>)

    act(() => {
      toastManager.add({
        id: "deleted",
        title: "Deleted 2 images",
        actionProps: { children: "Undo", onClick: undo },
      })
    })

    expect(await screen.findByText("Deleted 2 images")).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Undo" }))
    expect(undo).toHaveBeenCalledTimes(1)
    await waitFor(() =>
      expect(screen.queryByText("Deleted 2 images")).toBeNull()
    )
  })
})
