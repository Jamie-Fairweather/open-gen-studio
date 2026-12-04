import { describe, expect, it, vi } from "vitest"
import type { JobQueueItem } from "@/lib/host"
import { applyGenerateQueue, applyJobQueueSnapshot } from "./apply-queue"
import { planGenerateJobUpdate, planGenerateProgress } from "./apply-progress"
import { finishGenerateJob, finishGenerateLane } from "./finish"
import { planGenerateLane } from "./plan-lane"
import { planGenerateSubmit } from "./plan-submit"

function item(
  partial: Partial<JobQueueItem> & Pick<JobQueueItem, "jobId" | "kind">
): JobQueueItem {
  return {
    label: partial.jobId,
    status: "queued",
    stopping: null,
    prompt: null,
    meta: null,
    ...partial,
  }
}

describe("planGenerateSubmit", () => {
  it("gates Catalog, Blueprint, install, and prompt before submit", () => {
    expect(
      planGenerateSubmit({
        catalogReady: false,
        blueprintId: "bp1",
        installed: true,
        detailState: "ready",
        prompt: "cat",
      })
    ).toEqual({ action: "wait-catalog" })
    expect(
      planGenerateSubmit({
        catalogReady: true,
        blueprintId: null,
        installed: false,
        detailState: "ready",
        prompt: "cat",
      })
    ).toEqual({ action: "pick-blueprint" })
    expect(
      planGenerateSubmit({
        catalogReady: true,
        blueprintId: "bp1",
        installed: false,
        modelsReady: 0,
        modelCount: 2,
        detailState: "ready",
        prompt: "cat",
      })
    ).toEqual({ action: "install-first" })
    expect(
      planGenerateSubmit({
        catalogReady: true,
        blueprintId: "bp1",
        installed: false,
        detailState: "ready",
        prompt: "cat",
      })
    ).toEqual({ action: "install-first" })
    expect(
      planGenerateSubmit({
        catalogReady: true,
        blueprintId: "bp1",
        installed: true,
        detailState: "ready",
        prompt: "  ",
      })
    ).toEqual({ action: "need-prompt" })
    expect(
      planGenerateSubmit({
        catalogReady: true,
        blueprintId: "bp1",
        installed: true,
        detailState: "ready",
        prompt: "cat",
      })
    ).toEqual({ action: "submit", blueprintId: "bp1" })
    expect(
      planGenerateSubmit({
        catalogReady: true,
        blueprintId: "bp1",
        installed: false,
        modelsReady: 0,
        modelCount: 0,
        detailState: "ready",
        prompt: "cat",
      })
    ).toEqual({ action: "submit", blueprintId: "bp1" })
  })

  it("holds Generate until the Blueprint's detail is loaded, retrying a failed load", () => {
    const base = {
      catalogReady: true,
      blueprintId: "bp1",
      installed: true,
      prompt: "cat",
    }
    expect(planGenerateSubmit({ ...base, detailState: "loading" })).toEqual({
      action: "wait-detail",
    })
    expect(planGenerateSubmit({ ...base, detailState: "failed" })).toEqual({
      action: "retry-detail",
    })
  })
})

describe("planGenerateLane", () => {
  it("starts a fresh lane or enqueues behind the running Job", () => {
    expect(planGenerateLane({ generating: false, runningJobId: null })).toEqual(
      { action: "start-lane", followLive: true }
    )
    expect(planGenerateLane({ generating: true, runningJobId: null })).toEqual({
      action: "start-lane",
      followLive: false,
    })
    expect(
      planGenerateLane({ generating: false, runningJobId: "run1" })
    ).toEqual({
      action: "enqueue",
      runningJobId: "run1",
      followLive: true,
    })
    expect(
      planGenerateLane({ generating: true, runningJobId: "run1" })
    ).toEqual({
      action: "enqueue",
      runningJobId: "run1",
      followLive: false,
    })
  })
})

describe("finishGenerateLane", () => {
  it("keeps the lane live while other generate Jobs remain", () => {
    expect(
      finishGenerateLane({
        jobId: "a",
        queue: [
          item({ jobId: "a", kind: "generate" }),
          item({ jobId: "b", kind: "generate" }),
        ],
        activeJobId: "a",
      })
    ).toEqual({
      queue: [item({ jobId: "b", kind: "generate" })],
      generating: true,
      activeJobId: null,
      clearPreview: false,
    })
    expect(
      finishGenerateLane({
        jobId: "b",
        queue: [item({ jobId: "b", kind: "generate" })],
        activeJobId: "other",
      })
    ).toEqual({
      queue: [],
      generating: false,
      activeJobId: "other",
      clearPreview: true,
    })
  })

  it("applies finish onto a host", () => {
    const store = {
      jobQueue: [item({ jobId: "a", kind: "generate" })],
      activeJobId: "a",
      setJobQueue: vi.fn(),
      setGenerating: vi.fn(),
      setActiveJobId: vi.fn(),
      clearLivePreview: vi.fn(),
    }
    finishGenerateJob(() => store, "a")
    expect(store.setJobQueue).toHaveBeenCalledWith([])
    expect(store.setGenerating).toHaveBeenCalledWith(false)
    expect(store.setActiveJobId).toHaveBeenCalledWith(null)
    expect(store.clearLivePreview).toHaveBeenCalled()
  })
})

describe("applyGenerateQueue", () => {
  it("tracks the running generate Job, then queued, then idle", () => {
    expect(
      applyGenerateQueue([
        item({ jobId: "run", kind: "generate", status: "running" }),
      ])
    ).toEqual({ action: "running", jobId: "run" })
    expect(
      applyGenerateQueue([
        item({ jobId: "q", kind: "generate", status: "queued" }),
      ])
    ).toEqual({ action: "queued" })
    expect(
      applyGenerateQueue([item({ jobId: "t", kind: "prompt-tool" })])
    ).toEqual({ action: "idle" })
  })
})

