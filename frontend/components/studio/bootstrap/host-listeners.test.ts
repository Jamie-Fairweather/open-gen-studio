import { beforeEach, describe, expect, it, vi } from "vitest"
import { withErrorText } from "@/test/mocks/host-error"

const cbs = await vi.hoisted(async () => {
  const { makeBlueprint, makeLoraPack, makeRuntimeInstall, makeUpscaler } =
    await import("@/test/fixtures")
  // A fake host event channel. `on` accepts any real `on*` handler; `emit`
  // deliberately takes loose payloads so tests can send partial events to
  // drive each branch of the listeners.
  type Handler = (...args: never[]) => void
  const make = () => {
    let cb: Handler | null = null
    return {
      on: vi.fn(async (fn: Handler) => {
        cb = fn
        return () => {
          cb = null
        }
      }),
      emit: (...args: unknown[]) => cb?.(...(args as never[])),
      get: () => cb,
    }
  }
  return {
    probe: make(),
    sizes: make(),
    catalog: make(),
    bpUpdated: make(),
    dlManager: make(),
    dlProgress: make(),
    runtimes: make(),
    rtProgress: make(),
    jobs: make(),
    jobProgress: make(),
    jobQueue: make(),
    gallery: make(),
    galleryAdd: make(),
    galleryDel: make(),
    loras: make(),
    upscalers: make(),
    customNodes: make(),
    listBlueprints: vi.fn(async () => [makeBlueprint({ id: "bp1" })]),
    listLoras: vi.fn(async () => [makeLoraPack({ id: "l1" })]),
    listUpscalers: vi.fn(async () => [makeUpscaler({ id: "u1" })]),
    usduNodeReady: vi.fn(async () => true),
    listJobQueue: vi.fn(async () => ({ seq: 0, items: [] })),
    startComfyui: vi.fn(async () =>
      makeRuntimeInstall({
        id: "r1",
        status: "starting",
        installPath: "C:/comfy",
      })
    ),
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    onBlueprintProbe: cbs.probe.on,
    onBlueprintSizes: cbs.sizes.on,
    onCatalogProgress: cbs.catalog.on,
    onBlueprintsUpdated: cbs.bpUpdated.on,
    onDownloadManager: cbs.dlManager.on,
    onDownloadProgress: cbs.dlProgress.on,
    onRuntimesUpdated: cbs.runtimes.on,
    onRuntimeProgress: cbs.rtProgress.on,
    onJobsUpdated: cbs.jobs.on,
    onJobProgress: cbs.jobProgress.on,
    onJobQueue: cbs.jobQueue.on,
    onGalleryUpdated: cbs.gallery.on,
    onGalleryAdded: cbs.galleryAdd.on,
    onGalleryDeleted: cbs.galleryDel.on,
    onLorasUpdated: cbs.loras.on,
    onUpscalersUpdated: cbs.upscalers.on,
    onCustomNodesUpdated: cbs.customNodes.on,
    listBlueprints: cbs.listBlueprints,
    listLoras: cbs.listLoras,
    listUpscalers: cbs.listUpscalers,
    usduNodeReady: cbs.usduNodeReady,
    listJobQueue: cbs.listJobQueue,
    startComfyui: cbs.startComfyui,
  })
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("@/lib/download-thresholds", () => ({
  MIN_ETA_SPEED_BPS: 1,
}))

vi.mock("@/components/studio/store", async () => {
  const { createTestStudioStore } = await import("@/test/create-test-store")
  const store = createTestStudioStore()
  return {
    useStudioStore: Object.assign(() => store.getState(), {
      getState: () => store.getState(),
      setState: store.setState.bind(store),
    }),
  }
})

import { notifyHostError } from "@/lib/host-error"
import {
  notify,
  notifyInfo,
  notifyProgress,
  notifySuccess,
  notifyUpdate,
} from "@/lib/notify"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeLoraPack } from "@/test/fixtures"
import { cleanupHostListeners, registerHostListeners } from "./host-listeners"
import { laneCancelledMessage, laneFailureTitle } from "./host-listeners-jobs"
import { blueprintSession } from "@/lib/blueprint-session/state"
import { useStudioStore } from "@/components/studio/store"
import { selectGenerateLane } from "@/components/studio/selectors/select-lane"

beforeEach(() => {
  vi.clearAllMocks()
  blueprintSession.preferredBlueprintId = null
})

const BLUEPRINT = { kind: "blueprint", id: "official@flux" } as const
const LORA = { kind: "lora", id: "l1", arch: "flux" } as const
const upscaleSpec = (id: string) => ({ kind: "upscale", id }) as const
const PROMPT_TOOLS = { kind: "prompt-tools", provider: "qwenvl" } as const
const RUNTIME = { kind: "runtime", engine: "comfyui" } as const

