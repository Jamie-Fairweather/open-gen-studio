import { beforeEach, describe, expect, it, vi } from "vitest"
import type { DownloadSpec } from "@/lib/host"

const host = vi.hoisted(() => ({
  pauseDownload: vi.fn(async () => {}),
  resumeDownload: vi.fn(async () => {}),
  cancelDownload: vi.fn(async () => {}),
  clearDownloadHistory: vi.fn(async () => {}),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

import { createTestStudioStore } from "@/test/create-test-store"
import { makeDownloadJob } from "@/test/fixtures"
import {
  selectLoraInstallingKey,
  selectLoraQueuedKeys,
  selectUpscaleBusyIds,
} from "@/components/studio/selectors/select-install"

beforeEach(() => vi.clearAllMocks())

describe("createDownloadsSlice", () => {
  it("updates snapshot, clears pending upscales, and proxies pause/resume/cancel", async () => {
    const store = createTestStudioStore()
    store.setState({ pendingUpscaleIds: ["m1", "m2", "other"] })

    store.getState().setDownloadSnapshot({
      active: { spec: { kind: "upscale", id: "m1" } } as never,
      paused: [],
      queued: [
        { spec: { kind: "upscale", id: "m2" } } as never,
        { spec: { kind: "blueprint", id: "other" } } as never,
      ],
      history: [],
    })
    expect(store.getState().pendingUpscaleIds).toEqual(["other"])

    store.getState().setDownloadSnapshot((prev) => prev)
    store.getState().setDownloadSpeedBps(123)
    expect(store.getState().downloadSpeedBps).toBe(123)

    await store.getState().pauseDownload("j1")
    await store.getState().resumeDownload("j1")
    await store.getState().cancelDownload("j1")
    expect(host.pauseDownload).toHaveBeenCalledWith("j1")
    expect(host.resumeDownload).toHaveBeenCalledWith("j1")
    expect(host.cancelDownload).toHaveBeenCalledWith("j1")

    store.getState().setDownloadStalled(true)
    expect(store.getState().downloadStalled).toBe(true)
    await store.getState().clearDownloadHistory()
    expect(host.clearDownloadHistory).toHaveBeenCalled()
  })

  it("stops a cancelled LoRA or upscale download reading busy as soon as the queue drops it", () => {
    const store = createTestStudioStore()
    const upscale = makeDownloadJob({
      id: "u",
      spec: { kind: "upscale", id: "u1" },
      status: "running",
    })
    const lora = makeDownloadJob({
      id: "l",
      spec: { kind: "lora", id: "p1", arch: "flux" },
    })
    // Clicked Install: busy before the queue has the job.
    store.setState({ pendingUpscaleIds: ["u1"] })
    expect(selectUpscaleBusyIds(store.getState())).toEqual(["u1"])

    store.getState().setDownloadSnapshot({
      active: upscale,
      paused: [],
      queued: [lora],
      history: [],
    })
    expect(selectUpscaleBusyIds(store.getState())).toEqual(["u1"])
    expect(selectLoraQueuedKeys(store.getState())).toEqual(["p1:flux"])

    // Both cancelled in Downloads: the Models library's buttons are ready again, with
    // no dialog reopened.
    store.getState().setDownloadSnapshot({
      active: null,
      paused: [],
      queued: [],
      history: [
        { ...upscale, status: "cancelled" },
        { ...lora, status: "cancelled" },
      ],
    })
    expect(selectUpscaleBusyIds(store.getState())).toEqual([])
    expect(selectLoraQueuedKeys(store.getState())).toEqual([])
    expect(selectLoraInstallingKey(store.getState())).toBeNull()
  })

  it("retries a job through the same action its card's Install uses", async () => {
    const store = createTestStudioStore()
    const actions = {
      handleInstallBlueprint: vi.fn(async () => {}),
      beginLoraInstall: vi.fn(async () => {}),
      beginUpscaleInstall: vi.fn(async () => {}),
      beginControlModelInstall: vi.fn(async () => {}),
      beginCustomNodeInstall: vi.fn(async () => {}),
      beginPromptToolsInstall: vi.fn(async () => {}),
      handleInstallComfy: vi.fn(async () => {}),
    }
    store.setState(actions)
    // The job carries its typed spec: nothing is parsed back out of a text key.
    const retry = (spec: DownloadSpec) =>
      store.getState().retryDownload(makeDownloadJob({ spec }))

    await retry({ kind: "blueprint", id: "krea2" })
    expect(actions.handleInstallBlueprint).toHaveBeenCalledWith("krea2")
    await retry({ kind: "lora", id: "a:b", arch: "flux" })
    expect(actions.beginLoraInstall).toHaveBeenCalledWith("a:b", "flux")
    await retry({ kind: "upscale", id: "usdu" })
    expect(actions.beginUpscaleInstall).toHaveBeenCalledWith("usdu")
    // A gated model's Retry goes through the token and terms gates again.
    await retry({ kind: "control-model", id: "sd35-large-canny" })
    expect(actions.beginControlModelInstall).toHaveBeenCalledWith(
      "sd35-large-canny"
    )
    await retry({ kind: "custom-node", id: "ipadapter" })
    expect(actions.beginCustomNodeInstall).toHaveBeenCalledWith("ipadapter")
    await retry({ kind: "prompt-tools", provider: "qwenvl" })
    expect(actions.beginPromptToolsInstall).toHaveBeenCalledWith("qwenvl")
    await retry({ kind: "runtime", engine: "comfyui" })
    expect(actions.handleInstallComfy).toHaveBeenCalled()
  })
})
