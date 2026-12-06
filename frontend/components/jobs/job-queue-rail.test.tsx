import { beforeEach, describe, expect, it, vi } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { Profiler } from "react"
import { act, render, screen, within } from "@testing-library/react"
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
const clearJobQueue = vi.fn<HostFns["clearJobQueue"]>()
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
    clearJobQueue: (...a: Parameters<typeof clearJobQueue>) =>
      clearJobQueue(...a),
  })
})

vi.mock("@/lib/notify", () => ({
  notifyError: (...a: Parameters<typeof notifyError>) => notifyError(...a),
  notifySuccess: vi.fn(),
}))

vi.mock(
  "@/components/studio/slices/session-persist",
  async (importOriginal) => {
    const actual =
      await importOriginal<
        typeof import("@/components/studio/slices/session-persist")
      >()
    return { ...actual, bindSessionPersist: vi.fn() }
  }
)

vi.mock("@dnd-kit/sortable", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@dnd-kit/sortable")>()
  return {
    ...actual,
    useSortable: () => ({
      attributes: {},
      listeners: {},
      setNodeRef: vi.fn(),
      transform: null,
      transition: undefined,
      isDragging: false,
    }),
  }
})

import { useStudioStore } from "@/components/studio/store"
import { JobQueueRail } from "./job-queue-rail"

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

