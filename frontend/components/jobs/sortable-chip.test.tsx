import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { JobQueueItem } from "@/lib/host"

const sortableState = vi.hoisted(() => ({ isDragging: false }))

vi.mock("@dnd-kit/sortable", () => ({
  useSortable: () => ({
    attributes: {},
    listeners: {},
    setNodeRef: vi.fn(),
    transform: sortableState.isDragging
      ? { x: 4, y: 0, scaleX: 1, scaleY: 1 }
      : null,
    transition: undefined,
    isDragging: sortableState.isDragging,
  }),
}))

import {
  CHIP_CHROME_PX,
  SortableChip,
  chipWidthPx,
  labelSlotCh,
  statusSlotCh,
} from "./sortable-chip"

const base = (partial: Partial<JobQueueItem>): JobQueueItem => ({
  jobId: "j1",
  kind: "generate",
  label: "Job",
  status: "queued",
  stopping: null,
  prompt: null,
  meta: null,
  batch: null,
  ...partial,
})

describe("sortable-chip helpers", () => {
  it("statusSlotCh / labelSlotCh / chipWidthPx", () => {
    // Wide enough for every state, so chips don't jump when one starts stopping.
    expect(statusSlotCh(0)).toBe("Cancelling…".length)
    expect(statusSlotCh(20)).toBe("Cancelling…".length)
    expect(statusSlotCh(123456)).toBe("123456/123456".length)
    expect(labelSlotCh([])).toBe(10)
    expect(labelSlotCh(["short", "abcdefghijklmnop"])).toBe(16)
    expect(labelSlotCh(["x".repeat(40)])).toBe(18)
    expect(chipWidthPx(10, 7)).toBe(Math.round(CHIP_CHROME_PX + 10 * 7 + 7 * 7))
  })
})

describe("SortableChip", () => {
  it("renders waiting / running / paused action slots", async () => {
    sortableState.isDragging = false
    const user = userEvent.setup()
    const onPause = vi.fn()
    const onResume = vi.fn()
    const onCancel = vi.fn()

    const { rerender } = render(
      <SortableChip
        item={base({ status: "queued", label: "Wait" })}
        stepLabel={null}
        chipWidth={200}
        statusCh={7}
        labelCh={10}
        fresh
        onPause={onPause}
        onResume={onResume}
        onCancel={onCancel}
      />
    )
    expect(screen.getByLabelText(/^Drag to reorder, /)).toBeTruthy()
    expect(screen.getByText("Waiting")).toBeTruthy()
    await user.click(screen.getByLabelText(/^Remove from queue, /))
    expect(onCancel).toHaveBeenCalled()

    rerender(
      <SortableChip
        item={base({ status: "running", label: "Run" })}
        stepLabel="2/10"
        chipWidth={200}
        statusCh={7}
        labelCh={10}
        onPause={onPause}
        onResume={onResume}
        onCancel={onCancel}
      />
    )
    expect(screen.getByText("2/10")).toBeTruthy()
    await user.click(screen.getByLabelText(/^Pause job, /))
    expect(onPause).toHaveBeenCalled()
    await user.click(screen.getByLabelText(/^Cancel job, /))

    rerender(
      <SortableChip
        item={base({ status: "paused", label: "Pause" })}
        stepLabel={null}
        chipWidth={200}
        statusCh={7}
        labelCh={10}
        onPause={onPause}
        onResume={onResume}
        onCancel={onCancel}
      />
    )
    expect(screen.getByText("Paused")).toBeTruthy()
    await user.click(screen.getByLabelText(/^Resume job, /))
    expect(onResume).toHaveBeenCalled()
  })

  it("shows a stopping job as Pausing… / Cancelling… without a Pause button", async () => {
    sortableState.isDragging = false
    const user = userEvent.setup()
    const onCancel = vi.fn()
    const chip = (item: JobQueueItem) => (
      <SortableChip
        item={item}
        stepLabel="4/10"
        chipWidth={200}
        statusCh={11}
        labelCh={10}
        onPause={vi.fn()}
        onResume={vi.fn()}
        onCancel={onCancel}
      />
    )

    const { rerender } = render(
      chip(base({ status: "running", stopping: "pause" }))
    )
    expect(screen.getByText("Pausing…")).toBeTruthy()
    expect(screen.queryByLabelText(/^Pause job, /)).toBeNull()
    // Cancel still works while it pauses (cancel wins).
    await user.click(screen.getByLabelText(/^Cancel job, /))
    expect(onCancel).toHaveBeenCalledTimes(1)

    rerender(chip(base({ status: "running", stopping: "cancel" })))
    expect(screen.getByText("Cancelling…")).toBeTruthy()
    expect(screen.queryByLabelText(/^Pause job, /)).toBeNull()
    // Disabled, but still hoverable so its tooltip can say why.
    expect(screen.getByLabelText(/^Cancel job, /)).toHaveAttribute(
      "aria-disabled",
      "true"
    )
  })

  it("says a waiting job is blocked by a paused job", () => {
    sortableState.isDragging = false
    render(
      <SortableChip
        item={base({ status: "queued", label: "Next" })}
        stepLabel={null}
        chipWidth={200}
        statusCh={11}
        labelCh={10}
        blocked
        onPause={vi.fn()}
        onResume={vi.fn()}
        onCancel={vi.fn()}
      />
    )
    expect(screen.queryByText("Waiting")).toBeNull()
    expect(screen.getByText("Blocked")).toBeTruthy()
    expect(screen.getByText("by paused job")).toBeTruthy()
    // Still a waiting job: it can be dragged and removed.
    expect(screen.getByLabelText(/^Drag to reorder, /)).toBeTruthy()
    expect(screen.getByLabelText(/^Remove from queue, /)).toBeTruthy()
  })

  it("applies dragging styles", () => {
    sortableState.isDragging = true
    const { container } = render(
      <SortableChip
        item={base({ status: "queued", label: "Drag" })}
        stepLabel={null}
        chipWidth={200}
        statusCh={7}
        labelCh={10}
        onPause={vi.fn()}
        onResume={vi.fn()}
        onCancel={vi.fn()}
      />
    )
    expect(container.querySelector(".opacity-80")).toBeTruthy()
  })
})
