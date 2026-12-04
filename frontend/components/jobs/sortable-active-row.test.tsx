import { describe, expect, it, vi } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { JobQueueItem } from "@/lib/host"
import { makeJob } from "@/test/fixtures"
import type { HostFns } from "@/test/mocks/host"

const pauseJob = vi.fn<HostFns["pauseJob"]>(async (id) =>
  makeJob({ id, status: "paused" })
)
const resumeJob = vi.fn<HostFns["resumeJob"]>(async (id) => makeJob({ id }))
const cancelJob = vi.fn<HostFns["cancelJob"]>(async (id) =>
  makeJob({ id, status: "cancelled" })
)
const notifyError = vi.fn()

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    pauseJob: (...a: Parameters<typeof pauseJob>) => pauseJob(...a),
    resumeJob: (...a: Parameters<typeof resumeJob>) => resumeJob(...a),
    cancelJob: (...a: Parameters<typeof cancelJob>) => cancelJob(...a),
  })
})

vi.mock("@/lib/notify", () => ({
  notifyError: (...a: Parameters<typeof notifyError>) => notifyError(...a),
}))

vi.mock("@dnd-kit/sortable", () => ({
  useSortable: () => ({
    attributes: {},
    listeners: {},
    setNodeRef: vi.fn(),
    transform: null,
    transition: undefined,
    isDragging: true,
  }),
}))

import { SortableActiveRow } from "./sortable-active-row"

const item = (partial: Partial<JobQueueItem>): JobQueueItem => ({
  jobId: "j1",
  kind: "generate",
  label: "Job",
  status: "queued",
  stopping: null,
  prompt: "hello",
  meta: "meta",
  batch: null,
  ...partial,
})

describe("SortableActiveRow", () => {
  it("handles waiting/running/paused actions and errors", async () => {
    const user = userEvent.setup()
    const { rerender } = render(
      <ul>
        <SortableActiveRow
          item={item({ status: "queued" })}
          index={0}
          total={2}
          stepLabel={null}
        />
      </ul>
    )
    expect(screen.getByLabelText(/^Drag to reorder, /)).toBeTruthy()
    expect(screen.getByText(/1\/2/)).toBeTruthy()
    expect(screen.getByText("hello")).toBeTruthy()

    rerender(
      <ul>
        <SortableActiveRow
          item={item({ status: "running", prompt: null })}
          index={0}
          total={1}
          stepLabel="3/8"
        />
      </ul>
    )
    await user.click(screen.getByLabelText(/^Pause job, /))
    expect(pauseJob).toHaveBeenCalledWith("j1")
    pauseJob.mockRejectedValueOnce(new Error("p"))
    await user.click(screen.getByLabelText(/^Pause job, /))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("p"),
      "Couldn't pause the job"
    )
    pauseJob.mockRejectedValueOnce("x")
    await user.click(screen.getByLabelText(/^Pause job, /))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("x"),
      "Couldn't pause the job"
    )

    rerender(
      <ul>
        <SortableActiveRow
          item={item({ status: "paused", kind: "prompt-tools" })}
          index={0}
          total={1}
          stepLabel={null}
        />
      </ul>
    )
    await user.click(screen.getByLabelText(/^Resume job, /))
    expect(resumeJob).toHaveBeenCalledWith("j1")
    resumeJob.mockRejectedValueOnce(new Error("r"))
    await user.click(screen.getByLabelText(/^Resume job, /))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("r"),
      "Couldn't resume the job"
    )
    resumeJob.mockRejectedValueOnce("rx")
    await user.click(screen.getByLabelText(/^Resume job, /))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("rx"),
      "Couldn't resume the job"
    )

    await user.click(screen.getByLabelText(/^Cancel job, /))
    expect(cancelJob).toHaveBeenCalledWith("j1")
    cancelJob.mockRejectedValueOnce(new Error("c"))
    await user.click(screen.getByLabelText(/^Cancel job, /))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("c"),
      "Couldn't cancel the job"
    )
    cancelJob.mockRejectedValueOnce("cx")
    await user.click(screen.getByLabelText(/^Cancel job, /))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("cx"),
      "Couldn't cancel the job"
    )
  })

  it("shows a stopping job without a Pause button", () => {
    const { rerender } = render(
      <ul>
        <SortableActiveRow
          item={item({ status: "running", stopping: "pause" })}
          index={0}
          total={1}
          stepLabel="3/8"
        />
      </ul>
    )
    expect(screen.getByText(/Pausing…/)).toBeTruthy()
    expect(screen.queryByLabelText(/^Pause job, /)).toBeNull()
    expect(
      (screen.getByLabelText(/^Cancel job, /) as HTMLButtonElement).disabled
    ).toBe(false)

    rerender(
      <ul>
        <SortableActiveRow
          item={item({ status: "running", stopping: "cancel" })}
          index={0}
          total={1}
          stepLabel="3/8"
        />
      </ul>
    )
    expect(screen.getByText(/Cancelling…/)).toBeTruthy()
    expect(
      (screen.getByLabelText(/^Cancel job, /) as HTMLButtonElement).disabled
    ).toBe(true)
  })

  it("says a waiting job is blocked by a paused job", () => {
    render(
      <ul>
        <SortableActiveRow
          item={item({ status: "queued" })}
          index={1}
          total={2}
          stepLabel={null}
          blocked
        />
      </ul>
    )
    expect(screen.getByText(/Blocked by paused job/)).toBeTruthy()
    expect(screen.queryByText(/Waiting/)).toBeNull()
  })

  it("names each action after its job instead of a bare Cancel", () => {
    const { rerender } = render(
      <ul>
        <SortableActiveRow
          item={item({ status: "queued", label: "Fox", prompt: "a red fox" })}
          index={0}
          total={1}
          stepLabel={null}
        />
      </ul>
    )
    expect(
      screen.getByRole("button", { name: "Drag to reorder, Fox: a red fox" })
    ).toBeTruthy()
    expect(
      screen.getByRole("button", { name: "Remove from queue, Fox: a red fox" })
    ).toBeTruthy()

    rerender(
      <ul>
        <SortableActiveRow
          item={item({ status: "running", label: "Owl", prompt: null })}
          index={0}
          total={1}
          stepLabel={null}
        />
      </ul>
    )
    expect(screen.getByRole("button", { name: "Pause job, Owl" })).toBeTruthy()
    expect(screen.getByRole("button", { name: "Cancel job, Owl" })).toBeTruthy()
  })
})
