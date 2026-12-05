import { beforeEach, describe, expect, it, vi } from "vitest"
import type { HostFns } from "@/test/mocks/host"
import { makePromptToolsModels } from "@/test/fixtures"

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
  listPromptToolsModels: vi.fn<HostFns["listPromptToolsModels"]>(async () =>
    makePromptToolsModels()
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
import {
  flushPersistImageSession,
  schedulePersistImageSession,
} from "./session-persist"

beforeEach(() => vi.clearAllMocks())

describe("createRefineSlice", () => {
  it("the Refine and LoRA setters keep what they're given; toggles save at once, sliders later", () => {
    const store = createTestStudioStore()
    const s = store.getState()

    s.setUpscaleEnabled(true)
    s.setUpscaleModelId("4x-nomos")
    s.setUsduEnabled(true)
    s.setUsduScale(4)
    expect(flushPersistImageSession).toHaveBeenCalledTimes(4)
    expect(schedulePersistImageSession).not.toHaveBeenCalled()

    s.setLoraStack([{ id: "l", strength: 1 }])
    s.setUsduSteps(10)
    s.setUsduDenoise((d) => d + 0.05)
    expect(schedulePersistImageSession).toHaveBeenCalledTimes(3)
    expect(flushPersistImageSession).toHaveBeenCalledTimes(4)

    expect(store.getState()).toMatchObject({
      loraStack: [{ id: "l", strength: 1 }],
      upscaleEnabled: true,
      upscaleModelId: "4x-nomos",
      usduEnabled: true,
      usduScale: 4,
      usduSteps: 10,
      usduDenoise: 0.2,
    })
  })

  it("a CivitAI LoRA asks for a token first, and downloads once there is one", async () => {
    const store = createTestStudioStore()
    store.setState({
      loraPacks: [
        {
          id: "lora1",
          variants: [{ arch: "flux", url: "https://civitai.com/x" }],
        } as never,
      ],
    })

    await store.getState().beginLoraInstall("lora1", "flux")
    expect(store.getState().civitaiTokenDialogOpen).toBe(true)
    expect(store.getState().pendingInstall).toEqual({
      kind: "lora",
      id: "lora1",
      arch: "flux",
    })
    expect(host.ensureDownload).not.toHaveBeenCalled()

    host.providerTokenStatus.mockResolvedValueOnce(
      makeProviderTokenStatus({ civitai: true, civitaiEnvVar: "CIVITAI_TOKEN" })
    )
    await store.getState().beginLoraInstall("lora1", "flux")
    expect(store.getState().hasCivitaiToken).toBe(true)
    expect(store.getState().civitaiTokenEnvVar).toBe("CIVITAI_TOKEN")
    expect(host.ensureDownload).toHaveBeenCalledWith(
      expect.objectContaining({ kind: "lora", id: "lora1", arch: "flux" })
    )
  })

  it("a LoRA whose download can't start says so in a toast", async () => {
    const store = createTestStudioStore()
    store.setState({
      loraPacks: [
        {
          id: "lora1",
          variants: [{ arch: "sdxl", url: "https://hf.co/y" }],
        } as never,
      ],
    })

    host.ensureDownload.mockRejectedValueOnce(new Error("disk full"))
    await store.getState().beginLoraInstall("lora1", "sdxl")
    expect(notifyHostError).toHaveBeenLastCalledWith(
      new Error("disk full"),
      "LoRA install failed"
    )

    // The caught value itself goes to the toast, even when it isn't an Error.
    host.ensureDownload.mockRejectedValueOnce("plain-lora")
    await store.getState().beginLoraInstall("lora1", "sdxl")
    expect(notifyHostError).toHaveBeenLastCalledWith(
      "plain-lora",
      "LoRA install failed"
    )
  })

  it("an upscaler shows as pending while it downloads, and not when it's already there", async () => {
    const store = createTestStudioStore()

    await store.getState().beginUpscaleInstall("u1")
    expect(host.ensureDownload).toHaveBeenCalledWith(
      expect.objectContaining({ kind: "upscale", id: "u1" })
    )
    expect(store.getState().pendingUpscaleIds).toEqual(["u1"])
    // A second click doesn't list it twice.
    await store.getState().beginUpscaleInstall("u1")
    expect(store.getState().pendingUpscaleIds).toEqual(["u1"])

    // Already installed: no download will clear it, so it isn't left pending.
    host.ensureDownload.mockResolvedValueOnce({
      status: "ready",
      jobId: null,
      message: null,
    })
    await store.getState().beginUpscaleInstall("u2")
    expect(store.getState().pendingUpscaleIds).toEqual(["u1"])
  })

  it("an upscaler whose download can't start is no longer pending, and says why", async () => {
    const store = createTestStudioStore()

    host.ensureDownload.mockRejectedValueOnce(new Error("offline"))
    await store.getState().beginUpscaleInstall("u3")
    expect(store.getState().pendingUpscaleIds).toEqual([])
    expect(notifyHostError).toHaveBeenLastCalledWith(
      new Error("offline"),
      "Upscale install failed"
    )

    host.ensureDownload.mockRejectedValueOnce("plain-up")
    await store.getState().beginUpscaleInstall("u4")
    expect(store.getState().pendingUpscaleIds).toEqual([])
    expect(notifyHostError).toHaveBeenLastCalledWith(
      "plain-up",
      "Upscale install failed"
    )
  })

  it("installing Ultimate SD Upscale downloads its Catalog row", async () => {
    const store = createTestStudioStore()
    await store.getState().beginUsduInstall()
    expect(host.ensureDownload).toHaveBeenCalledWith(
      expect.objectContaining({ kind: "upscale", id: "usdu" })
    )
    expect(store.getState().pendingUpscaleIds).toEqual(["usdu"])
  })

  it("Prompt Tools installs the model it is asked for", async () => {
    const store = createTestStudioStore()
    await store.getState().beginPromptToolsInstall("qwen3.5-9b")
    expect(host.ensureDownload).toHaveBeenLastCalledWith(
      expect.objectContaining({ kind: "prompt-tools", provider: "qwen3.5-9b" })
    )
    await store.getState().beginPromptToolsInstall("qwen3.5-4b")
    expect(host.ensureDownload).toHaveBeenLastCalledWith(
      expect.objectContaining({ kind: "prompt-tools", provider: "qwen3.5-4b" })
    )
  })

  it("a Prompt Tools install that fails toasts, then rejects so its gate can show why", async () => {
    const store = createTestStudioStore()
    host.ensureDownload.mockRejectedValueOnce(new Error("pt"))
    await expect(
      store.getState().beginPromptToolsInstall("other")
    ).rejects.toThrow("pt")
    expect(notifyHostError).toHaveBeenLastCalledWith(
      new Error("pt"),
      "Prompt Tools install failed"
    )

    host.ensureDownload.mockRejectedValueOnce("plain-pt")
    await expect(
      store.getState().beginPromptToolsInstall("other2")
    ).rejects.toBe("plain-pt")
    expect(notifyHostError).toHaveBeenLastCalledWith(
      "plain-pt",
      "Prompt Tools install failed"
    )
  })

  it("a LoRA uninstall names the LoRA in its toast, or its id when the pack is gone", async () => {
    const store = createTestStudioStore()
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
  })

  it("a LoRA uninstall that fails says so in a toast", async () => {
    const store = createTestStudioStore()
    host.uninstallLoraVariant.mockRejectedValueOnce(new Error("rm"))
    await store.getState().beginLoraUninstall("lora1", "flux")
    expect(notifyHostError).toHaveBeenCalledWith(
      new Error("rm"),
      "LoRA uninstall failed"
    )
    expect(notifySuccess).not.toHaveBeenCalled()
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
      failed: ["model_patches/SUPIR-v0Q_fp16.safetensors"],
    })
    await store.getState().beginUpscaleUninstall("supir-v0q")
    expect(notifyWarning).toHaveBeenCalledWith(
      "SUPIR v0Q",
      expect.stringContaining("model_patches/SUPIR-v0Q_fp16.safetensors")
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

  it("uninstalls one Prompt Tools model, then checks the models again", async () => {
    const store = createTestStudioStore()
    const both = makePromptToolsModels({
      installed: ["qwen3.5-9b", "qwen3.5-4b"],
      active: "qwen3.5-9b",
    })
    store.setState({ promptToolsModels: both })
    host.listPromptToolsModels.mockResolvedValueOnce(
      makePromptToolsModels({ installed: ["qwen3.5-4b"] })
    )

    await store.getState().beginPromptToolsUninstall("qwen3.5-9b")
    expect(host.uninstallCatalogRow).toHaveBeenCalledWith({
      kind: "prompt-tools",
      provider: "qwen3.5-9b",
    })
    expect(notifySuccess).toHaveBeenCalledWith(
      "Prompt Tools",
      "Removed 1 file(s)"
    )
    // The tools now run the other model.
    expect(store.getState().promptToolsModels?.active).toBe("qwen3.5-4b")

    // Refused: said why, and the answer is checked again all the same.
    host.uninstallCatalogRow.mockRejectedValueOnce(new Error("job queued"))
    host.listPromptToolsModels.mockResolvedValueOnce(both)
    await store.getState().beginPromptToolsUninstall("qwen3.5-9b")
    expect(notifyHostError).toHaveBeenCalledWith(
      new Error("job queued"),
      "Couldn't uninstall Prompt Tools"
    )
    expect(store.getState().promptToolsModels?.active).toBe("qwen3.5-9b")

    // A failed check keeps the last answer.
    host.listPromptToolsModels.mockRejectedValueOnce(new Error("offline"))
    await store.getState().refreshPromptToolsModels()
    expect(store.getState().promptToolsModels?.active).toBe("qwen3.5-9b")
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
