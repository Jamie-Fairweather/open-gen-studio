import { beforeEach, describe, expect, it, vi } from "vitest"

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

beforeEach(() => vi.clearAllMocks())

describe("createDownloadsSlice", () => {
  it("updates snapshot, clears pending upscales, and proxies pause/resume/cancel", async () => {
    const store = createTestStudioStore()
    store.setState({ pendingUpscaleIds: ["m1", "m2", "other"] })

    store.getState().setDownloadSnapshot({
      active: { jobKey: "upscale:m1" } as never,
      paused: [],
      queued: [
        { jobKey: "upscale:m2" } as never,
        { jobKey: "other:x" } as never,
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

  it("retries a job through the same action its card's Install uses", async () => {
    const store = createTestStudioStore()
    const actions = {
      handleInstallBlueprint: vi.fn(async () => {}),
      beginLoraInstall: vi.fn(async () => {}),
      beginUpscaleInstall: vi.fn(async () => {}),
      beginPromptToolsInstall: vi.fn(async () => {}),
      handleInstallComfy: vi.fn(async () => {}),
    }
    store.setState(actions)
    const retry = (kind: string, jobKey: string) =>
      store
        .getState()
        .retryDownload(makeDownloadJob({ kind: kind as never, jobKey }))

    await retry("blueprint", "blueprint:krea2")
    expect(actions.handleInstallBlueprint).toHaveBeenCalledWith("krea2")
    await retry("lora", "lora:grain:flux")
    expect(actions.beginLoraInstall).toHaveBeenCalledWith("grain", "flux")
    await retry("upscale", "upscale:usdu")
    expect(actions.beginUpscaleInstall).toHaveBeenCalledWith("usdu")
    await retry("promptTools", "prompt-tools:qwen3-vl-8b")
    expect(actions.beginPromptToolsInstall).toHaveBeenCalled()
    await retry("runtime", "runtime:comfyui")
    expect(actions.handleInstallComfy).toHaveBeenCalled()

    await expect(retry("lora", "lora:broken")).rejects.toThrow(/Can't retry/)
  })
})