describe("applyJobQueueSnapshot", () => {
  /** A store that keeps the newest snapshot by `seq`, like the studio store. */
  function host() {
    const state = {
      seq: 0,
      items: [] as JobQueueItem[],
      generating: false,
      activeJobId: null as string | null,
    }
    return {
      state,
      receiveJobQueue: (snap: { seq: number; items: JobQueueItem[] }) => {
        if (snap.seq < state.seq) return false
        state.seq = snap.seq
        state.items = snap.items
        return true
      },
      setGenerating: (next: boolean) => {
        state.generating = next
      },
      setActiveJobId: (next: string | null) => {
        state.activeJobId = next
      },
    }
  }

  it("shows the snapshot and derives the lane from it", () => {
    const store = host()
    const run = item({ jobId: "run", kind: "generate", status: "running" })
    applyJobQueueSnapshot(() => store, { seq: 1, items: [run] })
    expect(store.state).toMatchObject({
      items: [run],
      generating: true,
      activeJobId: "run",
    })
    applyJobQueueSnapshot(() => store, { seq: 2, items: [] })
    expect(store.state).toMatchObject({
      items: [],
      generating: false,
      activeJobId: null,
    })
  })

  it("drops a snapshot older than the one shown, lane included", () => {
    const store = host()
    applyJobQueueSnapshot(() => store, { seq: 5, items: [] })
    applyJobQueueSnapshot(() => store, {
      seq: 4,
      items: [item({ jobId: "run", kind: "generate", status: "running" })],
    })
    expect(store.state).toMatchObject({
      seq: 5,
      items: [],
      generating: false,
      activeJobId: null,
    })
  })
})

describe("planGenerateProgress", () => {
  it("maps Engine progress onto lane actions", () => {
    expect(
      planGenerateProgress({
        stage: "start",
        jobId: "g",
        message: "boot",
      })
    ).toEqual({ action: "runtime-start", message: "boot" })
    expect(planGenerateProgress({ stage: "start", jobId: "g" })).toEqual({
      action: "runtime-start",
      message: "",
    })
    expect(
      planGenerateProgress({
        stage: "step",
        jobId: "g",
        step: 1,
        max: 2,
      })
    ).toEqual({ action: "step", jobId: "g", step: 1, max: 2 })
    expect(
      planGenerateProgress({
        stage: "step",
        jobId: "g",
        step: null,
        max: 2,
      })
    ).toEqual({ action: "dismiss-runtime" })
    expect(
      planGenerateProgress({
        stage: "preview",
        jobId: "g",
        previewPath: "/p.png",
      })
    ).toEqual({ action: "preview", path: "/p.png" })
    expect(planGenerateProgress({ stage: "preview", jobId: "g" })).toEqual({
      action: "dismiss-runtime",
    })
    expect(planGenerateProgress({ stage: "done", jobId: "g" })).toEqual({
      action: "finish",
      notify: null,
    })
    expect(
      planGenerateProgress({
        stage: "cancelled",
        jobId: "g",
        message: "c",
      })
    ).toEqual({ action: "finish", notify: "cancelled", message: "c" })
    expect(planGenerateProgress({ stage: "cancelled", jobId: "g" })).toEqual({
      action: "finish",
      notify: "cancelled",
      message: "",
    })
    expect(
      planGenerateProgress({ stage: "error", jobId: "g", message: "e" })
    ).toEqual({ action: "finish", notify: "error", message: "e" })
    expect(planGenerateProgress({ stage: "error", jobId: "g" })).toEqual({
      action: "finish",
      notify: "error",
      message: "",
    })
    expect(planGenerateProgress({ stage: "run", jobId: "g" })).toEqual({
      action: "dismiss-runtime",
    })
  })
})

describe("planGenerateJobUpdate", () => {
  it("finishes generate Jobs and only prunes other kinds when terminal", () => {
    expect(
      planGenerateJobUpdate({
        id: "j",
        kind: "generate",
        status: "running",
      })
    ).toEqual({ action: "ignore" })
    expect(
      planGenerateJobUpdate({
        id: "j",
        kind: "prompt-tool",
        status: "completed",
      })
    ).toEqual({ action: "prune" })
    expect(
      planGenerateJobUpdate({
        id: "j",
        kind: "generate",
        status: "failed",
        error: "boom",
      })
    ).toEqual({ action: "finish", notify: "failed", message: "boom" })
    expect(
      planGenerateJobUpdate({
        id: "j",
        kind: "generate",
        status: "failed",
        error: null,
      })
    ).toEqual({ action: "finish", notify: null })
    expect(
      planGenerateJobUpdate({
        id: "j",
        kind: "generate",
        status: "cancelled",
      })
    ).toEqual({ action: "finish", notify: "cancelled" })
    expect(
      planGenerateJobUpdate({
        id: "j",
        kind: "generate",
        status: "completed",
      })
    ).toEqual({ action: "finish", notify: null })
  })

  it("warns when a batch finished with only some images saved", () => {
    expect(
      planGenerateJobUpdate({
        id: "j",
        kind: "generate",
        status: "completed",
        error: "Saved 3 of 4 images. Not saved: b.png: HTTP 404",
      })
    ).toEqual({
      action: "finish",
      notify: "partial",
      message: "Saved 3 of 4 images. Not saved: b.png: HTTP 404",
    })
  })
})
