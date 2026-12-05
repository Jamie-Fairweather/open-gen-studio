import { beforeEach, describe, expect, it, vi } from "vitest"

const host = await vi.hoisted(async () => {
  const { makeJob } = await import("@/test/fixtures")
  return {
    gallerySrc: vi.fn((p: string) => `asset://${p}`),
    generateImages: vi.fn(async () => [makeJob({ id: "newjob" })]),
    cancelJob: vi.fn(async (id: string) =>
      makeJob({ id, status: "cancelled" })
    ),
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("./session-persist", () => ({
  flushPersistImageSession: vi.fn(),
  schedulePersistImageSession: vi.fn(),
}))

import { notifyHostError } from "@/lib/host-error"
import { notify, notifyInfo } from "@/lib/notify"
import { finishGenerateJob } from "@/lib/generate-lane"
import type { JobQueueItem } from "@/lib/host"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeJob } from "@/test/fixtures"
import { selectGenerateLane, selectGenerating } from "../selectors/select-lane"

function makeQueueItem(
  partial: Partial<JobQueueItem> & Pick<JobQueueItem, "jobId">
): JobQueueItem {
  return {
    kind: "generate",
    label: partial.jobId,
    status: "queued",
    stopping: null,
    prompt: null,
    meta: null,
    batch: null,
    ...partial,
  }
}

function readyBp(partial: Record<string, unknown> = {}) {
  return {
    id: "bp1",
    category: "image",
    modelsReady: 1,
    modelCount: 1,
    ...partial,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
})

describe("createGenerationSlice", () => {
  it("preview helpers, generate gates, and setters", async () => {
    const store = createTestStudioStore()
    let s = store.getState()

    s.applySize("16:9", 1280)
    expect(store.getState().controlValues).toMatchObject({
      width: expect.any(Number),
      height: expect.any(Number),
    })

    s.queueLivePreview("/a.png")
    expect(store.getState().livePreviewSrc).toContain("asset://")
    store.setState({ followLive: true })
    store.getState().queueLivePreview("/b.png")
    expect(store.getState().pendingPreviewSrc).toContain("asset://")
    const pending = store.getState().pendingPreviewSrc!
    store.getState().promotePendingPreview(pending)
    expect(store.getState().pendingPreviewSrc).toBeNull()
    store.getState().promotePendingPreview("other")
    store.getState().clearLivePreview()
    store.getState().enterFollowLive()

    await store.getState().handleGenerate()
    expect(notifyInfo).toHaveBeenCalled()

    store.setState({ blueprintsLoaded: true, blueprints: [], selectedId: null })
    await store.getState().handleGenerate()
    expect(store.getState().pickerOpen).toBe(true)

    store.setState({
      blueprints: [readyBp({ modelsReady: 0, modelCount: 2 }) as never],
      selectedId: "bp1",
      pickerOpen: false,
    })
    await store.getState().handleGenerate()
    expect(notifyInfo).toHaveBeenCalled()

    store.setState({
      blueprints: [readyBp() as never],
      prompt: "  ",
      pickerOpen: false,
    })
    await store.getState().handleGenerate()
    expect(notifyInfo).toHaveBeenCalled()

    // Detail still loading (or another Blueprint's): wait, never send the mix.
    store.setState({
      blueprints: [readyBp() as never],
      prompt: "cat",
      detail: { id: "other", arch: "sdxl", controls: [] } as never,
      detailLoad: { id: "bp1", status: "loading" },
      jobQueue: [],
    })
    await store.getState().handleGenerate()
    expect(host.generateImages).not.toHaveBeenCalled()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Loading blueprint",
      expect.any(String),
      "generate"
    )

    // A failed load with nothing applied: Generate retries the load.
    store.setState({ detailLoad: { id: "bp1", status: "failed" } })
    const token = store.getState().detailReloadToken
    await store.getState().handleGenerate()
    expect(host.generateImages).not.toHaveBeenCalled()
    expect(store.getState().detailReloadToken).toBe(token + 1)

    store.setState({
      detail: { id: "bp1", arch: "flux", controls: [] } as never,
      detailLoad: null,
    })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalled()

    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalledTimes(2)
    expect(store.getState().lastQueuedJobId).toBe("newjob")

    store.setState({
      blueprints: [readyBp({ modelCount: 0, modelsReady: 0 }) as never],
      prompt: "cat",
      pickerOpen: false,
    })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalledTimes(3)

    store.setState({
      blueprints: [
        readyBp({ modelsReady: undefined, modelCount: undefined }) as never,
      ],
      selectedId: "bp1",
      prompt: "cat",
      pickerOpen: false,
    })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalledTimes(3)

    store.setState({
      blueprints: [readyBp() as never],
      prompt: "cat",
      detail: { id: "bp1", arch: "flux", controls: [] } as never,
      jobQueue: [],
    })
    host.generateImages.mockRejectedValueOnce(new Error("gen"))
    await store.getState().handleGenerate()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Generation failed"
    )

    s = store.getState()
    s.setPrompt("p")
    s.setControlValues({ a: 1 })
    s.setGenStep({ jobId: "j", step: 1, max: 2 })
    s.setGenStatus({ jobId: "j", message: "Generating…" })
    s.setAspectId("1:1")
    s.setSideLength(512)
    store.setState({ followLive: false, livePreviewSrc: null })
    store.getState().queueLivePreview("/c.png")
  })

  it("queues the batch count and watches a batch as a grid", async () => {
    const store = createTestStudioStore()
    store.setState({
      blueprintsLoaded: true,
      blueprints: [readyBp() as never],
      selectedId: "bp1",
      detail: { id: "bp1", arch: "flux", controls: [] } as never,
      prompt: "cat",
      jobQueue: [],
    })
    store.getState().setBatchCount(4)
    host.generateImages.mockResolvedValueOnce([
      makeJob({ id: "b1" }),
      makeJob({ id: "b2" }),
      makeJob({ id: "b3" }),
      makeJob({ id: "b4" }),
    ])
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalledWith(
      "bp1",
      expect.objectContaining({ prompt: "cat" }),
      4
    )
    expect(store.getState().stageView).toBe("grid")
    expect(store.getState().followLive).toBe(true)
    expect(store.getState().lastQueuedJobId).toBe("b1")

    // One image shows alone again.
    store.getState().setBatchCount(1)
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.any(Object),
      1
    )
    expect(store.getState().stageView).toBe("single")

    // Add to queue (another generate is being watched) leaves the stage alone.
    store.setState({
      jobQueue: [makeQueueItem({ jobId: "run", status: "running" })],
      stageView: "single",
      followLive: false,
    })
    store.getState().setBatchCount(3)
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenLastCalledWith(
      "bp1",
      expect.any(Object),
      3
    )
    expect(store.getState().stageView).toBe("single")
  })

  it("puts a library prompt in the bar, keeping the negative unless it has one", () => {
    const store = createTestStudioStore()
    store.getState().setPrompt("old")
    store.getState().setControlValues({ negative: "blurry", steps: 20 })

    store
      .getState()
      .applyLibraryPrompt({ prompt: "a {red|blue} fox", negative: "" })
    expect(store.getState().prompt).toBe("a {red|blue} fox")
    expect(store.getState().controlValues).toEqual({
      negative: "blurry",
      steps: 20,
    })

    store.getState().applyLibraryPrompt({ prompt: "a cat", negative: "dark" })
    expect(store.getState().prompt).toBe("a cat")
    expect(store.getState().controlValues).toEqual({
      negative: "dark",
      steps: 20,
    })
  })

  it("keeps the batch count in range", () => {
    const store = createTestStudioStore()
    expect(store.getState().batchCount).toBe(1)
    store.getState().setBatchCount(99)
    expect(store.getState().batchCount).toBe(8)
    store.getState().setBatchCount((n) => n - 20)
    expect(store.getState().batchCount).toBe(1)
    store.getState().setBatchCount(Number.NaN)
    expect(store.getState().batchCount).toBe(1)
  })

  it("a size picked on the size picker becomes the user's", () => {
    const store = createTestStudioStore()
    expect(store.getState().sizeChosen).toBe(false)
    // A Blueprint's default size landing is not a choice.
    store.getState().setAspectId("1:1")
    store.getState().setSideLength(512)
    expect(store.getState().sizeChosen).toBe(false)
    store.getState().applySize("16:9", 1024)
    expect(store.getState().sizeChosen).toBe(true)
  })

  it("sends the upscale model the Refine menu shows when the stored id is stale", async () => {
    const store = createTestStudioStore()
    store.setState({
      blueprintsLoaded: true,
      blueprints: [readyBp() as never],
      selectedId: "bp1",
      detail: { id: "bp1", arch: "flux", controls: [] } as never,
      prompt: "cat",
      upscaleEnabled: true,
      upscaleModelId: "removed-model",
      upscaleModels: [
        { id: "4x-UltraSharp", ready: true },
        { id: "4x-nomos2-hq-dat2", ready: true },
      ] as never,
    })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalledWith(
      "bp1",
      expect.objectContaining({
        upscale: expect.objectContaining({ modelId: "4x-nomos2-hq-dat2" }),
      }),
      1
    )
  })

  it("offers Install first for a missing LoRA or upscaler instead of queueing", async () => {
    const store = createTestStudioStore()
    const install = vi.fn(async () => {})
    store.setState({
      blueprintsLoaded: true,
      blueprints: [readyBp() as never],
      selectedId: "bp1",
      detail: {
        id: "bp1",
        arch: "flux",
        controls: [],
        capabilities: { loras: true },
      } as never,
      prompt: "cat",
      loraStack: [{ id: "detail", strength: 1 }],
      loraPacks: [
        {
          id: "detail",
          name: "Detail",
          source: "mine",
          variants: [{ arch: "flux", ready: false }],
        },
      ] as never,
      upscaleEnabled: true,
      upscaleModelId: "4x-ultrasharp",
      upscaleModels: [
        { id: "4x-ultrasharp", name: "4x UltraSharp", ready: false },
      ] as never,
      beginMissingModelsInstall: install,
    })

    await store.getState().handleGenerate()
    expect(host.generateImages).not.toHaveBeenCalled()
    expect(store.getState().jobQueue).toEqual([])
    const missing = {
      loras: [{ id: "detail", name: "Detail", arch: "flux" }],
      upscaler: { id: "4x-ultrasharp", name: "4x UltraSharp" },
    }
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({
        id: "generate",
        title: "Install first",
        action: expect.objectContaining({ label: "Install" }),
      })
    )
    const toast = vi.mocked(notify).mock.calls.at(-1)![0]
    toast.action!.onClick()
    expect(install).toHaveBeenCalledWith(missing)

    // Once both are installed, the same click queues the job.
    store.setState({
      loraPacks: [
        {
          id: "detail",
          name: "Detail",
          source: "mine",
          variants: [{ arch: "flux", ready: true }],
        },
      ] as never,
      upscaleModels: [
        { id: "4x-ultrasharp", name: "4x UltraSharp", ready: true },
      ] as never,
    })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalledWith(
      "bp1",
      expect.objectContaining({
        loras: [{ id: "detail", strength: 1 }],
        upscale: expect.objectContaining({ modelId: "4x-ultrasharp" }),
      }),
      1
    )
  })
})