describe("registerHostListeners", () => {
  it("wires all listeners and cleanup", async () => {
    const store = createTestStudioStore()
    const getStore = () => store.getState()
    const handles = registerHostListeners(getStore)
    await vi.waitFor(() => expect(cbs.probe.get()).toBeTruthy())

    cbs.probe.emit({ stage: "start" })
    expect(store.getState().sizesProbing).toBe(true)
    cbs.sizes.emit([{ id: "bp1", category: "image" }])
    expect(store.getState().blueprints).toHaveLength(1)
    cbs.catalog.emit({ spec: BLUEPRINT, stage: "done", message: "ok" })
    cbs.catalog.emit({ spec: BLUEPRINT, stage: "error", message: "e" })
    cbs.catalog.emit({ spec: BLUEPRINT, stage: "cancelled", message: "x" })
    expect(notifyHostError).toHaveBeenCalledWith(
      "e",
      "Blueprint install failed"
    )
    cbs.bpUpdated.emit()
    await vi.waitFor(() => expect(cbs.listBlueprints).toHaveBeenCalled())
    cbs.listBlueprints.mockRejectedValueOnce(new Error("bp"))
    cbs.bpUpdated.emit()
    await vi.waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("bp"),
        "Couldn't reload Blueprints"
      )
    )
    cbs.listBlueprints.mockRejectedValueOnce("bp-str")
    cbs.bpUpdated.emit()
    await vi.waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("bp-str"),
        "Couldn't reload Blueprints"
      )
    )

    cbs.dlManager.emit({
      active: { kind: "runtime", spec: { kind: "runtime", engine: "comfyui" } },
      paused: [],
      queued: [],
      history: [],
    })
    const perf = vi.spyOn(performance, "now")
    perf.mockReturnValueOnce(0)
    cbs.dlProgress.emit({
      downloaded: 0,
      total: 1_000_000,
      status: "downloading",
      url: "https://a/file",
    })
    perf.mockReturnValueOnce(6_000)
    cbs.dlProgress.emit({
      downloaded: 500_000,
      total: 1_000_000,
      status: "downloading",
      url: "https://a/file",
    })
    expect(store.getState().runtimeMessage).toContain("ETA")
    cbs.dlProgress.emit({
      downloaded: 100,
      total: 100,
      status: "done",
      url: "https://a/file",
    })
    expect(store.getState().runtimeMessage).toBe("Download complete")
    cbs.dlProgress.emit({
      downloaded: 10,
      total: null,
      status: "downloading",
      url: "https://a/file",
    })
    perf.mockRestore()
    cbs.dlManager.emit({ active: null, paused: [], queued: [], history: [] })

    const rt = {
      id: "r1",
      engine: "comfyui",
      installState: "installing",
      status: "stopped",
      error: null,
      lastStartError: null,
    }
    cbs.runtimes.emit(rt)
    expect(store.getState().runtimeBusy).toBe(true)
    cbs.runtimes.emit({ ...rt, installState: "installed" })
    expect(store.getState().runtimeBusy).toBe(false)
    cbs.runtimes.emit({ ...rt, installState: "installed", status: "running" })
    expect(store.getState().comfyHealthy).toBe(true)
    // Start timed out: process down, install untouched, no install-failed state.
    cbs.runtimes.emit({
      ...rt,
      installState: "installed",
      status: "stopped",
      lastStartError: "boom",
    })
    expect(store.getState().comfyHealthy).toBe(false)
    expect(store.getState().runtimeMessage).toBe("ComfyUI didn't start")
    cbs.runtimes.emit({ ...rt, installState: "failed", error: "bad" })
    expect(store.getState().runtimeBusy).toBe(false)
    store.setState({
      downloadSnapshot: {
        active: { kind: "runtime" } as never,
        paused: [],
        queued: [],
        history: [],
      },
    })
    cbs.runtimes.emit({ ...rt, id: "r2", installState: "installed" })

    cbs.rtProgress.emit({ stage: "download", message: "d" })
    cbs.catalog.emit({ spec: RUNTIME, stage: "done", message: "ok" })
    vi.mocked(notifyProgress).mockClear()
    cbs.rtProgress.emit({ stage: "start", message: "s" })
    // A quiet auto-start opens no spinner; the starter owns it.
    expect(notifyProgress).not.toHaveBeenCalled()
    cbs.rtProgress.emit({ stage: "ready", message: "r" })
    expect(notifyUpdate).toHaveBeenCalledWith("runtime", {
      title: "Runtime ready",
      description: "r",
      type: "success",
    })
    cbs.rtProgress.emit({ stage: "error", message: "e" })
    expect(notifyHostError).toHaveBeenLastCalledWith("e", "Runtime error", {
      id: "runtime",
    })
    // Custom nodes that couldn't go back: a warning that stays until closed.
    const kept =
      "Your custom nodes are safe in C:/r/.oga_custom_nodes_backup_1."
    cbs.rtProgress.emit({ stage: "warning", message: kept })
    expect(notify).toHaveBeenLastCalledWith(
      expect.objectContaining({
        description: kept,
        type: "warning",
        timeout: 0,
      })
    )

    // ComfyUI dies mid-session: the host's watcher reports it with the log tail.
    store.setState({ comfyHealthy: true, runtimeBusy: true })
    const crash =
      "ComfyUI stopped unexpectedly (exit code 1).\n\nLog (C:/c/oga-comfyui.log):\nCUDA out of memory"
    cbs.rtProgress.emit({ stage: "exited", message: crash })
    expect(store.getState().comfyCrashed).toBe(true)
    expect(store.getState().comfyHealthy).toBe(false)
    expect(store.getState().runtimeBusy).toBe(false)
    expect(store.getState().runtimeMessage).toBe("ComfyUI stopped unexpectedly")
    expect(notifyHostError).toHaveBeenLastCalledWith(
      crash,
      "ComfyUI stopped unexpectedly",
      { id: "runtime" }
    )
    // Any start (Start again, or the next job) ends the crash state.
    cbs.runtimes.emit({ ...rt, installState: "installed", status: "starting" })
    expect(store.getState().comfyCrashed).toBe(false)

    cbs.jobs.emit({
      id: "j1",
      kind: "generate",
      status: "failed",
      error: "x",
    })
    // Explained, with Open logs / Copy diagnostics, under one toast id per job.
    expect(notifyHostError).toHaveBeenLastCalledWith("x", "Generation failed", {
      id: "job-error:j1",
    })
    // An upscale runs on the same lane, and says what failed.
    cbs.jobs.emit({ id: "u1", kind: "upscale", status: "failed", error: "y" })
    expect(notifyHostError).toHaveBeenLastCalledWith("y", "Upscale failed", {
      id: "job-error:u1",
    })
    cbs.jobs.emit({ id: "j2", kind: "generate", status: "cancelled" })
    cbs.jobs.emit({ id: "j3", kind: "other", status: "completed" })
    expect(store.getState().jobQueue).toEqual([])
    store.setState({ jobQueue: [{ jobId: "j3", kind: "other" } as never] })
    cbs.jobs.emit({ id: "j3", kind: "other", status: "failed" })
    expect(store.getState().jobQueue).toEqual([])
    cbs.jobs.emit({ id: "j4", kind: "generate", status: "running" })

    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        jobId: "tool",
      },
    })
    cbs.jobProgress.emit({
      jobId: "tool",
      kind: "prompt-tools",
      stage: "run",
      message: "m",
    })
    expect(store.getState().imageToPrompt.status).toBe("m")

    store.setState({
      imageToPrompt: { ...store.getState().imageToPrompt, jobId: null },
    })
    cbs.jobProgress.emit({ stage: "step", jobId: "g", step: 1, max: 2 })
    cbs.jobProgress.emit({ stage: "step", jobId: "g", step: null, max: 2 })
    cbs.jobProgress.emit({ stage: "preview", previewPath: "/p.png" })
    cbs.jobProgress.emit({ stage: "preview" })
    cbs.jobProgress.emit({ stage: "done", jobId: "g" })
    cbs.jobProgress.emit({ stage: "cancelled", jobId: "g", message: "c" })
    cbs.jobProgress.emit({
      stage: "error",
      jobId: "g",
      kind: "generate",
      message: "e",
    })
    expect(notifyHostError).toHaveBeenLastCalledWith("e", "Generation failed", {
      id: "job-error:g",
    })
    cbs.jobProgress.emit({
      stage: "error",
      jobId: "u",
      kind: "upscale",
      message: "e2",
    })
    expect(notifyHostError).toHaveBeenLastCalledWith("e2", "Upscale failed", {
      id: "job-error:u",
    })
    cbs.jobProgress.emit({ stage: "start", message: "s" })
    cbs.jobProgress.emit({ stage: "run", message: "m" })

    cbs.jobQueue.emit({
      seq: 1,
      items: [{ kind: "generate", status: "running", jobId: "run" }],
    })
    expect(selectGenerateLane(store.getState()).state).toBe("running")
    cbs.jobQueue.emit({
      seq: 2,
      items: [{ kind: "generate", status: "queued", jobId: "q" }],
    })
    cbs.jobQueue.emit({ seq: 3, items: [] })
    cbs.listJobQueue.mockRejectedValueOnce(new Error("q"))

    const gItem = {
      id: "g1",
      path: "a.png",
      jobId: null,
      thumbnailPath: null,
      metadataJson: "{}",
      createdAt: 0,
      favorite: false,
    }
    // A rewrite of a row the list doesn't hold (e.g. a filter hides it) adds nothing.
    cbs.gallery.emit(gItem)
    expect(store.getState().gallery).toHaveLength(0)
    cbs.galleryAdd.emit(gItem)
    expect(store.getState().gallery[0].id).toBe("g1")
    cbs.gallery.emit({ ...gItem, path: "b.png" })
    expect(store.getState().gallery[0].path).toBe("b.png")
    const handleChatGalleryDeleted = vi.fn()
    store.setState({ selectedGalleryId: "g1", handleChatGalleryDeleted })
    cbs.galleryDel.emit("g1")
    expect(store.getState().selectedGalleryId).toBeNull()
    // The open chat thread hears of it too.
    expect(handleChatGalleryDeleted).toHaveBeenCalledWith("g1")
    cbs.galleryDel.emit("missing")

    cbs.loras.emit()
    await vi.waitFor(() => expect(cbs.listLoras).toHaveBeenCalled())
    cbs.listLoras.mockRejectedValueOnce(new Error("l"))
    cbs.loras.emit()
    await vi.waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("l"),
        "Couldn't load LoRAs"
      )
    )
    cbs.listLoras.mockRejectedValueOnce("l-str")
    cbs.loras.emit()
    await vi.waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("l-str"),
        "Couldn't load LoRAs"
      )
    )

    cbs.upscalers.emit()
    store.setState({
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
      runtimes: [{ engine: "other", status: "ready" } as never],
    })
    for (const id of ["usdu", "supir-weights", "other"]) {
      cbs.catalog.emit({ spec: upscaleSpec(id), stage: "done", message: "m" })
    }
    for (const title of [
      "Ultimate SD Upscale ready",
      "SUPIR weights ready",
      "Upscale model ready",
    ]) {
      expect(notifySuccess).toHaveBeenCalledWith(title, undefined)
    }
    cbs.catalog.emit({ spec: upscaleSpec("u"), stage: "error", message: "e" })

    cbs.catalog.emit({ spec: PROMPT_TOOLS, stage: "error", message: "e" })

    cbs.catalog.emit({ spec: LORA, stage: "error", message: "e" })
    cbs.catalog.emit({ spec: LORA, stage: "cancelled", message: "Cancelled" })
    cbs.catalog.emit({ spec: LORA, stage: "done", message: "Ready" })
    await Promise.resolve()

    cleanupHostListeners(handles)
    expect(notifySuccess).toHaveBeenCalled()
    expect(notifyInfo).toHaveBeenCalled()

    // default getStore path (uses mocked useStudioStore)
    const handles2 = registerHostListeners()
    await vi.waitFor(() => expect(cbs.galleryAdd.get()).toBeTruthy())
    cbs.galleryAdd.emit({
      id: "gx",
      path: "x.png",
      jobId: null,
      thumbnailPath: null,
      metadataJson: "{}",
      createdAt: 0,
      favorite: false,
    })
    expect(useStudioStore.getState().gallery.some((g) => g.id === "gx")).toBe(
      true
    )
    cleanupHostListeners(handles2)
  })

  it("reports an optional pack on its own row, never as part of the ComfyUI install", async () => {
    const store = createTestStudioStore()
    store.setState({
      runtimeMessage: "Preparing Python…",
      runtimes: [{ engine: "comfyui", installState: "installing" } as never],
    })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.catalog.get()).toBeTruthy())

    cbs.catalog.emit({
      spec: upscaleSpec("seedvr2-3b"),
      stage: "done",
      message: "Ready",
    })
    cbs.catalog.emit({
      spec: upscaleSpec("seedvr2-3b"),
      stage: "error",
      message: "SeedVR2 download failed",
    })

    expect(notifySuccess).toHaveBeenCalledWith("Upscale model ready", undefined)
    expect(notifyHostError).toHaveBeenCalledWith(
      "SeedVR2 download failed",
      "Upscale install failed"
    )
    expect(store.getState().runtimeMessage).toBe("Preparing Python…")
    cleanupHostListeners(handles)
  })

  it("lists the ControlNet models again however a control-model download ended", async () => {
    const store = createTestStudioStore()
    const refreshControlModels = vi.fn(async () => {})
    store.setState({ refreshControlModels })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.catalog.get()).toBeTruthy())
    const spec = { kind: "control-model", id: "sdxl-union-promax" } as const

    cbs.catalog.emit({ spec, stage: "done", message: "SDXL Union ProMax" })
    expect(notifySuccess).toHaveBeenLastCalledWith(
      "Model ready",
      "SDXL Union ProMax"
    )
    cbs.catalog.emit({ spec, stage: "error", message: "checksum" })
    expect(notifyHostError).toHaveBeenLastCalledWith(
      "checksum",
      "ControlNet model install failed"
    )
    cbs.catalog.emit({ spec, stage: "cancelled", message: "Cancelled" })
    expect(refreshControlModels).toHaveBeenCalledTimes(3)
    expect(refreshControlModels).toHaveBeenCalledWith("sdxl-union-promax")
    // Other rows leave the ControlNet lists alone.
    cbs.catalog.emit({ spec: BLUEPRINT, stage: "done", message: "Flux" })
    expect(refreshControlModels).toHaveBeenCalledTimes(3)
    cleanupHostListeners(handles)
  })

  it("lists the custom nodes again when one is installed or removed", async () => {
    const store = createTestStudioStore()
    const loadCustomNodes = vi.fn(async () => {})
    store.setState({ loadCustomNodes })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.customNodes.get()).toBeTruthy())

    cbs.customNodes.emit("ipadapter")
    expect(loadCustomNodes).toHaveBeenCalledTimes(1)

    // A Retry from Downloads ends like any other row.
    const spec = { kind: "custom-node", id: "controlnet_aux" } as const
    cbs.catalog.emit({
      spec,
      stage: "done",
      message: "ControlNet preprocessors",
    })
    expect(notifySuccess).toHaveBeenLastCalledWith(
      "Ready",
      "ControlNet preprocessors"
    )
    cbs.catalog.emit({ spec, stage: "error", message: "pip failed" })
    expect(notifyHostError).toHaveBeenLastCalledWith(
      "pip failed",
      "Install failed"
    )
    cleanupHostListeners(handles)
  })

  it("toasts how each Catalog install ended, and stays quiet on a cancel", async () => {
    const store = createTestStudioStore()
    store.getState().setLoraPacks([makeLoraPack({ id: "l1", name: "Ink" })])
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.catalog.get()).toBeTruthy())

    // One event for every row kind, named by its spec.
    cbs.catalog.emit({ spec: BLUEPRINT, stage: "done", message: "Flux Dev" })
    expect(notifySuccess).toHaveBeenLastCalledWith(
      "Blueprint ready",
      "Flux Dev"
    )
    cbs.catalog.emit({ spec: LORA, stage: "done", message: "Ready" })
    expect(notifySuccess).toHaveBeenLastCalledWith("LoRA ready", "Ink · Flux.1")
    cbs.catalog.emit({
      spec: upscaleSpec("u1"),
      stage: "done",
      message: "Ready",
    })
    expect(notifySuccess).toHaveBeenLastCalledWith(
      "Upscale model ready",
      undefined
    )
    // The tool's own panel unlocks; no toast repeats it.
    cbs.catalog.emit({
      spec: PROMPT_TOOLS,
      stage: "done",
      message: "Qwen3-VL-8B ready",
    })
    expect(notifySuccess).toHaveBeenCalledTimes(3)

    // Cancelled in Downloads: each row hears its end, and Downloads already says so.
    vi.clearAllMocks()
    for (const spec of [BLUEPRINT, LORA, upscaleSpec("u1"), PROMPT_TOOLS]) {
      cbs.catalog.emit({ spec, stage: "cancelled", message: "Cancelled" })
    }
    expect(notifySuccess).not.toHaveBeenCalled()
    expect(notifyHostError).not.toHaveBeenCalled()
    cleanupHostListeners(handles)
  })

  it("ends the ComfyUI install on its Catalog event, a cancel included", async () => {
    const store = createTestStudioStore()
    store.setState({ runtimeBusy: true, runtimeMessage: "Extracting…" })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.catalog.get()).toBeTruthy())

    // A cancel used to send nothing, so a cancelled reinstall left the card busy.
    cbs.catalog.emit({
      spec: RUNTIME,
      stage: "cancelled",
      message: "Cancelled",
    })
    expect(store.getState().runtimeBusy).toBe(false)
    expect(store.getState().runtimeMessage).toBe("ComfyUI install cancelled")
    expect(notifyHostError).not.toHaveBeenCalled()
    expect(cbs.startComfyui).not.toHaveBeenCalled()

    store.setState({ runtimeBusy: true, comfyHealthy: true })
    cbs.catalog.emit({ spec: RUNTIME, stage: "error", message: "disk full" })
    expect(store.getState().runtimeBusy).toBe(false)
    expect(store.getState().comfyHealthy).toBe(false)
    expect(store.getState().runtimeMessage).toBe("disk full")
    expect(notifyHostError).toHaveBeenLastCalledWith(
      "disk full",
      "ComfyUI install failed",
      { id: "runtime" }
    )

    store.setState({ runtimeBusy: true })
    cbs.catalog.emit({
      spec: RUNTIME,
      stage: "done",
      message: "ComfyUI v1 installed",
    })
    expect(store.getState().runtimeBusy).toBe(false)
    expect(store.getState().runtimeMessage).toBe("ComfyUI v1 installed")
    expect(notifySuccess).toHaveBeenLastCalledWith(
      "Runtime Installed",
      "ComfyUI v1 installed"
    )
    cleanupHostListeners(handles)
  })

  it("sends Select by name to the mask editor, never to the stage", async () => {
    const store = createTestStudioStore()
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.jobProgress.get()).toBeTruthy())
    cbs.jobQueue.emit({
      seq: 1,
      items: [{ kind: "generate", status: "running", jobId: "gen" }],
    })
    store.setState({
      selectMask: {
        jobId: "sel",
        imagePath: "C:/gallery/fox.png",
        query: "the dog",
        status: "Waiting in queue…",
      },
    })

    cbs.jobProgress.emit({
      jobId: "sel",
      kind: "select-mask",
      stage: "error",
      message: "boom",
    })
    expect(store.getState().selectMaskNote).toEqual({
      kind: "error",
      message: "boom",
    })
    // The image generating is untouched, and no "Generation failed" toast.
    expect(selectGenerateLane(store.getState()).state).toBe("running")
    expect(notifyHostError).not.toHaveBeenCalledWith(
      expect.anything(),
      "Generation failed",
      expect.anything()
    )
    cleanupHostListeners(handles)
  })

  it("names a failed or cancelled Remove background as such", () => {
    expect(laneFailureTitle("remove-background")).toBe(
      "Couldn't remove the background"
    )
    expect(laneFailureTitle("upscale")).toBe("Upscale failed")
    expect(laneFailureTitle("generate")).toBe("Generation failed")
    expect(laneCancelledMessage("remove-background")).toBe(
      "Remove background was cancelled"
    )
    expect(laneCancelledMessage("upscale")).toBe("Upscale was cancelled")
    expect(laneCancelledMessage("generate")).toBe("Generation was cancelled")
  })

  it("names a failed or cancelled chat reply as such", () => {
    expect(laneFailureTitle("chat")).toBe("Chat failed")
    expect(laneCancelledMessage("chat")).toBe("Chat was cancelled")
  })

  it("keeps image and Prompt Tools jobs apart while both run", async () => {
    const store = createTestStudioStore()
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.jobProgress.get()).toBeTruthy())

    // An image is generating while Prompt Enhance runs and Image to Prompt waits for
    // its run call to return a job id.
    cbs.jobQueue.emit({
      seq: 1,
      items: [
        { kind: "generate", status: "running", jobId: "gen" },
        { kind: "prompt-tools", status: "queued", jobId: "pe" },
      ],
    })
    store.setState({
      promptEnhance: {
        ...store.getState().promptEnhance,
        busy: true,
        jobId: "pe",
      },
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        busy: true,
        jobId: null,
      },
    })
    cbs.jobProgress.emit({
      jobId: "gen",
      kind: "generate",
      stage: "step",
      message: "Sampling… 1/4",
      step: 1,
      max: 4,
    })

    // Tool events of every kind: none may touch the generate lane or say
    // "Generation failed" / "Cancelled".
    const tool = (jobId: string, stage: string, message = "") =>
      cbs.jobProgress.emit({ jobId, kind: "prompt-tools", stage, message })
    tool("pe", "start", "Preparing Prompt Enhancer…")
    tool("tip-early", "error", "boom")
    tool("restored", "cancelled", "Cancelled")
    tool("pe", "done")

    expect(store.getState().promptEnhance).toMatchObject({
      busy: false,
      jobId: null,
      error: "No prompt returned",
    })
    // Image to Prompt is untouched until it claims its job.
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: true,
      error: null,
    })
    expect(selectGenerateLane(store.getState()).state).toBe("running")
    expect(store.getState().jobQueue.map((i) => i.jobId)).toEqual(["gen", "pe"])
    expect(store.getState().genStep).toMatchObject({
      jobId: "gen",
      step: 1,
      max: 4,
    })
    expect(notifyHostError).not.toHaveBeenCalledWith(
      expect.anything(),
      "Generation failed",
      expect.anything()
    )
    expect(notifyInfo).not.toHaveBeenCalledWith(
      "Cancelled",
      expect.anything(),
      "job"
    )

    // The image job's own events still reach the lane.
    cbs.jobProgress.emit({ jobId: "gen", kind: "generate", stage: "done" })
    expect(store.getState().jobQueue.map((i) => i.jobId)).toEqual(["pe"])
    cleanupHostListeners(handles)
  })

  it("shows a failed Prompt Tools install (BP-15)", async () => {
    const handles = registerHostListeners(() =>
      createTestStudioStore().getState()
    )
    await vi.waitFor(() => expect(cbs.catalog.get()).toBeTruthy())

    cbs.catalog.emit({
      spec: PROMPT_TOOLS,
      stage: "error",
      message: "QwenVL requirements.txt pip install failed",
    })

    expect(notifyHostError).toHaveBeenCalledWith(
      "QwenVL requirements.txt pip install failed",
      "Prompt Tools install failed"
    )
    cleanupHostListeners(handles)
  })

  it("reloads the LoRA and upscale catalogs once per install, on *://updated only", async () => {
    const store = createTestStudioStore()
    store.setState({
      loraPacks: [makeLoraPack({ id: "l1", name: "Film Grain" })],
    })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.catalog.get()).toBeTruthy())
    cbs.listLoras.mockClear()
    cbs.listUpscalers.mockClear()

    // What the host sends for one successful install: `done`, then `updated`.
    cbs.catalog.emit({ spec: LORA, stage: "done", message: "Ready" })
    cbs.loras.emit("l1")
    cbs.catalog.emit({
      spec: upscaleSpec("u1"),
      stage: "done",
      message: "Ready",
    })
    cbs.upscalers.emit("u1")
    await Promise.resolve()

    expect(cbs.listLoras).toHaveBeenCalledTimes(1)
    expect(cbs.listUpscalers).toHaveBeenCalledTimes(1)
    // The toast names the pack and the arch, not their ids.
    expect(notifySuccess).toHaveBeenCalledWith(
      "LoRA ready",
      "Film Grain · Flux.1"
    )
    cleanupHostListeners(handles)
  })

  it("restores a running or paused generate from the first queue load", async () => {
    const store = createTestStudioStore()
    cbs.listJobQueue.mockResolvedValueOnce({
      items: [
        { kind: "generate", status: "paused", jobId: "p" },
        { kind: "generate", status: "queued", jobId: "q" },
      ],
    } as never)
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() =>
      expect(selectGenerateLane(store.getState()).state).toBe("paused")
    )
    expect(selectGenerateLane(store.getState()).message).toBe("Paused")
    cleanupHostListeners(handles)

    const restarted = createTestStudioStore()
    cbs.listJobQueue.mockResolvedValueOnce({
      items: [{ kind: "generate", status: "running", jobId: "r" }],
    } as never)
    const again = registerHostListeners(() => restarted.getState())
    await vi.waitFor(() =>
      expect(selectGenerateLane(restarted.getState()).state).toBe("running")
    )
    cleanupHostListeners(again)
  })

  it("never lets the first queue load overwrite a newer live snapshot", async () => {
    const store = createTestStudioStore()
    let resolveFirst: (snap: unknown) => void = () => {}
    cbs.listJobQueue.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveFirst = resolve as never
        })
    )
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.jobQueue.get()).toBeTruthy())
    cbs.jobQueue.emit({ seq: 2, items: [] })
    resolveFirst({
      seq: 1,
      items: [{ kind: "generate", status: "running", jobId: "gone" }],
    })
    await Promise.resolve()
    await Promise.resolve()
    expect(store.getState().jobQueue).toEqual([])
    expect(selectGenerateLane(store.getState()).state).toBe("idle")
    cleanupHostListeners(handles)
  })

  it("shows stage lines and drops a paused job's step", async () => {
    const store = createTestStudioStore()
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.jobProgress.get()).toBeTruthy())
    cbs.jobQueue.emit({
      items: [{ kind: "generate", status: "running", jobId: "g" }],
    })
    cbs.jobProgress.emit({
      stage: "upscale",
      jobId: "g",
      message: "Installing Ultimate SD Upscale…",
    })
    expect(selectGenerateLane(store.getState()).message).toBe(
      "Installing Ultimate SD Upscale…"
    )
    cbs.jobProgress.emit({
      stage: "queue",
      jobId: "g",
      message: "Submitting prompt to ComfyUI…",
    })
    expect(selectGenerateLane(store.getState()).message).toBe(
      "Submitting prompt to ComfyUI…"
    )
    cbs.jobProgress.emit({ stage: "start", jobId: "g", message: "Booting" })
    expect(notifyProgress).toHaveBeenCalledWith(
      "runtime",
      "Starting runtime",
      "Booting"
    )
    expect(selectGenerateLane(store.getState()).message).toBe("Booting")
    cbs.jobProgress.emit({ stage: "step", jobId: "g", step: 7, max: 20 })
    expect(selectGenerateLane(store.getState())).toMatchObject({
      state: "running",
      step: 7,
      max: 20,
    })

    cbs.jobProgress.emit({ stage: "paused", jobId: "g", message: "Paused" })
    expect(store.getState().genStep).toBeNull()
    expect(store.getState().genStatus).toBeNull()
    cbs.jobQueue.emit({
      items: [{ kind: "generate", status: "paused", jobId: "g" }],
    })
    expect(selectGenerateLane(store.getState())).toEqual({
      state: "paused",
      message: "Paused",
      step: null,
      max: null,
    })
    cleanupHostListeners(handles)
  })

  it("stops listeners that finish registering after cleanup (StrictMode remount)", async () => {
    const store = createTestStudioStore()
    // Cleanup runs before any `listen` resolves, as under StrictMode.
    const handles = registerHostListeners(() => store.getState())
    cleanupHostListeners(handles)
    await vi.waitFor(() => expect(cbs.gallery.on).toHaveBeenCalled())
    await Promise.resolve()
    await Promise.resolve()
    expect(cbs.gallery.get()).toBeNull()
    expect(cbs.jobProgress.get()).toBeNull()
    expect(cbs.runtimes.get()).toBeNull()

    // A second mount owns the only live listeners.
    const again = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.gallery.get()).toBeTruthy())
    cleanupHostListeners(again)
    expect(cbs.gallery.get()).toBeNull()
  })

  it("clears runtimeBusy when a runtime download job fails", async () => {
    const store = createTestStudioStore()
    store.setState({
      runtimeBusy: true,
      runtimeMessage: "Extracting…",
      downloadSnapshot: {
        active: {
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
        } as never,
        paused: [],
        queued: [],
        history: [],
      },
    })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.dlManager.get()).toBeTruthy())

    cbs.dlManager.emit({
      active: null,
      paused: [],
      queued: [],
      history: [
        {
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
          status: "error",
          error: "extract interrupted",
        },
      ],
    })

    expect(store.getState().runtimeBusy).toBe(false)
    expect(store.getState().runtimeMessage).toBe("extract interrupted")
    cleanupHostListeners(handles)
  })

  it("shows the newest ComfyUI failure, not the oldest (history is newest first)", async () => {
    const store = createTestStudioStore()
    store.setState({ runtimeBusy: true, runtimeMessage: "Extracting…" })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.dlManager.get()).toBeTruthy())

    const failed = (id: string, error: string) =>
      ({
        id,
        kind: "runtime",
        spec: { kind: "runtime", engine: "comfyui" },
        status: "error",
        error,
      }) as never
    cbs.dlManager.emit({
      active: null,
      paused: [],
      queued: [],
      history: [failed("new", "disk full"), failed("old", "HTTP 404")],
    })
    expect(store.getState().runtimeMessage).toBe("disk full")

    // The latest install worked: an older failure further down says nothing.
    store.setState({ runtimeBusy: false, runtimeMessage: "Runtime is running" })
    cbs.dlManager.emit({
      active: null,
      paused: [],
      queued: [],
      history: [
        {
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
          status: "done",
        } as never,
        failed("old", "HTTP 404"),
      ],
    })
    expect(store.getState().runtimeMessage).toBe("Runtime is running")
    cleanupHostListeners(handles)
  })

  it("treats a paused runtime download as still pending", async () => {
    const store = createTestStudioStore()
    store.setState({ runtimeBusy: true, runtimeMessage: "Paused" })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.dlManager.get()).toBeTruthy())
    cbs.dlManager.emit({
      active: null,
      paused: [
        {
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
        } as never,
      ],
      queued: [],
      history: [
        {
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
          status: "error",
          error: "old failure",
        } as never,
      ],
    })
    expect(store.getState().runtimeBusy).toBe(true)
    expect(store.getState().runtimeMessage).toBe("Paused")
    cleanupHostListeners(handles)
  })

  it("treats a queued runtime download as still pending", async () => {
    const store = createTestStudioStore()
    store.setState({
      runtimeBusy: true,
      runtimeMessage: "Preparing Python…",
    })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.dlManager.get()).toBeTruthy())

    // active is a blueprint job, but runtime is still queued — keep busy.
    cbs.dlManager.emit({
      active: {
        kind: "blueprint",
        spec: { kind: "blueprint", id: "krea2-turbo" },
      },
      paused: [],
      queued: [
        { kind: "runtime", spec: { kind: "runtime", engine: "comfyui" } },
      ],
      history: [
        {
          kind: "runtime",
          spec: { kind: "runtime", engine: "old" },
          status: "error",
          error: "stale",
        },
      ],
    })

    expect(store.getState().runtimeBusy).toBe(true)
    expect(store.getState().runtimeMessage).toBe("Preparing Python…")
    cleanupHostListeners(handles)
  })

  const comfyRow = (status: "stopped" | "running") => ({
    id: "r1",
    engine: "comfyui",
    installState: "installed" as const,
    status,
    installPath: "C:/comfy",
    version: "v1",
    port: 8188,
    error: null,
    lastStartError: null,
    createdAt: 0,
    updatedAt: 0,
  })

  it("never warm-starts from a download snapshot, only when the install finishes", async () => {
    const store = createTestStudioStore()
    store.setState({
      runtimes: [comfyRow("stopped")],
      downloadSnapshot: {
        active: {
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
        } as never,
        paused: [],
        queued: [],
        history: [],
      },
    })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.dlManager.get()).toBeTruthy())
    await vi.waitFor(() => expect(cbs.catalog.get()).toBeTruthy())

    // The backend clears the runtime job from the snapshot before it sends "done".
    cbs.dlManager.emit({
      active: {
        kind: "blueprint",
        spec: { kind: "blueprint", id: "krea2-turbo" },
      },
      paused: [],
      queued: [],
      history: [],
    })
    cbs.dlManager.emit({ active: null, paused: [], queued: [], history: [] })
    expect(cbs.startComfyui).not.toHaveBeenCalled()

    cbs.catalog.emit({
      spec: RUNTIME,
      stage: "done",
      message: "ComfyUI installed",
    })
    await vi.waitFor(() => expect(cbs.startComfyui).toHaveBeenCalledTimes(1))
    cleanupHostListeners(handles)
  })

  it("keeps ComfyUI stopped after a user Stop during an active download", async () => {
    const store = createTestStudioStore()
    const loraJob = {
      kind: "lora",
      spec: { kind: "lora", id: "x", arch: "flux" },
    } as never
    store.setState({
      runtimes: [comfyRow("running")],
      downloadSnapshot: {
        active: loraJob,
        paused: [],
        queued: [],
        history: [],
      },
    })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.dlManager.get()).toBeTruthy())
    await vi.waitFor(() => expect(cbs.runtimes.get()).toBeTruthy())
    await vi.waitFor(() => expect(cbs.dlProgress.get()).toBeTruthy())

    await store.getState().handleStopComfy()
    cbs.runtimes.emit(comfyRow("stopped"))
    expect(store.getState().comfyStoppedByUser).toBe(true)

    // Snapshots (every ~800 ms) and progress keep coming while the LoRA downloads.
    for (let i = 0; i < 5; i++) {
      cbs.dlManager.emit({
        active: loraJob,
        paused: [],
        queued: [],
        history: [],
      })
      cbs.dlProgress.emit({
        downloaded: i * 100,
        total: 1_000,
        status: "downloading",
        url: "https://a/lora",
      })
    }
    cbs.dlProgress.emit({
      downloaded: 1_000,
      total: 1_000,
      status: "done",
      url: "https://a/lora",
    })
    cbs.dlManager.emit({ active: null, paused: [], queued: [], history: [] })
    // Even a finished runtime install doesn't override the Stop.
    cbs.rtProgress.emit({ stage: "done", message: "ComfyUI installed" })
    await Promise.resolve()
    expect(cbs.startComfyui).not.toHaveBeenCalled()
    // LoRA progress never lands on the ComfyUI card.
    expect(store.getState().runtimeMessage).not.toMatch(/Download/)

    // Starting it again by hand works, and lifts the Stop.
    await store.getState().handleStartComfy()
    expect(cbs.startComfyui).toHaveBeenCalledTimes(1)
    expect(store.getState().comfyStoppedByUser).toBe(false)
    cleanupHostListeners(handles)
  })

  it("says paused, cancelled or failed instead of complete on the ComfyUI card", async () => {
    const store = createTestStudioStore()
    store.setState({
      downloadSnapshot: {
        active: {
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
        } as never,
        paused: [],
        queued: [],
        history: [],
      },
    })
    const handles = registerHostListeners(() => store.getState())
    await vi.waitFor(() => expect(cbs.dlProgress.get()).toBeTruthy())
    const ended = (status: string, error: string | null = null) => {
      cbs.dlProgress.emit({
        downloaded: 10,
        total: 100,
        status,
        error,
        url: "https://a/comfy.7z",
      })
      return store.getState().runtimeMessage
    }

    expect(ended("paused")).toBe("Download paused")
    expect(ended("cancelled")).toBe("Download cancelled")
    // The host's error in plain words, not its raw text.
    expect(ended("failed", "connection reset")).toBe(
      "Download failed: The app could not reach the site it needed."
    )
    expect(ended("failed")).toBe("Download failed")
    expect(ended("done")).toBe("Download complete")
    cleanupHostListeners(handles)
  })
})
