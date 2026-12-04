import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type { HostFns } from "@/test/mocks/host"

const host = await vi.hoisted(async () => {
  const { makeGpuInfo, makeRuntimeInstall } = await import("@/test/fixtures")
  return {
    detectGpu: vi.fn<HostFns["detectGpu"]>(async () => makeGpuInfo()),
    listSettings: vi.fn<HostFns["listSettings"]>(async () => ({})),
    listDownloads: vi.fn<HostFns["listDownloads"]>(async () => ({
      active: null,
      paused: [],
      queued: [],
      history: [],
    })),
    runtimePinsStatus: vi.fn(async () => pins("v9")),
    installComfyui: vi.fn(async () =>
      makeRuntimeInstall({ installState: "installing" })
    ),
    startComfyui: vi.fn(async () => makeRuntimeInstall({ status: "running" })),
    stopComfyui: vi.fn(async () => makeRuntimeInstall({ status: "stopped" })),
  }

  /** Pin status where only the expected ComfyUI version matters. */
  function pins(expected: string) {
    return {
      comfy: {
        id: "comfy",
        label: "ComfyUI",
        expected,
        installed: null,
        matches: false,
      },
      nodes: [],
      comfyBuildExpected: null,
      comfyBuildInstalled: null,
    }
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

import { beginDataDirMove, endDataDirMove } from "@/lib/data-dir-move"
import type { RuntimeInstall } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import {
  notifyDismiss,
  notifyError,
  notifyInfo,
  notifyProgress,
  notifySuccess,
} from "@/lib/notify"
import { createTestStudioStore } from "@/test/create-test-store"
import {
  makeDownloadJob,
  makeGpuAdapter,
  makeGpuInfo,
  makeRuntimeInstall,
} from "@/test/fixtures"
import {
  AUTO_START_BACKOFF_BASE_MS,
  AUTO_START_BACKOFF_MAX_MS,
  autoStartBackoffMs,
  canAutoStartComfy,
} from "./runtime"

beforeEach(() => vi.clearAllMocks())

function comfy(partial: Partial<RuntimeInstall> = {}): RuntimeInstall {
  return {
    id: "comfy",
    engine: "comfyui",
    version: "v1",
    installPath: "C:/comfy",
    port: 8188,
    installState: "installed",
    status: "stopped",
    error: null,
    lastStartError: null,
    createdAt: 0,
    updatedAt: 0,
    ...partial,
  }
}

describe("canAutoStartComfy", () => {
  it("requires installed stopped runtime and no runtime download job", () => {
    expect(canAutoStartComfy([])).toBe(false)
    expect(canAutoStartComfy([comfy({ installPath: "" })])).toBe(false)
    expect(canAutoStartComfy([comfy({ status: "running" })])).toBe(false)
    expect(canAutoStartComfy([comfy({ installState: "installing" })])).toBe(
      false
    )
    expect(canAutoStartComfy([comfy({ installState: "failed" })])).toBe(false)
    expect(canAutoStartComfy([comfy()])).toBe(true)
    expect(
      canAutoStartComfy([comfy()], {
        active: { kind: "runtime" },
        paused: [],
        queued: [],
      })
    ).toBe(false)
    expect(
      canAutoStartComfy([comfy()], {
        active: null,
        paused: [],
        queued: [{ kind: "runtime" }],
      })
    ).toBe(false)
  })

  it("waits for Start again after a failed start instead of retrying", () => {
    expect(
      canAutoStartComfy([comfy({ lastStartError: "did not become healthy" })], {
        active: null,
        paused: [],
        queued: [],
      })
    ).toBe(false)
  })
})

describe("createRuntimeSlice", () => {
  it("the runtime setters keep what they're given", () => {
    const store = createTestStudioStore()
    const s = store.getState()
    const gpu = makeGpuInfo({ needsVendorChoice: true })

    s.setRuntimes([comfy()])
    s.setGpu(gpu)
    s.setRuntimeBusy(true)
    s.setRuntimeMessage("m")
    s.setComfyHealthy(true)
    s.setComfyCrashed((crashed) => !crashed)

    expect(store.getState()).toMatchObject({
      runtimes: [comfy()],
      gpu,
      runtimeBusy: true,
      runtimeMessage: "m",
      comfyHealthy: true,
      comfyCrashed: true,
    })
  })

  it("won't install until a GPU is chosen, even when the settings can't be read", async () => {
    const store = createTestStudioStore()
    store.setState({ gpu: makeGpuInfo({ needsVendorChoice: true }) })

    host.listSettings.mockResolvedValueOnce({ gpu_vendor: "  " })
    await expect(store.getState().handleInstallComfy()).rejects.toThrow(/GPU/)
    expect(store.getState().gpuVendorDialogOpen).toBe(true)
    expect(notifyError).toHaveBeenCalledWith(
      "Choose which GPU to use before installing the runtime",
      "GPU required"
    )

    store.setState({ gpuVendorDialogOpen: false })
    host.listSettings.mockRejectedValueOnce(new Error("settings"))
    await expect(store.getState().handleInstallComfy()).rejects.toThrow(/GPU/)
    expect(store.getState().gpuVendorDialogOpen).toBe(true)
    expect(host.installComfyui).not.toHaveBeenCalled()
    expect(store.getState().runtimeBusy).toBe(false)
  })

  it("with a GPU chosen, queues the install, names the version and loads the download list", async () => {
    const store = createTestStudioStore()
    const snapshot = {
      active: null,
      paused: [],
      queued: [makeDownloadJob()],
      history: [],
    }
    host.listSettings.mockResolvedValueOnce({ gpu_vendor: "nvidia" })
    host.listDownloads.mockResolvedValueOnce(snapshot)
    store.setState({
      gpu: makeGpuInfo({ needsVendorChoice: true }),
      runtimes: [comfy({ version: "v1" })],
    })

    await store.getState().handleInstallComfy()
    expect(host.installComfyui).toHaveBeenCalled()
    expect(notifyInfo).toHaveBeenCalledWith(
      "Installing Runtime",
      "Installing ComfyUI v1",
      "runtime-install"
    )
    expect(store.getState()).toMatchObject({
      runtimeBusy: true,
      runtimeMessage: "Queued ComfyUI install…",
      downloadSnapshot: snapshot,
    })
  })

  it("names the pinned ComfyUI version when the runtime row has none, or no version when the pins can't be read", async () => {
    const store = createTestStudioStore()
    store.setState({ runtimes: [comfy({ version: "  " })] })
    await store.getState().handleInstallComfy()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Installing Runtime",
      "Installing ComfyUI v9",
      "runtime-install"
    )

    store.setState({ runtimes: [] })
    host.runtimePinsStatus.mockRejectedValueOnce(new Error("no pin"))
    await store.getState().handleInstallComfy()
    expect(notifyInfo).toHaveBeenLastCalledWith(
      "Installing Runtime",
      "Installing ComfyUI…",
      "runtime-install"
    )
    expect(host.installComfyui).toHaveBeenCalledTimes(2)
  })

  it("an install that fails is no longer busy, says why and rejects", async () => {
    const store = createTestStudioStore()

    host.installComfyui.mockRejectedValueOnce(new Error("fail"))
    await expect(store.getState().handleInstallComfy()).rejects.toThrow("fail")
    expect(store.getState().runtimeBusy).toBe(false)
    expect(store.getState().runtimeMessage).toBeNull()
    expect(notifyHostError).toHaveBeenLastCalledWith(
      "fail",
      "ComfyUI install failed"
    )

    // A rejection that isn't an Error still rejects with one.
    host.installComfyui.mockRejectedValueOnce("plain-install")
    await expect(store.getState().handleInstallComfy()).rejects.toThrow(
      new Error("plain-install")
    )
    expect(notifyHostError).toHaveBeenLastCalledWith(
      "plain-install",
      "ComfyUI install failed"
    )
  })

  it("the user's Start shows a progress toast; an automatic start is quiet", async () => {
    const store = createTestStudioStore()

    await store.getState().handleStartComfy()
    expect(notifyProgress).toHaveBeenCalledWith("runtime", "Starting runtime")
    expect(store.getState().runtimeMessage).toBe("Starting runtime…")
    expect(host.startComfyui).toHaveBeenCalledTimes(1)

    vi.mocked(notifyProgress).mockClear()
    await store.getState().handleStartComfy({ auto: true })
    expect(notifyProgress).not.toHaveBeenCalled()
    expect(host.startComfyui).toHaveBeenCalledTimes(2)
  })

  it("a start that fails marks ComfyUI down and turns the spinner into the error", async () => {
    const store = createTestStudioStore()
    store.setState({ comfyHealthy: true })

    host.startComfyui.mockRejectedValueOnce(new Error("bad"))
    await store.getState().handleStartComfy()
    expect(store.getState().comfyHealthy).toBe(false)
    expect(store.getState().runtimeBusy).toBe(false)
    // Same toast id as the "Starting runtime" spinner, so it replaces it.
    expect(notifyHostError).toHaveBeenLastCalledWith(
      new Error("bad"),
      "Failed to start runtime",
      { id: "runtime" }
    )

    host.startComfyui.mockRejectedValueOnce("plain-start")
    await store.getState().handleStartComfy()
    expect(notifyHostError).toHaveBeenLastCalledWith(
      "plain-start",
      "Failed to start runtime",
      { id: "runtime" }
    )
  })

  it("an installed, stopped ComfyUI starts on its own", async () => {
    const store = createTestStudioStore()
    store.setState({
      runtimes: [comfy()],
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
    })
    store.getState().maybeAutoStartComfy()
    await vi.waitFor(() => expect(host.startComfyui).toHaveBeenCalled())
    expect(notifyProgress).not.toHaveBeenCalled()
  })

  it("Stop marks ComfyUI down, drops the start spinner and says it stopped", async () => {
    const store = createTestStudioStore()
    store.setState({ comfyHealthy: true })

    await store.getState().handleStopComfy()
    expect(host.stopComfyui).toHaveBeenCalled()
    expect(store.getState()).toMatchObject({
      comfyHealthy: false,
      runtimeBusy: false,
      runtimeMessage: "ComfyUI stopped",
    })
    expect(notifyDismiss).toHaveBeenCalledWith("runtime")
    expect(notifySuccess).toHaveBeenCalledWith("ComfyUI stopped")
  })

  it("a Stop that fails says why and is no longer busy", async () => {
    const store = createTestStudioStore()
    store.setState({ comfyHealthy: true })

    host.stopComfyui.mockRejectedValueOnce(new Error("stop"))
    await store.getState().handleStopComfy()
    expect(store.getState().runtimeBusy).toBe(false)
    expect(store.getState().comfyHealthy).toBe(true)
    expect(notifyHostError).toHaveBeenLastCalledWith(
      new Error("stop"),
      "Failed to stop ComfyUI"
    )

    host.stopComfyui.mockRejectedValueOnce("plain-stop")
    await store.getState().handleStopComfy()
    expect(notifyHostError).toHaveBeenLastCalledWith(
      "plain-stop",
      "Failed to stop ComfyUI"
    )
    expect(notifySuccess).not.toHaveBeenCalled()
  })
})

describe("handleInstallComfy GPU gate", () => {
  const twoVendors = () =>
    makeGpuInfo({
      available: true,
      needsVendorChoice: true,
      adapters: [makeGpuAdapter("nvidia"), makeGpuAdapter("amd")],
    })

  it("detects again when startup detection failed, and still asks which GPU", async () => {
    const store = createTestStudioStore()
    store.setState({ gpu: null })
    host.detectGpu.mockResolvedValueOnce(twoVendors())
    host.listSettings.mockResolvedValueOnce({})

    await expect(store.getState().handleInstallComfy()).rejects.toThrow(/GPU/)
    expect(host.detectGpu).toHaveBeenCalledTimes(1)
    expect(store.getState().gpu?.needsVendorChoice).toBe(true)
    expect(store.getState().gpuVendorDialogOpen).toBe(true)
    expect(notifyError).toHaveBeenCalledWith(
      "Choose which GPU to use before installing the runtime",
      "GPU required"
    )
    expect(host.installComfyui).not.toHaveBeenCalled()
  })

  it("uses the GPU startup found without detecting again", async () => {
    const store = createTestStudioStore()
    store.setState({ gpu: twoVendors() })
    host.listSettings.mockResolvedValueOnce({ gpu_vendor: "amd" })
    await store.getState().handleInstallComfy()
    expect(host.detectGpu).not.toHaveBeenCalled()
    expect(host.installComfyui).toHaveBeenCalled()
  })

  it("leaves the decision to the host when detection fails again", async () => {
    const store = createTestStudioStore()
    store.setState({ gpu: null })
    host.detectGpu.mockRejectedValueOnce(new Error("probe crashed"))
    await store.getState().handleInstallComfy()
    // The host detects for itself and refuses with its own reason if it must.
    expect(host.installComfyui).toHaveBeenCalled()
    expect(store.getState().gpu).toBeNull()
  })
})

describe("autoStartBackoffMs", () => {
  it("doubles per failure and caps", () => {
    expect(autoStartBackoffMs(0)).toBe(0)
    expect(autoStartBackoffMs(1)).toBe(AUTO_START_BACKOFF_BASE_MS)
    expect(autoStartBackoffMs(2)).toBe(AUTO_START_BACKOFF_BASE_MS * 2)
    expect(autoStartBackoffMs(3)).toBe(AUTO_START_BACKOFF_BASE_MS * 4)
    expect(autoStartBackoffMs(50)).toBe(AUTO_START_BACKOFF_MAX_MS)
  })
})

describe("handleStartComfy", () => {
  afterEach(() => {
    vi.useRealTimers()
    host.startComfyui.mockReset()
    host.startComfyui.mockImplementation(async () =>
      makeRuntimeInstall({ status: "running" })
    )
  })

  it("is single-flight: a second call joins the start in progress", async () => {
    const store = createTestStudioStore()
    store.setState({
      runtimes: [comfy()],
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
    })
    let release!: () => void
    host.startComfyui.mockImplementationOnce(
      () =>
        new Promise<RuntimeInstall>((resolve) => {
          release = () => resolve(makeRuntimeInstall({ status: "running" }))
        })
    )
    const first = store.getState().handleStartComfy()
    const second = store.getState().handleStartComfy()
    store.getState().maybeAutoStartComfy()
    expect(second).toBe(first)
    expect(host.startComfyui).toHaveBeenCalledTimes(1)
    expect(notifyProgress).toHaveBeenCalledTimes(1)
    release()
    await first

    // Settled: the next call starts again.
    await store.getState().handleStartComfy()
    expect(host.startComfyui).toHaveBeenCalledTimes(2)
  })

  it("backs off automatic starts after failures without stacking toasts", async () => {
    vi.useFakeTimers({ toFake: ["Date"] })
    vi.setSystemTime(0)
    const store = createTestStudioStore()
    host.startComfyui.mockRejectedValue(new Error("port busy"))

    await store.getState().handleStartComfy({ auto: true })
    expect(host.startComfyui).toHaveBeenCalledTimes(1)
    expect(notifyHostError).toHaveBeenCalledTimes(1)
    expect(notifyHostError).toHaveBeenLastCalledWith(
      new Error("port busy"),
      "Failed to start runtime",
      { id: "runtime" }
    )

    // Inside the backoff window: no new attempt, no new toast.
    vi.setSystemTime(AUTO_START_BACKOFF_BASE_MS - 1)
    await store.getState().handleStartComfy({ auto: true })
    expect(host.startComfyui).toHaveBeenCalledTimes(1)
    expect(notifyHostError).toHaveBeenCalledTimes(1)

    // After it: one retry, and the wait doubles.
    vi.setSystemTime(AUTO_START_BACKOFF_BASE_MS)
    await store.getState().handleStartComfy({ auto: true })
    expect(host.startComfyui).toHaveBeenCalledTimes(2)
    vi.setSystemTime(AUTO_START_BACKOFF_BASE_MS * 2)
    await store.getState().handleStartComfy({ auto: true })
    expect(host.startComfyui).toHaveBeenCalledTimes(2)
    // Every failure reuses the runtime toast id, so it replaces the last one.
    for (const call of vi.mocked(notifyHostError).mock.calls) {
      expect(call[2]).toEqual({ id: "runtime" })
    }

    // The user's own Start is never held back by the backoff.
    await store.getState().handleStartComfy()
    expect(host.startComfyui).toHaveBeenCalledTimes(3)
  })

  it("counts failures from zero again after a start succeeds", async () => {
    vi.useFakeTimers({ toFake: ["Date"] })
    vi.setSystemTime(0)
    const store = createTestStudioStore()
    host.startComfyui.mockRejectedValueOnce(new Error("port busy"))
    await store.getState().handleStartComfy({ auto: true })
    vi.setSystemTime(AUTO_START_BACKOFF_BASE_MS)
    await store.getState().handleStartComfy({ auto: true })
    expect(host.startComfyui).toHaveBeenCalledTimes(2)

    // A new failure waits the base time again, not double.
    host.startComfyui.mockRejectedValueOnce(new Error("port busy"))
    vi.setSystemTime(AUTO_START_BACKOFF_BASE_MS + 1)
    await store.getState().handleStartComfy({ auto: true })
    expect(host.startComfyui).toHaveBeenCalledTimes(3)
    vi.setSystemTime(AUTO_START_BACKOFF_BASE_MS * 2 + 1)
    await store.getState().handleStartComfy({ auto: true })
    expect(host.startComfyui).toHaveBeenCalledTimes(4)
  })

  it("lifts a remembered Stop when the user's Start joins a start in progress", async () => {
    const store = createTestStudioStore()
    let release!: () => void
    host.startComfyui.mockImplementationOnce(
      () =>
        new Promise<RuntimeInstall>((resolve) => {
          release = () => resolve(makeRuntimeInstall({ status: "running" }))
        })
    )
    const auto = store.getState().handleStartComfy({ auto: true })
    await store.getState().handleStopComfy()
    expect(store.getState().comfyStoppedByUser).toBe(true)

    const user = store.getState().handleStartComfy()
    expect(user).toBe(auto)
    expect(store.getState().comfyStoppedByUser).toBe(false)
    release()
    await user
  })
})

describe("user Stop", () => {
  it("is remembered during an active download until the user starts ComfyUI again", async () => {
    const store = createTestStudioStore()
    store.setState({
      runtimes: [comfy({ status: "running" })],
      downloadSnapshot: {
        active: { kind: "lora" } as never,
        paused: [],
        queued: [],
        history: [],
      },
    })

    await store.getState().handleStopComfy()
    expect(host.stopComfyui).toHaveBeenCalled()
    expect(store.getState().comfyStoppedByUser).toBe(true)

    // Backend reports stopped while the LoRA keeps downloading: nothing warms it back up.
    store.setState({ runtimes: [comfy({ status: "stopped" })] })
    expect(
      canAutoStartComfy(
        store.getState().runtimes,
        store.getState().downloadSnapshot
      )
    ).toBe(true)
    store.getState().maybeAutoStartComfy()
    await store.getState().handleStartComfy({ auto: true })
    expect(host.startComfyui).not.toHaveBeenCalled()

    // The user starts it again: the Stop is forgotten and warm starts work again.
    await store.getState().handleStartComfy()
    expect(store.getState().comfyStoppedByUser).toBe(false)
    expect(host.startComfyui).toHaveBeenCalledTimes(1)
    store.getState().maybeAutoStartComfy()
    await vi.waitFor(() => expect(host.startComfyui).toHaveBeenCalledTimes(2))
  })

  it("stays remembered when the stop call fails", async () => {
    const store = createTestStudioStore()
    store.setState({
      runtimes: [comfy()],
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
    })
    host.stopComfyui.mockRejectedValueOnce(new Error("busy"))
    await store.getState().handleStopComfy()
    expect(store.getState().comfyStoppedByUser).toBe(true)
    store.getState().maybeAutoStartComfy()
    expect(host.startComfyui).not.toHaveBeenCalled()
  })

  it("Restart stops then starts, and leaves no Stop remembered", async () => {
    const store = createTestStudioStore()
    store.setState({ runtimes: [comfy({ status: "running" })] })
    const order: string[] = []
    host.stopComfyui.mockImplementationOnce(async () => {
      order.push("stop")
      return makeRuntimeInstall({ status: "stopped" })
    })
    host.startComfyui.mockImplementationOnce(async () => {
      order.push("start")
      return makeRuntimeInstall({ status: "starting" })
    })

    await store.getState().handleRestartComfy()
    expect(order).toEqual(["stop", "start"])
    expect(store.getState().comfyStoppedByUser).toBe(false)
  })

  it("never auto-starts while the data folder moves", async () => {
    const store = createTestStudioStore()
    store.setState({
      runtimes: [comfy()],
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
    })
    beginDataDirMove()
    store.getState().maybeAutoStartComfy()
    expect(host.startComfyui).not.toHaveBeenCalled()

    endDataDirMove()
    store.getState().maybeAutoStartComfy()
    await vi.waitFor(() => expect(host.startComfyui).toHaveBeenCalledTimes(1))
  })
})