describe("generate lane in the store", () => {
  function readyStore() {
    const store = createTestStudioStore()
    store.setState({
      blueprintsLoaded: true,
      blueprints: [readyBp() as never],
      selectedId: "bp1",
      detail: { id: "bp1", arch: "flux", controls: [] } as never,
      prompt: "cat",
    })
    return store
  }

  it("a failed Add to queue leaves the running job's lane and preview alone", async () => {
    const store = readyStore()
    const running = makeQueueItem({ jobId: "run1", status: "running" })
    store.setState({
      jobQueue: [running],
      followLive: false,
      livePreviewSrc: "asset://live.png",
      genStep: { jobId: "run1", step: 4, max: 20 },
    })
    host.generateImages.mockRejectedValueOnce(new Error("nope"))
    await store.getState().handleGenerate()

    const state = store.getState()
    expect(state.jobQueue).toEqual([running])
    expect(selectGenerating(state)).toBe(true)
    expect(selectGenerateLane(state)).toMatchObject({
      state: "running",
      step: 4,
      max: 20,
    })
    expect(state.livePreviewSrc).toBe("asset://live.png")
    expect(state.followLive).toBe(false)
  })

  it("a job that fails before Generate returns leaves the lane idle", async () => {
    const store = readyStore()
    host.generateImages.mockImplementationOnce(async () => {
      // jobs://queue shows it, then it fails and is pruned, all before the
      // command resolves.
      store
        .getState()
        .setJobQueue([makeQueueItem({ jobId: "fast", status: "running" })])
      finishGenerateJob(() => store.getState(), "fast")
      return [makeJob({ id: "fast" })]
    })
    await store.getState().handleGenerate()

    const state = store.getState()
    expect(state.jobQueue).toEqual([])
    expect(selectGenerateLane(state).state).toBe("idle")
    expect(selectGenerating(state)).toBe(false)
  })

  it("queues behind a paused job without blanking its preview", async () => {
    const store = readyStore()
    store.setState({
      jobQueue: [makeQueueItem({ jobId: "p", status: "paused" })],
      followLive: true,
      livePreviewSrc: "asset://paused.png",
    })
    await store.getState().handleGenerate()
    expect(host.generateImages).toHaveBeenCalled()
    expect(store.getState().livePreviewSrc).toBe("asset://paused.png")
    expect(selectGenerateLane(store.getState()).state).toBe("paused")
  })

  it("drops step and status only for the given job", () => {
    const store = createTestStudioStore()
    store.setState({
      genStep: { jobId: "a", step: 1, max: 2 },
      genStatus: { jobId: "b", message: "Generating…" },
    })
    store.getState().dropGenProgress("a")
    expect(store.getState().genStep).toBeNull()
    expect(store.getState().genStatus).toEqual({
      jobId: "b",
      message: "Generating…",
    })
    store.getState().dropGenProgress("b")
    expect(store.getState().genStatus).toBeNull()
  })
})

