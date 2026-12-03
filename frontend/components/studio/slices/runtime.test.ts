import { beforeEach, describe, expect, it, vi } from "vitest"
import type { HostFns } from "@/test/mocks/host"

const host = await vi.hoisted(async () => {
  const { makeRuntimeInstall } = await import("@/test/fixtures")
  return {
    listSettings: vi.fn<HostFns["listSettings"]>(async () => ({})),
    listDownloads: vi.fn<HostFns["listDownloads"]>(async () => ({
      active: null,
      queued: [],
      history: [],
    })),
    runtimePinsStatus: vi.fn(async () => pins("v9")),
    installComfyui: vi.fn(async () =>
      makeRuntimeInstall({ status: "installing" })
    ),
    startComfyui: vi.fn(async () => makeRuntimeInstall({ status: "running" })),
    stopComfyui: vi.fn(async () => makeRuntimeInstall({ status: "stopped" })),
  }

  /** Pin status where only the expected ComfyUI version matters. */
  function pins(expected: string) {
    return {
      comfy: { id: "comfy", expected, installed: null, matches: false },
      nodes: [],
    }
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

import { notifyError, notifyInfo, notifyProgress } from "@/lib/notify"
import { createTestStudioStore } from "@/test/create-test-store"
import { canAutoStartComfy } from "./runtime"

beforeEach(() => vi.clearAllMocks())

describe("canAutoStartComfy", () => {
  it("requires installed ready runtime and no runtime download job", () => {
    expect(canAutoStartComfy([])).toBe(false)
    expect(
      canAutoStartComfy([
        {
          engine: "comfyui",
          status: "ready",
          installPath: "",
        } as never,
      ])
    ).toBe(false)
    expect(
      canAutoStartComfy([
        {
          engine: "comfyui",
          status: "running",
          installPath: "C:/comfy",
        } as never,
      ])
    ).toBe(false)
    expect(
      canAutoStartComfy([
        {
          engine: "comfyui",
          status: "ready",
          installPath: "C:/comfy",
        } as never,
      ])
    ).toBe(true)
    expect(
      canAutoStartComfy(
        [
          {
            engine: "comfyui",
            status: "ready",
            installPath: "C:/comfy",
          } as never,
        ],
        { active: { kind: "runtime" }, queued: [] }
      )
    ).toBe(false)
    expect(
      canAutoStartComfy(
        [
          {
            engine: "comfyui",
            status: "ready",
            installPath: "C:/comfy",
          } as never,
        ],
        { active: null, queued: [{ kind: "runtime" }] }
      )
    ).toBe(false)
  })
})

describe("createRuntimeSlice", () => {
  it("install/start/stop and setters cover success and error paths", async () => {
    const store = createTestStudioStore()
    const s = store.getState()

    s.setRuntimes([{ engine: "comfyui", version: "v1" } as never])
    s.setGpu({ needsVendorChoice: true } as never)
    s.setRuntimeBusy(true)
    s.setRuntimeMessage("m")
    s.setComfyHealthy(true)

    await expect(s.handleInstallComfy()).rejects.toThrow(/GPU/)
    expect(notifyError).toHaveBeenCalled()
    expect(host.installComfyui).not.toHaveBeenCalled()

    host.listSettings.mockRejectedValueOnce(new Error("settings"))
    store.setState({ gpu: { needsVendorChoice: true } as never })
    await expect(store.getState().handleInstallComfy()).rejects.toThrow(/GPU/)
    expect(host.installComfyui).not.toHaveBeenCalled()

    host.listSettings.mockResolvedValueOnce({ gpu_vendor: "nvidia" })
    store.setState({
      gpu: { needsVendorChoice: true } as never,
      runtimes: [{ engine: "comfyui", version: "v1" } as never],
    })
    await store.getState().handleInstallComfy()
    expect(notifyInfo).toHaveBeenCalledWith(
      "Installing Runtime",
      "Installing ComfyUI v1",
      "runtime-install"
    )

    host.listSettings.mockResolvedValueOnce({ gpu_vendor: "nvidia" })
    store.setState({
      gpu: { needsVendorChoice: true } as never,
      runtimes: [],
    })
    host.runtimePinsStatus.mockRejectedValueOnce(new Error("no pin"))
    await store.getState().handleInstallComfy()
    expect(notifyInfo).toHaveBeenCalled()
    expect(host.installComfyui).toHaveBeenCalled()

    host.installComfyui.mockRejectedValueOnce(new Error("fail"))
    store.setState({ gpu: null, runtimeBusy: false })
    await expect(store.getState().handleInstallComfy()).rejects.toThrow("fail")
    expect(store.getState().runtimeBusy).toBe(false)
    expect(notifyError).toHaveBeenCalled()
    host.installComfyui.mockRejectedValueOnce("plain-install")
    await expect(store.getState().handleInstallComfy()).rejects.toThrow(
      "plain-install"
    )
    expect(notifyError).toHaveBeenCalledWith(
      "plain-install",
      "ComfyUI install failed"
    )

    store.setState({
      runtimes: [{ engine: "comfyui", version: "  " } as never],
    })
    host.runtimePinsStatus.mockResolvedValueOnce({
      comfy: { id: "comfy", expected: "v2", installed: null, matches: false },
      nodes: [],
    })
    await store.getState().handleInstallComfy()

    await store.getState().handleStartComfy()
    expect(notifyProgress).toHaveBeenCalled()
    vi.mocked(notifyProgress).mockClear()
    await store.getState().handleStartComfy({ quiet: true })
    expect(notifyProgress).not.toHaveBeenCalled()
    host.startComfyui.mockRejectedValueOnce(new Error("bad"))
    await store.getState().handleStartComfy()
    expect(store.getState().comfyHealthy).toBe(false)
    host.startComfyui.mockRejectedValueOnce("plain-start")
    await store.getState().handleStartComfy()

    store.setState({
      runtimes: [
        {
          engine: "comfyui",
          status: "ready",
          installPath: "C:/comfy",
        } as never,
      ],
      downloadSnapshot: { active: null, queued: [], history: [] },
    })
    host.startComfyui.mockClear()
    store.getState().maybeAutoStartComfy()
    await vi.waitFor(() => expect(host.startComfyui).toHaveBeenCalled())

    await store.getState().handleStopComfy()
    expect(store.getState().comfyHealthy).toBe(false)
    host.stopComfyui.mockRejectedValueOnce(new Error("stop"))
    await store.getState().handleStopComfy()
    expect(store.getState().runtimeBusy).toBe(false)
    host.stopComfyui.mockRejectedValueOnce("plain-stop")
    await store.getState().handleStopComfy()
    expect(notifyError).toHaveBeenCalledWith(
      "plain-stop",
      "Failed to stop ComfyUI"
    )
  })
})
