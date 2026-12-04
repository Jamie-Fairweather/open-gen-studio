import { beforeEach, describe, expect, it, vi } from "vitest"
import type { HostFns } from "@/test/mocks/host"

const host = vi.hoisted(() => ({
  providerTokenStatus: vi.fn<HostFns["providerTokenStatus"]>(async () => ({
    huggingface: false,
    civitai: false,
    huggingfaceEnvVar: null,
    civitaiEnvVar: null,
    huggingfaceError: null,
    civitaiError: null,
  })),
  ensureDownload: vi.fn<HostFns["ensureDownload"]>(async () => ({
    status: "queued",
    jobId: "d1",
    message: null,
  })),
  uninstallLoraVariant: vi.fn(async () => ({
    removed: 1,
    kept: 0,
    skipped: 0,
    failed: [] as string[],
  })),
  uninstallCatalogRow: vi.fn<HostFns["uninstallCatalogRow"]>(async () => ({
    removed: 1,
    kept: 0,
    skipped: 0,
    failed: [],
  })),
  isTauri: vi.fn(() => true),
  listPromptToolsWeights: vi.fn<HostFns["listPromptToolsWeights"]>(
    async () => []
  ),
}))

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
import { notifySuccess, notifyWarning } from "@/lib/notify"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeProviderTokenStatus } from "@/test/fixtures"

beforeEach(() => vi.clearAllMocks())

