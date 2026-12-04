/** @vitest-environment jsdom */
import { beforeEach, describe, expect, it, vi } from "vitest"
import { act, renderHook } from "@testing-library/react"
import type { JobQueueItem, JobQueueSnapshot } from "@/lib/host"
import type { HostFns } from "@/test/mocks/host"

const clearJobQueue = vi.fn<HostFns["clearJobQueue"]>()
const reorderJobQueue = vi.fn<HostFns["reorderJobQueue"]>()
const notifyHostError = vi.fn()
const notifySuccess = vi.fn()

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    clearJobQueue: (...a: Parameters<typeof clearJobQueue>) =>
      clearJobQueue(...a),
    reorderJobQueue: (...a: Parameters<typeof reorderJobQueue>) =>
      reorderJobQueue(...a),
  })
})

vi.mock("@/lib/notify", () => ({
  notifyError: vi.fn(),
  notifySuccess: (...a: Parameters<typeof notifySuccess>) =>
    notifySuccess(...a),
}))

vi.mock("@/lib/host-error", () => ({
  notifyHostError: (...a: unknown[]) => notifyHostError(...a),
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

import { useStudioStore } from "@/components/studio/store"
import { runningStepLabel, useJobQueueActions } from "./use-job-queue-actions"
import {
  selectGenerateLane,
  selectGenerating,
} from "@/components/studio/selectors/select-lane"

const q = (partial: Partial<JobQueueItem>): JobQueueItem => ({
  jobId: "j1",
  kind: "generate",
  label: "G",
  status: "queued",
  stopping: null,
  prompt: null,
  meta: null,
  batch: null,
  ...partial,
})

/** A host call the test answers by hand, to look at the screen while it is in flight. */
function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

const ids = () => useStudioStore.getState().jobQueue.map((i) => i.jobId)

const drag = (active: string, over: string | null) =>
  ({ active: { id: active }, over: over ? { id: over } : null }) as never

describe("runningStepLabel", () => {
  it("returns step label only for matching generate run", () => {
    expect(runningStepLabel([], null)).toBeNull()
    expect(
      runningStepLabel(
        [q({ status: "running", kind: "generate", jobId: "r1" })],
        { jobId: "r1", step: 2, max: 10 }
      )
    ).toBe("2/10")
    // An upscale's refine reports steps too.
    expect(
      runningStepLabel(
        [q({ status: "running", kind: "upscale", jobId: "u1" })],
        { jobId: "u1", step: 3, max: 8 }
      )
    ).toBe("3/8")
    expect(
      runningStepLabel(
        [q({ status: "running", kind: "prompt-tools", jobId: "r1" })],
        { jobId: "r1", step: 2, max: 10 }
      )
    ).toBeNull()
    expect(
      runningStepLabel(
        [q({ status: "running", kind: "generate", jobId: "r1" })],
        { jobId: "other", step: 2, max: 10 }
      )
    ).toBeNull()
    expect(
      runningStepLabel(
        [q({ status: "running", kind: "generate", jobId: "r1" })],
        { jobId: "r1", step: 2, max: 0 }
      )
    ).toBeNull()
  })
})

describe("useJobQueueActions", () => {
  const queue = [
    q({ jobId: "run", status: "running" }),
    q({ jobId: "a", status: "queued", label: "A" }),
    q({ jobId: "b", status: "queued", label: "B" }),
  ]

  beforeEach(() => {
    clearJobQueue.mockReset().mockResolvedValue({ seq: 1, items: [] })
    reorderJobQueue.mockReset().mockResolvedValue({ seq: 1, items: [] })
    notifyHostError.mockReset()
    notifySuccess.mockReset()
    useStudioStore.setState({
      jobQueue: queue,
      jobQueueSeq: 0,
    })
  })

  it("clearQueue changes nothing until the host answers, then shows its queue", async () => {
    const call = deferred<JobQueueSnapshot>()
    clearJobQueue.mockReturnValueOnce(call.promise)
    const { result } = renderHook(() => useJobQueueActions())

    let done!: Promise<void>
    act(() => {
      done = result.current.clearQueue(false)
    })
    expect(clearJobQueue).toHaveBeenCalledWith(false)
    expect(ids()).toEqual(["run", "a", "b"])

    // The running job stays, as Cancelling…, until its run has stopped.
    const stopping = q({ jobId: "run", status: "running", stopping: "cancel" })
    await act(async () => {
      call.resolve({ seq: 4, items: [stopping] })
      await done
    })
    expect(useStudioStore.getState().jobQueue).toEqual([stopping])
    expect(useStudioStore.getState().jobQueueSeq).toBe(4)
    expect(selectGenerating(useStudioStore.getState())).toBe(true)
    expect(notifySuccess).toHaveBeenCalledWith("Queue cleared")
  })

  it("clearQueue(true) keeps the running job and clears the rest", async () => {
    clearJobQueue.mockResolvedValueOnce({ seq: 2, items: [queue[0]!] })
    const { result } = renderHook(() => useJobQueueActions())
    await act(() => result.current.clearQueue(true))
    expect(clearJobQueue).toHaveBeenCalledWith(true)
    expect(ids()).toEqual(["run"])
    expect(selectGenerateLane(useStudioStore.getState())).toMatchObject({
      state: "running",
    })
    expect(notifySuccess).toHaveBeenCalledWith("Waiting jobs cleared")
  })

  it("clearQueue leaves the queue as it was when the host fails", async () => {
    const err = new Error("boom")
    clearJobQueue.mockRejectedValueOnce(err)
    const { result } = renderHook(() => useJobQueueActions())
    await act(() => result.current.clearQueue(false))
    expect(ids()).toEqual(["run", "a", "b"])
    expect(selectGenerating(useStudioStore.getState())).toBe(true)
    expect(notifyHostError).toHaveBeenCalledWith(
      err,
      "Couldn't clear the queue"
    )
    expect(notifySuccess).not.toHaveBeenCalled()
  })

  it("an empty clear result ends the lane", async () => {
    const { result } = renderHook(() => useJobQueueActions())
    await act(() => result.current.clearQueue(false))
    expect(ids()).toEqual([])
    expect(selectGenerating(useStudioStore.getState())).toBe(false)
    expect(selectGenerateLane(useStudioStore.getState()).state).toBe("idle")
  })

  it("requestClear asks first when a job has started or several wait", async () => {
    const { result } = renderHook(() => useJobQueueActions())
    act(() => result.current.requestClear())
    expect(result.current.clearConfirmOpen).toBe(true)
    expect(clearJobQueue).not.toHaveBeenCalled()
  })

  it("the confirm forgets itself when the queue empties under it", () => {
    const { result } = renderHook(() => useJobQueueActions())
    act(() => result.current.requestClear())
    expect(result.current.clearConfirmOpen).toBe(true)

    // Every job ended while the confirm was up.
    act(() => useStudioStore.setState({ jobQueue: [] }))
    expect(result.current.clearConfirmOpen).toBe(false)

    // The next job must not bring the old confirm back.
    act(() => useStudioStore.setState({ jobQueue: [q({ jobId: "next" })] }))
    expect(result.current.clearConfirmOpen).toBe(false)
  })

  it("requestClear clears a lone waiting job at once", async () => {
    useStudioStore.setState({ jobQueue: [q({ jobId: "only" })] })
    const { result } = renderHook(() => useJobQueueActions())
    await act(async () => {
      result.current.requestClear()
      await Promise.resolve()
    })
    expect(result.current.clearConfirmOpen).toBe(false)
    expect(clearJobQueue).toHaveBeenCalledWith(false)
  })

  it("reorderWaiting ignores drops that move nothing", () => {
    const { result } = renderHook(() => useJobQueueActions())
    act(() => {
      result.current.reorderWaiting(drag("a", null))
      result.current.reorderWaiting(drag("a", "a"))
      result.current.reorderWaiting(drag("missing", "b"))
      result.current.reorderWaiting(drag("run", "b"))
    })
    expect(reorderJobQueue).not.toHaveBeenCalled()
  })

  it("reorderWaiting sends a move and shows the queue the host returns", async () => {
    const call = deferred<JobQueueSnapshot>()
    reorderJobQueue.mockReturnValueOnce(call.promise)
    const { result } = renderHook(() => useJobQueueActions())
    act(() => result.current.reorderWaiting(drag("b", "a")))
    expect(reorderJobQueue).toHaveBeenCalledWith("b", 0)
    // The guess shows at once.
    expect(ids()).toEqual(["run", "b", "a"])

    // The host knows of a job queued meanwhile; its answer wins.
    await act(async () => {
      call.resolve({
        seq: 3,
        items: [queue[0]!, queue[2]!, queue[1]!, q({ jobId: "new" })],
      })
      await call.promise
    })
    expect(ids()).toEqual(["run", "b", "a", "new"])
  })

  it("reorderWaiting puts the old order back when the move fails", async () => {
    const err = new Error("That job has already started, so it can't be moved.")
    reorderJobQueue.mockRejectedValueOnce(err)
    const { result } = renderHook(() => useJobQueueActions())
    await act(async () => {
      result.current.reorderWaiting(drag("a", "b"))
      await Promise.resolve()
    })
    expect(reorderJobQueue).toHaveBeenCalledWith("a", 1)
    expect(ids()).toEqual(["run", "a", "b"])
    expect(notifyHostError).toHaveBeenCalledWith(err, "Couldn't move the job")
  })

  it("a failed move keeps a newer host queue instead of rolling back", async () => {
    const call = deferred<JobQueueSnapshot>()
    reorderJobQueue.mockReturnValueOnce(call.promise)
    const { result } = renderHook(() => useJobQueueActions())
    act(() => result.current.reorderWaiting(drag("a", "b")))
    // The worker started `a` and said so before the move was refused.
    act(() => {
      useStudioStore.getState().receiveJobQueue({
        seq: 5,
        items: [q({ jobId: "a", status: "running" }), queue[2]!],
      })
    })
    await act(async () => {
      call.reject(new Error("started"))
      await call.promise.catch(() => {})
    })
    expect(ids()).toEqual(["a", "b"])
  })

  it("a returned queue older than the one shown is dropped", async () => {
    const call = deferred<JobQueueSnapshot>()
    reorderJobQueue.mockReturnValueOnce(call.promise)
    const { result } = renderHook(() => useJobQueueActions())
    act(() => result.current.reorderWaiting(drag("b", "a")))
    act(() => {
      useStudioStore.getState().receiveJobQueue({
        seq: 9,
        items: [queue[2]!, queue[1]!],
      })
    })
    await act(async () => {
      call.resolve({ seq: 8, items: queue })
      await call.promise
    })
    expect(ids()).toEqual(["b", "a"])
    expect(useStudioStore.getState().jobQueueSeq).toBe(9)
  })
})