describe("cancelling the image being made", () => {
  it("cancels the generate holding the lane, running or paused", async () => {
    const store = createTestStudioStore()
    for (const status of ["running", "paused"] as const) {
      host.cancelJob.mockClear()
      store.setState({
        jobQueue: [
          makeQueueItem({ jobId: "held", status }),
          makeQueueItem({ jobId: "waiting" }),
        ],
      })
      await store.getState().cancelGenerate()
      expect(host.cancelJob).toHaveBeenCalledTimes(1)
      expect(host.cancelJob).toHaveBeenCalledWith("held")
    }
  })

  it("leaves waiting generates and other kinds of Job alone", async () => {
    const store = createTestStudioStore()
    store.setState({
      jobQueue: [
        makeQueueItem({
          jobId: "tool",
          kind: "prompt-tools",
          status: "running",
        }),
        makeQueueItem({ jobId: "waiting" }),
      ],
    })
    await store.getState().cancelGenerate()
    store.setState({ jobQueue: [] })
    await store.getState().cancelGenerate()
    expect(host.cancelJob).not.toHaveBeenCalled()
  })

  it("says so when the cancel fails", async () => {
    const store = createTestStudioStore()
    store.setState({
      jobQueue: [makeQueueItem({ jobId: "held", status: "running" })],
    })
    host.cancelJob.mockRejectedValueOnce(new Error("gone"))
    await store.getState().cancelGenerate()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't cancel the image"
    )
  })
})