describe("createRefineSlice", () => {
  it("setters and install helpers cover token gate and ready paths", async () => {
    const store = createTestStudioStore()
    const s = store.getState()

    s.setLoraStack([{ id: "l", strength: 1 }])
    s.setUpscaleEnabled(true)
    s.setUpscaleModelId("m")
    s.setUsduEnabled(true)
    s.setUsduScale(4)
    s.setUsduSteps(10)
    s.setUsduDenoise(0.2)

    store.setState({
      loraPacks: [
        {
          id: "lora1",
          variants: [
            { arch: "flux", url: "https://civitai.com/x" },
            { arch: "sdxl", url: "https://hf.co/y" },
          ],
        } as never,
      ],
    })

    await store.getState().beginLoraInstall("lora1", "flux")
    expect(store.getState().civitaiTokenDialogOpen).toBe(true)
    expect(host.ensureDownload).not.toHaveBeenCalled()

    host.providerTokenStatus.mockResolvedValueOnce(
      makeProviderTokenStatus({ huggingface: false, civitai: true })
    )
    await store.getState().beginLoraInstall("lora1", "flux")
    expect(host.ensureDownload).toHaveBeenCalled()

    await store.getState().beginLoraInstall("missing", "flux")
    host.ensureDownload.mockRejectedValueOnce(new Error("e"))
    await store.getState().beginLoraInstall("lora1", "sdxl")
    expect(notifyHostError).toHaveBeenCalled()
    host.ensureDownload.mockRejectedValueOnce("plain-lora")
    await store.getState().beginLoraInstall("lora1", "sdxl")
    expect(notifyHostError).toHaveBeenCalledWith(
      "plain-lora",
      "LoRA install failed"
    )

    await store.getState().beginUpscaleInstall("u1")
    expect(store.getState().pendingUpscaleIds).toContain("u1")
    await store.getState().beginUpscaleInstall("u1")
    host.ensureDownload.mockResolvedValueOnce({
      status: "ready",
      jobId: null,
      message: null,
    })
    await store.getState().beginUpscaleInstall("u2")
    expect(store.getState().pendingUpscaleIds).not.toContain("u2")

    host.ensureDownload.mockRejectedValueOnce(new Error("up"))
    await store.getState().beginUpscaleInstall("u3")
    expect(notifyHostError).toHaveBeenCalled()
    host.ensureDownload.mockRejectedValueOnce("plain-up")
    await store.getState().beginUpscaleInstall("u4")
    expect(notifyHostError).toHaveBeenCalledWith(
      "plain-up",
      "Upscale install failed"
    )

    await store.getState().beginUsduInstall()
    await store.getState().beginPromptToolsInstall()
    // A failure toasts, then rejects so the tool gate can show it by its button.
    host.ensureDownload.mockRejectedValueOnce(new Error("pt"))
    await expect(
      store.getState().beginPromptToolsInstall("other")
    ).rejects.toThrow("pt")
    host.ensureDownload.mockRejectedValueOnce("plain-pt")
    await expect(
      store.getState().beginPromptToolsInstall("other2")
    ).rejects.toBe("plain-pt")
    expect(notifyHostError).toHaveBeenCalledWith(
      "plain-pt",
      "Prompt Tools install failed"
    )

    store.setState({
      loraPacks: [{ id: "lora1", name: "Lora One" } as never],
    })
    await store.getState().beginLoraUninstall("lora1", "flux")
    expect(host.uninstallLoraVariant).toHaveBeenCalledWith("lora1", "flux")
    expect(notifySuccess).toHaveBeenCalledWith("Lora One", "Removed 1 file(s)")
    host.uninstallLoraVariant.mockResolvedValueOnce({
      removed: 0,
      kept: 2,
      skipped: 0,
      failed: [],
    })
    await store.getState().beginLoraUninstall("missing", "flux")
    expect(notifySuccess).toHaveBeenCalledWith(
      "missing",
      "Removed 0 file(s); kept 2 shared"
    )
    host.uninstallLoraVariant.mockRejectedValueOnce(new Error("rm"))
    await store.getState().beginLoraUninstall("lora1", "flux")
    expect(notifyHostError).toHaveBeenCalledWith(
      new Error("rm"),
      "LoRA uninstall failed"
    )
  })

  it("takes an uninstalled LoRA off the stack, and keeps it when uninstall fails or its file is kept", async () => {
    const store = createTestStudioStore()
    store.setState({
      loraPacks: [{ id: "detail", name: "Detail" } as never],
      loraStack: [
        { id: "detail", strength: 0.8 },
        { id: "style", strength: 1 },
      ],
    })

    host.uninstallLoraVariant.mockRejectedValueOnce(new Error("locked"))
    await store.getState().beginLoraUninstall("detail", "flux")
    expect(store.getState().loraStack.map((e) => e.id)).toEqual([
      "detail",
      "style",
    ])

    // Its file is shared with another installed LoRA, so it is kept and
    // this LoRA still works: it stays on the stack.
    host.uninstallLoraVariant.mockResolvedValueOnce({
      removed: 0,
      kept: 1,
      skipped: 0,
      failed: [],
    })
    await store.getState().beginLoraUninstall("detail", "flux")
    expect(store.getState().loraStack.map((e) => e.id)).toEqual([
      "detail",
      "style",
    ])

    // Its file couldn't be deleted (locked), so it is still there too.
    host.uninstallLoraVariant.mockResolvedValueOnce({
      removed: 0,
      kept: 0,
      skipped: 0,
      failed: ["loras/flux/detail.safetensors"],
    })
    await store.getState().beginLoraUninstall("detail", "flux")
    expect(store.getState().loraStack.map((e) => e.id)).toEqual([
      "detail",
      "style",
    ])

    await store.getState().beginLoraUninstall("detail", "flux")
    expect(store.getState().loraStack).toEqual([{ id: "style", strength: 1 }])
  })

  it("uninstalls an upscaler by its Catalog row and names it in the toast", async () => {
    const store = createTestStudioStore()
    store.setState({
      upscaleModels: [{ id: "supir-v0q", name: "SUPIR v0Q" }] as never,
    })

    await store.getState().beginUpscaleUninstall("supir-v0q")
    expect(host.uninstallCatalogRow).toHaveBeenCalledWith({
      kind: "upscale",
      id: "supir-v0q",
    })
    expect(notifySuccess).toHaveBeenCalledWith("SUPIR v0Q", "Removed 1 file(s)")

    // A file held open stays installed: warned, not a success.
    host.uninstallCatalogRow.mockResolvedValueOnce({
      removed: 0,
      kept: 1,
      skipped: 0,
      failed: ["checkpoints/SUPIR-v0Q_fp16.safetensors"],
    })
    await store.getState().beginUpscaleUninstall("supir-v0q")
    expect(notifyWarning).toHaveBeenCalledWith(
      "SUPIR v0Q",
      expect.stringContaining("checkpoints/SUPIR-v0Q_fp16.safetensors")
    )

    // Refused (a queued job uses it): explained, never thrown.
    host.uninstallCatalogRow.mockRejectedValueOnce(new Error("in the queue"))
    await store.getState().beginUpscaleUninstall("unknown")
    expect(notifyHostError).toHaveBeenCalledWith(
      new Error("in the queue"),
      "Couldn't uninstall unknown"
    )
  })

  it("uninstalls Ultimate SD Upscale by its Catalog row", async () => {
    const store = createTestStudioStore()
    await store.getState().beginUsduUninstall()
    expect(host.uninstallCatalogRow).toHaveBeenCalledWith({
      kind: "upscale",
      id: "usdu",
    })
    expect(notifySuccess).toHaveBeenCalledWith(
      "Ultimate SD Upscale",
      "Removed 1 file(s)"
    )

    // Refused while a queued job refines with it: explained, never thrown.
    host.uninstallCatalogRow.mockRejectedValueOnce(new Error("in the queue"))
    await store.getState().beginUsduUninstall()
    expect(notifyHostError).toHaveBeenCalledWith(
      new Error("in the queue"),
      "Couldn't uninstall Ultimate SD Upscale"
    )
  })

  it("uninstalls Prompt Tools, then checks the model again so the tools lock", async () => {
    const store = createTestStudioStore()
    const ready = {
      id: "image-to-prompt",
      name: "Qwen3-VL-8B Instruct (4-bit)",
      description: "d",
      ready: true,
      provider: "qwenvl",
    }
    store.setState({ promptToolsWeights: [ready] })
    host.listPromptToolsWeights.mockResolvedValueOnce([
      { ...ready, ready: false },
    ])

    await store.getState().beginPromptToolsUninstall()
    expect(host.uninstallCatalogRow).toHaveBeenCalledWith({
      kind: "prompt-tools",
      provider: "qwenvl",
    })
    expect(notifySuccess).toHaveBeenCalledWith(
      "Prompt Tools",
      "Removed 1 file(s)"
    )
    expect(store.getState().promptToolsWeights?.[0]?.ready).toBe(false)

    // Refused: said why, and the answer is checked again all the same.
    host.uninstallCatalogRow.mockRejectedValueOnce(new Error("job queued"))
    host.listPromptToolsWeights.mockResolvedValueOnce([ready])
    await store.getState().beginPromptToolsUninstall()
    expect(notifyHostError).toHaveBeenCalledWith(
      new Error("job queued"),
      "Couldn't uninstall Prompt Tools"
    )
    expect(store.getState().promptToolsWeights?.[0]?.ready).toBe(true)

    // A failed check keeps the last answer.
    host.listPromptToolsWeights.mockRejectedValueOnce(new Error("offline"))
    await store.getState().refreshPromptToolsWeights()
    expect(store.getState().promptToolsWeights?.[0]?.ready).toBe(true)
  })

  it("installs the missing upscaler and LoRAs, stopping at a token dialog", async () => {
    const store = createTestStudioStore()
    store.setState({
      loraPacks: [
        { id: "hf", variants: [{ arch: "flux", url: "https://hf.co/a" }] },
        {
          id: "civ",
          variants: [{ arch: "flux", url: "https://civitai.com/b" }],
        },
        { id: "after", variants: [{ arch: "flux", url: "https://hf.co/c" }] },
      ] as never,
    })

    await store.getState().beginMissingModelsInstall({
      upscaler: { id: "4x-ultrasharp", name: "4x UltraSharp" },
      loras: [
        { id: "hf", name: "HF", arch: "flux" },
        { id: "bad", name: "Bad", arch: "not-an-arch" },
        { id: "civ", name: "Civ", arch: "flux" },
        { id: "after", name: "After", arch: "flux" },
      ],
    })

    const started = host.ensureDownload.mock.calls.map(([spec]) => spec)
    expect(started).toEqual([
      expect.objectContaining({ kind: "upscale", id: "4x-ultrasharp" }),
      expect.objectContaining({ kind: "lora", id: "hf", arch: "flux" }),
    ])
    // "civ" needs a CivitAI token: its dialog is up, and "after" waits.
    expect(store.getState().civitaiTokenDialogOpen).toBe(true)
    expect(store.getState().pendingInstall).toEqual({
      kind: "lora",
      id: "civ",
      arch: "flux",
    })
  })
})
