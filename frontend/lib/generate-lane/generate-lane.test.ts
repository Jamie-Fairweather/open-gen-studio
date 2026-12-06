import { describe, expect, it, vi } from "vitest"
import type { JobQueueItem } from "@/lib/host"
import { planGenerateJobUpdate, planGenerateProgress } from "./apply-progress"
import { finishGenerateJob, finishGenerateLane } from "./finish"
import {
  gpuLaneHolder,
  onGenerateLane,
  onImageLane,
  readGenerateLane,
  viewGenerateLane,
} from "./lane-state"
import { planGenerateLane } from "./plan-lane"
import { planGenerateSubmit } from "./plan-submit"
import { makeControlModel } from "@/test/fixtures"

function item(
  partial: Partial<JobQueueItem> & Pick<JobQueueItem, "jobId" | "kind">
): JobQueueItem {
  return {
    label: partial.jobId,
    status: "queued",
    stopping: null,
    prompt: null,
    meta: null,
    batch: null,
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

  it("asks for a start image before an img2img Blueprint submits", () => {
    const base = {
      catalogReady: true,
      blueprintId: "bp1",
      installed: true,
      detailState: "ready" as const,
      prompt: "",
    }
    // Before the prompt: the image is what this Blueprint can't do without.
    expect(planGenerateSubmit({ ...base, needsStartImage: true })).toEqual({
      action: "need-start-image",
    })
    expect(planGenerateSubmit({ ...base, needsStartImage: false })).toEqual({
      action: "need-prompt",
    })
    expect(
      planGenerateSubmit({ ...base, prompt: "cat", needsStartImage: false })
    ).toEqual({ action: "submit", blueprintId: "bp1" })
    // An inpaint Blueprint also needs a mask or outpaint on that image.
    expect(planGenerateSubmit({ ...base, needsMask: true })).toEqual({
      action: "need-mask",
    })
    expect(
      planGenerateSubmit({ ...base, needsStartImage: true, needsMask: true })
    ).toEqual({ action: "need-start-image" })
    expect(
      planGenerateSubmit({ ...base, prompt: "cat", needsMask: false })
    ).toEqual({ action: "submit", blueprintId: "bp1" })
  })

  it("lets a Vary, inpaint or outpaint go without a prompt", () => {
    const base = {
      catalogReady: true,
      blueprintId: "bp1",
      installed: true,
      detailState: "ready" as const,
      prompt: "  ",
    }
    // The start image guides it: an empty prompt with a mask fills from the
    // surroundings, which is how an object is removed.
    expect(planGenerateSubmit({ ...base, hasStartImage: true })).toEqual({
      action: "submit",
      blueprintId: "bp1",
    })
    // A plain generate still needs words to go on.
    expect(planGenerateSubmit({ ...base, hasStartImage: false })).toEqual({
      action: "need-prompt",
    })
    // The image's own gates still come first.
    expect(
      planGenerateSubmit({ ...base, hasStartImage: true, needsMask: true })
    ).toEqual({ action: "need-mask" })
  })

  it("asks for a ControlNet model before a control image is sent", () => {
    const base = {
      catalogReady: true,
      blueprintId: "bp1",
      installed: true,
      detailState: "ready" as const,
      prompt: "",
    }
    // Before the prompt: without a model the control image would be dropped.
    expect(planGenerateSubmit({ ...base, needsControlNetModel: true })).toEqual(
      { action: "need-controlnet-model" }
    )
    // The start image an img2img Blueprint needs comes first.
    expect(
      planGenerateSubmit({
        ...base,
        needsStartImage: true,
        needsControlNetModel: true,
      })
    ).toEqual({ action: "need-start-image" })
    expect(
      planGenerateSubmit({
        ...base,
        prompt: "cat",
        needsControlNetModel: false,
      })
    ).toEqual({ action: "submit", blueprintId: "bp1" })
  })

  it("offers the style models before a style reference is sent", () => {
    const base = {
      catalogReady: true,
      blueprintId: "bp1",
      installed: true,
      detailState: "ready" as const,
      prompt: "",
    }
    const row = makeControlModel({ id: "style-flux-redux" })
    // Before the prompt: the job would fail once its turn came.
    expect(planGenerateSubmit({ ...base, missingStyleModels: row })).toEqual({
      action: "install-style-models-first",
      row,
    })
    // A ControlNet model to pick comes first: it is picked here, not downloaded.
    expect(
      planGenerateSubmit({
        ...base,
        needsControlNetModel: true,
        missingStyleModels: row,
      })
    ).toEqual({ action: "need-controlnet-model" })
    expect(
      planGenerateSubmit({ ...base, prompt: "cat", missingStyleModels: null })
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
  it("starts a fresh lane or enqueues behind the Job holding the lane", () => {
    expect(planGenerateLane({ generating: false, laneHeld: false })).toEqual({
      action: "start-lane",
      followLive: true,
    })
    expect(planGenerateLane({ generating: true, laneHeld: false })).toEqual({
      action: "start-lane",
      followLive: false,
    })
    expect(planGenerateLane({ generating: false, laneHeld: true })).toEqual({
      action: "enqueue",
      followLive: true,
    })
    expect(planGenerateLane({ generating: true, laneHeld: true })).toEqual({
      action: "enqueue",
      followLive: false,
    })
  })
})

describe("finishGenerateLane", () => {
  it("keeps the live preview while other generate Jobs remain", () => {
    expect(
      finishGenerateLane({
        jobId: "a",
        queue: [
          item({ jobId: "a", kind: "generate" }),
          item({ jobId: "b", kind: "generate" }),
        ],
      })
    ).toEqual({
      queue: [item({ jobId: "b", kind: "generate" })],
      clearPreview: false,
    })
    expect(
      finishGenerateLane({
        jobId: "b",
        queue: [
          item({ jobId: "b", kind: "generate" }),
          item({ jobId: "t", kind: "prompt-tools" }),
        ],
      })
    ).toEqual({
      queue: [item({ jobId: "t", kind: "prompt-tools" })],
      clearPreview: true,
    })
  })

  it("applies finish onto a host", () => {
    const store = {
      jobQueue: [item({ jobId: "a", kind: "generate" })],
      setJobQueue: vi.fn(),
      dropGenProgress: vi.fn(),
      clearLivePreview: vi.fn(),
    }
    finishGenerateJob(() => store, "a")
    expect(store.setJobQueue).toHaveBeenCalledWith([])
    expect(store.dropGenProgress).toHaveBeenCalledWith("a")
    expect(store.clearLivePreview).toHaveBeenCalled()
  })
})

describe("gpuLaneHolder", () => {
  it("finds the running or paused Job of any kind", () => {
    const waiting = item({ jobId: "q", kind: "generate" })
    expect(gpuLaneHolder([waiting])).toBeUndefined()
    const paused = item({ jobId: "p", kind: "prompt-tools", status: "paused" })
    expect(gpuLaneHolder([paused, waiting])).toBe(paused)
    const running = item({ jobId: "r", kind: "generate", status: "running" })
    expect(gpuLaneHolder([running, waiting])).toBe(running)
  })
})

describe("readGenerateLane", () => {
  it("reads running, paused, queued and idle from the queue", () => {
    expect(
      readGenerateLane([
        item({ jobId: "run", kind: "generate", status: "running" }),
        item({ jobId: "q", kind: "generate" }),
      ])
    ).toEqual({ state: "running", jobId: "run" })
    // A paused job holds the lane but is not generating.
    expect(
      readGenerateLane([
        item({ jobId: "p", kind: "generate", status: "paused" }),
        item({ jobId: "q", kind: "generate" }),
      ])
    ).toEqual({ state: "paused", jobId: "p" })
    expect(readGenerateLane([item({ jobId: "q", kind: "generate" })])).toEqual({
      state: "queued",
      jobId: null,
    })
    // Waiting behind another kind of job (running or paused) is still queued.
    expect(
      readGenerateLane([
        item({ jobId: "t", kind: "prompt-tools", status: "paused" }),
        item({ jobId: "q", kind: "generate" }),
      ])
    ).toEqual({ state: "queued", jobId: null })
    expect(
      readGenerateLane([
        item({ jobId: "t", kind: "prompt-tools", status: "running" }),
      ])
    ).toEqual({ state: "idle", jobId: null })
    expect(readGenerateLane([])).toEqual({ state: "idle", jobId: null })
  })
})

describe("jobs Chat queued", () => {
  const chat = { threadId: "t1", messageId: "m1" }

  it("are never on the stage's lane, though they hold the GPU", () => {
    for (const kind of ["generate", "upscale", "remove-background"] as const) {
      expect(onImageLane({ kind })).toBe(true)
      expect(onImageLane({ kind, chat })).toBe(false)
    }
    expect(onImageLane({ kind: "chat" })).toBe(false)

    const step = item({ jobId: "c", kind: "generate", status: "running", chat })
    expect(readGenerateLane([step])).toEqual({ state: "idle", jobId: null })
    expect(
      readGenerateLane([
        item({ jobId: "c", kind: "upscale", status: "paused", chat }),
      ])
    ).toEqual({ state: "idle", jobId: null })
    expect(
      readGenerateLane([item({ jobId: "c", kind: "generate", chat })])
    ).toEqual({ state: "idle", jobId: null })
    // Image's own generate waits behind the chat step, like behind any other job.
    expect(
      readGenerateLane([step, item({ jobId: "g", kind: "generate" })])
    ).toEqual({ state: "queued", jobId: null })
    expect(gpuLaneHolder([step])).toBe(step)
    expect(
      viewGenerateLane({
        queue: [step],
        genStep: { jobId: "c", step: 3, max: 8 },
        genStatus: { jobId: "c", message: "Making…" },
      })
    ).toEqual({ state: "idle", message: null, step: null, max: null })
  })

  it("don't keep the live preview once Image's last generate finishes", () => {
    expect(
      finishGenerateLane({
        jobId: "g",
        queue: [
          item({ jobId: "g", kind: "generate" }),
          item({ jobId: "c", kind: "generate", chat }),
        ],
      }).clearPreview
    ).toBe(true)
  })
})

describe("an upscale of a gallery image", () => {
  it("runs on the generate lane, like a generate", () => {
    expect(onGenerateLane("generate")).toBe(true)
    expect(onGenerateLane("upscale")).toBe(true)
    expect(onGenerateLane("prompt-tools")).toBe(false)
    // Remove background saves a gallery image like an upscale; Select by name only
    // hands a mask to the editor.
    expect(onGenerateLane("remove-background")).toBe(true)
    expect(onGenerateLane("select-mask")).toBe(false)

    const upscale = item({ jobId: "u", kind: "upscale", status: "running" })
    expect(readGenerateLane([upscale])).toEqual({
      state: "running",
      jobId: "u",
    })
    expect(
      readGenerateLane([
        item({ jobId: "u", kind: "upscale", status: "paused" }),
      ])
    ).toEqual({ state: "paused", jobId: "u" })
    expect(readGenerateLane([item({ jobId: "u", kind: "upscale" })])).toEqual({
      state: "queued",
      jobId: null,
    })
    expect(
      viewGenerateLane({
        queue: [upscale],
        genStep: { jobId: "u", step: 3, max: 8 },
        genStatus: { jobId: "u", message: "Upscaling…" },
      })
    ).toEqual({ state: "running", message: "Upscaling…", step: 3, max: 8 })
  })

  it("keeps the live preview while an upscale still waits, and finishes like a generate", () => {
    expect(
      finishGenerateLane({
        jobId: "g",
        queue: [
          item({ jobId: "g", kind: "generate" }),
          item({ jobId: "u", kind: "upscale" }),
        ],
      }).clearPreview
    ).toBe(false)
    expect(
      planGenerateJobUpdate({
        id: "u",
        kind: "upscale",
        status: "failed",
        error: "Download 4x UltraSharp first",
      })
    ).toEqual({
      action: "finish",
      notify: "failed",
      message: "Download 4x UltraSharp first",
    })
    expect(
      planGenerateJobUpdate({ id: "u", kind: "upscale", status: "completed" })
    ).toEqual({ action: "finish", notify: null })
  })
})

describe("viewGenerateLane", () => {
  const running = item({ jobId: "g", kind: "generate", status: "running" })

  it("is empty when idle and says why when waiting or paused", () => {
    expect(
      viewGenerateLane({ queue: [], genStep: null, genStatus: null })
    ).toEqual({ state: "idle", message: null, step: null, max: null })
    expect(
      viewGenerateLane({
        queue: [item({ jobId: "q", kind: "generate" })],
        genStep: null,
        genStatus: null,
      })
    ).toEqual({
      state: "queued",
      message: "Waiting in the queue",
      step: null,
      max: null,
    })
  })

  it("drops the last step of a paused Job instead of freezing on it", () => {
    expect(
      viewGenerateLane({
        queue: [item({ jobId: "g", kind: "generate", status: "paused" })],
        genStep: { jobId: "g", step: 12, max: 30 },
        genStatus: { jobId: "g", message: "Generating…" },
      })
    ).toEqual({ state: "paused", message: "Paused", step: null, max: null })
  })

  it("shows the running Job's stage line and step", () => {
    expect(
      viewGenerateLane({ queue: [running], genStep: null, genStatus: null })
    ).toEqual({ state: "running", message: "Starting…", step: null, max: null })
    expect(
      viewGenerateLane({
        queue: [running],
        genStep: null,
        genStatus: { jobId: "g", message: "Installing Ultimate SD Upscale…" },
      })
    ).toEqual({
      state: "running",
      message: "Installing Ultimate SD Upscale…",
      step: null,
      max: null,
    })
    expect(
      viewGenerateLane({
        queue: [running],
        genStep: { jobId: "g", step: 3, max: 20 },
        genStatus: { jobId: "g", message: "Generating…" },
      })
    ).toEqual({ state: "running", message: "Generating…", step: 3, max: 20 })
  })

  it("ignores step and status left by another Job", () => {
    expect(
      viewGenerateLane({
        queue: [running],
        genStep: { jobId: "old", step: 19, max: 20 },
        genStatus: { jobId: "old", message: "Generating…" },
      })
    ).toEqual({ state: "running", message: "Starting…", step: null, max: null })
    expect(
      viewGenerateLane({
        queue: [running],
        genStep: { jobId: "g", step: 0, max: 0 },
        genStatus: { jobId: "g", message: "" },
      })
    ).toEqual({ state: "running", message: "Starting…", step: null, max: null })
  })
})

describe("planGenerateProgress", () => {
  it("keeps upscale, queue, run, pausing and cancelling lines as status", () => {
    for (const stage of [
      "upscale",
      "queue",
      "run",
      "pausing",
      "cancelling",
    ] as const) {
      expect(planGenerateProgress({ stage, jobId: "g", message: "m" })).toEqual(
        { action: "status", jobId: "g", message: "m" }
      )
    }
    expect(planGenerateProgress({ stage: "queue", jobId: "g" })).toEqual({
      action: "status",
      jobId: "g",
      message: "",
    })
  })

  it("drops a paused Job's progress", () => {
    expect(planGenerateProgress({ stage: "paused", jobId: "g" })).toEqual({
      action: "paused",
      jobId: "g",
    })
  })

  it("maps Engine progress onto lane actions", () => {
    expect(
      planGenerateProgress({
        stage: "start",
        jobId: "g",
        message: "boot",
      })
    ).toEqual({ action: "runtime-start", jobId: "g", message: "boot" })
    expect(planGenerateProgress({ stage: "start", jobId: "g" })).toEqual({
      action: "runtime-start",
      jobId: "g",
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
        kind: "prompt-tools",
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