describe("JobQueueRail", () => {
  let resizeCallback: ResizeObserverCallback | null = null

  beforeEach(() => {
    resizeCallback = null
    pauseJob.mockReset().mockResolvedValue(makeJob({ status: "paused" }))
    resumeJob.mockReset().mockResolvedValue(makeJob())
    cancelJob.mockReset().mockResolvedValue(makeJob({ status: "cancelled" }))
    clearJobQueue.mockReset().mockResolvedValue({ seq: 1, items: [] })
    notifyError.mockReset()
    class RO {
      cb: ResizeObserverCallback
      constructor(cb: ResizeObserverCallback) {
        this.cb = cb
        resizeCallback = cb
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    }
    vi.stubGlobal("ResizeObserver", RO)
    useStudioStore.setState({
      jobQueue: [],
      queueExpandOpen: false,
      lastQueuedJobId: null,
      genStep: null,
      controlValues: { steps: 20 },
    })
  })

  it("empty state opens history", async () => {
    const user = userEvent.setup()
    render(<JobQueueRail />)
    expect(screen.getByText("Nothing queued")).toBeTruthy()
    await user.click(screen.getByLabelText("Job history"))
    expect(useStudioStore.getState().queueExpandOpen).toBe(true)
  })

  it("marks waiting chips Blocked only while a paused job holds the GPU", () => {
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get() {
        return 2000
      },
    })
    useStudioStore.setState({
      jobQueue: [
        q({ jobId: "pause", status: "paused", label: "Pause" }),
        q({ jobId: "w1", status: "queued", label: "Wait1" }),
        q({ jobId: "w2", status: "queued", label: "Wait2" }),
      ],
      genStep: null,
      controlValues: {},
    })
    const { unmount } = render(<JobQueueRail />)
    resizeCallback?.([], {} as ResizeObserver)
    expect(screen.getAllByText("Blocked")).toHaveLength(2)
    expect(screen.queryByText("Waiting")).toBeNull()
    unmount()

    useStudioStore.setState({
      jobQueue: [
        q({ jobId: "run", status: "running", label: "Run" }),
        q({ jobId: "w1", status: "queued", label: "Wait1" }),
      ],
    })
    render(<JobQueueRail />)
    resizeCallback?.([], {} as ResizeObserver)
    expect(screen.getByText("Waiting")).toBeTruthy()
    expect(screen.queryByText("Blocked")).toBeNull()
  })

  it("renders chips, overflow, clear, expand, and action errors", async () => {
    const user = userEvent.setup()
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get() {
        return 2000
      },
    })
    useStudioStore.setState({
      jobQueue: [
        q({ jobId: "run", status: "running", label: "Run" }),
        q({ jobId: "pause", status: "paused", label: "Pause" }),
        q({ jobId: "w1", status: "queued", label: "Wait1" }),
      ],
      lastQueuedJobId: "w1",
      genStep: { jobId: "run", step: 1, max: 10 },
      controlValues: {},
    })

    const { rerender } = render(<JobQueueRail />)
    resizeCallback?.([], {} as ResizeObserver)
    expect(screen.getByLabelText("Clear queue")).toBeTruthy()
    await user.click(screen.getByLabelText("Open full queue"))
    expect(useStudioStore.getState().queueExpandOpen).toBe(true)

    await userEvent.click(screen.getByLabelText(/^Pause job, /))
    expect(pauseJob).toHaveBeenCalled()
    pauseJob.mockRejectedValueOnce(new Error("pe"))
    await user.click(screen.getByLabelText(/^Pause job, /))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("pe"),
      "Couldn't pause the job"
    )
    pauseJob.mockRejectedValueOnce("px")
    await user.click(screen.getByLabelText(/^Pause job, /))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("px"),
      "Couldn't pause the job"
    )

    await user.click(screen.getByLabelText(/^Resume job, /))
    resumeJob.mockRejectedValueOnce(new Error("re"))
    await user.click(screen.getByLabelText(/^Resume job, /))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("re"),
      "Couldn't resume the job"
    )
    resumeJob.mockRejectedValueOnce("rx")
    await user.click(screen.getByLabelText(/^Resume job, /))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("rx"),
      "Couldn't resume the job"
    )

    cancelJob.mockRejectedValueOnce(new Error("ce"))
    const cancels = screen.getAllByLabelText(/Cancel job|Remove from queue/)
    await user.click(cancels[0]!)
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("ce"),
      "Couldn't cancel the job"
    )
    cancelJob.mockRejectedValueOnce("cx")
    await user.click(cancels[0]!)
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("cx"),
      "Couldn't cancel the job"
    )

    // A job is running, so Clear asks first instead of cancelling everything.
    await user.click(screen.getByLabelText("Clear queue"))
    const confirm = await screen.findByRole("alertdialog")
    expect(
      within(confirm).getByText(
        "This stops the running job and cancels 1 waiting job."
      )
    ).toBeTruthy()
    expect(clearJobQueue).not.toHaveBeenCalled()
    await user.click(within(confirm).getByRole("button", { name: "Clear all" }))
    expect(clearJobQueue).toHaveBeenCalledWith(false)

    // Overflow chip with tiny strip
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get() {
        return 40
      },
    })
    useStudioStore.setState({
      jobQueue: [
        q({ jobId: "a", label: "A" }),
        q({ jobId: "b", label: "B" }),
        q({ jobId: "c", label: "C" }),
        q({ jobId: "d", label: "D" }),
      ],
      queueExpandOpen: false,
    })
    rerender(<JobQueueRail />)
    // "+3" on screen; a screen reader hears what it is and what it does.
    const overflow = screen.getByRole("button", {
      name: "3 more jobs: open full queue",
    })
    expect(overflow).toHaveTextContent("+3")
    await user.click(overflow)
    expect(useStudioStore.getState().queueExpandOpen).toBe(true)
  })

  it("uses controlValues steps when genStep missing", () => {
    useStudioStore.setState({
      jobQueue: [q({ jobId: "a", status: "queued" })],
      genStep: null,
      controlValues: { steps: 16 },
    })
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get() {
        return 800
      },
    })
    render(<JobQueueRail />)
    expect(screen.getByText("Gen")).toBeTruthy()
  })

  it("falls back when control steps are invalid", () => {
    useStudioStore.setState({
      jobQueue: [q({ jobId: "a", status: "running" })],
      genStep: null,
      controlValues: { steps: Number.NaN },
    })
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get() {
        return 800
      },
    })
    render(<JobQueueRail />)
    expect(screen.getByText("Gen")).toBeTruthy()
  })

  it("shows each chip's prompt snippet over its Blueprint label", () => {
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get() {
        return 2000
      },
    })
    useStudioStore.setState({
      jobQueue: [
        q({ jobId: "a", label: "Krea 2 Turbo", prompt: "a red fox" }),
        q({ jobId: "b", label: "Krea 2 Turbo", prompt: "a blue whale" }),
        q({ jobId: "c", label: "Prompt Tools" }),
      ],
    })
    render(<JobQueueRail />)
    resizeCallback?.([], {} as ResizeObserver)
    expect(screen.getByText("a red fox")).toBeTruthy()
    expect(screen.getByText("a blue whale")).toBeTruthy()
    expect(screen.getAllByText("Krea 2 Turbo")).toHaveLength(2)
    // No prompt: the label is the main line.
    expect(screen.getByText("Prompt Tools")).toBeTruthy()
    expect(screen.getAllByText("Waiting")).toHaveLength(3)
  })

  it("labels every job Chat queued Chat, beside Image mode's own", () => {
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get() {
        return 2000
      },
    })
    const chat = { threadId: "t1", messageId: "m1" }
    useStudioStore.setState({
      jobQueue: [
        q({ jobId: "turn", kind: "chat", label: "Chat", status: "running" }),
        q({ jobId: "a", label: "Krea 2 Turbo", prompt: "a red fox", chat }),
        q({ jobId: "b", label: "Krea 2 Turbo", prompt: "a blue whale" }),
      ],
    })
    render(<JobQueueRail />)
    resizeCallback?.([], {} as ResizeObserver)
    expect(screen.getByText("a red fox")).toBeTruthy()
    // The chat model's turn (no prompt) and the chat's picture step.
    expect(screen.getAllByText("Chat")).toHaveLength(2)
    expect(screen.getAllByText("Krea 2 Turbo")).toHaveLength(1)
    expect(
      screen.getByRole("button", { name: "Drag to reorder, Chat: a red fox" })
    ).toBeTruthy()
  })

  it("clears a lone waiting job without asking", async () => {
    const user = userEvent.setup()
    useStudioStore.setState({ jobQueue: [q({ jobId: "only" })] })
    render(<JobQueueRail />)
    await user.click(screen.getByLabelText("Clear queue"))
    expect(screen.queryByRole("alertdialog")).toBeNull()
    expect(clearJobQueue).toHaveBeenCalledWith(false)
  })

  it("re-renders for the step count only, not other control edits", () => {
    useStudioStore.setState({
      jobQueue: [q({ jobId: "a" })],
      controlValues: { steps: 20, cfg: 4 },
    })
    const onRender = vi.fn()
    render(
      <Profiler id="rail" onRender={onRender}>
        <JobQueueRail />
      </Profiler>
    )
    const renders = onRender.mock.calls.length
    act(() => {
      useStudioStore.setState({ controlValues: { steps: 20, cfg: 7 } })
    })
    expect(onRender.mock.calls.length).toBe(renders)
    act(() => {
      useStudioStore.setState({ controlValues: { steps: 30, cfg: 7 } })
    })
    expect(onRender.mock.calls.length).toBeGreaterThan(renders)
  })
})
