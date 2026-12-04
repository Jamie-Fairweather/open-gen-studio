import { describe, expect, it, vi } from "vitest"
import { render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { JobQueueItem } from "@/lib/host"
import {
  ClearQueueDialog,
  clearNeedsConfirm,
  describeClear,
  summarizeClear,
} from "./clear-queue-dialog"

const q = (partial: Partial<JobQueueItem>): JobQueueItem => ({
  jobId: "j1",
  kind: "generate",
  label: "Gen",
  status: "queued",
  stopping: null,
  prompt: null,
  meta: null,
  batch: null,
  ...partial,
})

const running = q({ jobId: "run", status: "running" })
const paused = q({ jobId: "pause", status: "paused" })
const w1 = q({ jobId: "w1" })
const w2 = q({ jobId: "w2" })

describe("clear-queue helpers", () => {
  it("asks first when a started job or more than one waiting job would go", () => {
    expect(clearNeedsConfirm([])).toBe(false)
    expect(clearNeedsConfirm([w1])).toBe(false)
    expect(clearNeedsConfirm([w1, w2])).toBe(true)
    expect(clearNeedsConfirm([running])).toBe(true)
    expect(clearNeedsConfirm([paused, w1])).toBe(true)
  })

  it("says what a full clear cancels", () => {
    expect(summarizeClear([running, w1, w2])).toEqual({
      started: "running",
      waiting: 2,
    })
    expect(describeClear(summarizeClear([running, w1, w2]))).toBe(
      "This stops the running job and cancels 2 waiting jobs."
    )
    expect(describeClear(summarizeClear([running]))).toBe(
      "This stops the running job."
    )
    expect(describeClear(summarizeClear([paused, w1]))).toBe(
      "This cancels the paused job and 1 waiting job."
    )
    expect(describeClear(summarizeClear([paused]))).toBe(
      "This cancels the paused job."
    )
    expect(describeClear(summarizeClear([w1, w2]))).toBe(
      "This cancels 2 waiting jobs."
    )
  })
})

describe("ClearQueueDialog", () => {
  it("offers Clear waiting only when a started job would survive it", async () => {
    const user = userEvent.setup()
    const onClear = vi.fn()
    const onOpenChange = vi.fn()
    render(
      <ClearQueueDialog
        open
        onOpenChange={onOpenChange}
        queue={[running, w1]}
        onClear={onClear}
      />
    )
    const dialog = await screen.findByRole("alertdialog")
    expect(within(dialog).getByText("Clear the queue?")).toBeTruthy()
    await user.click(
      within(dialog).getByRole("button", { name: "Clear waiting only" })
    )
    expect(onClear).toHaveBeenCalledWith(true)
  })

  it("Clear all cancels everything; Cancel does nothing", async () => {
    const user = userEvent.setup()
    const onClear = vi.fn()
    const { rerender } = render(
      <ClearQueueDialog
        open
        onOpenChange={vi.fn()}
        queue={[running, w1]}
        onClear={onClear}
      />
    )
    let dialog = await screen.findByRole("alertdialog")
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }))
    expect(onClear).not.toHaveBeenCalled()

    rerender(
      <ClearQueueDialog
        open
        onOpenChange={vi.fn()}
        queue={[running, w1]}
        onClear={onClear}
      />
    )
    dialog = await screen.findByRole("alertdialog")
    await user.click(within(dialog).getByRole("button", { name: "Clear all" }))
    expect(onClear).toHaveBeenCalledWith(false)
  })

  it("has one Clear queue button when only waiting jobs would go", async () => {
    render(
      <ClearQueueDialog
        open
        onOpenChange={vi.fn()}
        queue={[w1, w2]}
        onClear={vi.fn()}
      />
    )
    const dialog = await screen.findByRole("alertdialog")
    expect(
      within(dialog).queryByRole("button", { name: "Clear waiting only" })
    ).toBeNull()
    expect(
      within(dialog).getByRole("button", { name: "Clear queue" })
    ).toBeTruthy()
  })

  it("stays shut once the queue is empty", () => {
    render(
      <ClearQueueDialog
        open
        onOpenChange={vi.fn()}
        queue={[]}
        onClear={vi.fn()}
      />
    )
    expect(screen.queryByRole("alertdialog")).toBeNull()
  })
})
