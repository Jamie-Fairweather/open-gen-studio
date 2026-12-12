import { describe, expect, it } from "vitest"
import type { Blueprint, RuntimeInstall, SystemSpecs } from "@/lib/host"
import type { AppMode } from "@/lib/app-mode"
import { makeGpuInfo, makePromptToolsModels } from "@/test/fixtures"
import {
  belowHardwareFloor,
  bytesToGb,
  chatModelRequired,
  savedStartMode,
  type FirstRunStep,
  forceFirstRunSpecs,
  formatSpecGb,
  gpuUnsupportedReason,
  FIRST_RUN_RECOMMENDED,
  mergeSystemSpecs,
  needsAccount,
  noAccountPick,
  vramBytesFromGpu,
  hasInstalledOfficialBlueprint,
  isComfyReady,
  meetsMinimumSpecs,
  needsGpuStep,
  needsFirstRun,
  needsSpecsStep,
  resolveFirstRunComplete,
  soleInstalledOfficialBlueprintId,
  officialBlueprintsForFirstRun,
  parseFirstRunState,
  partitionRecommended,
  pickChatModelId,
  recommendedBlurb,
  resolveFirstRunStep,
  serializeFirstRunState,
  stepAfterStorage,
} from "./helpers"

function bp(partial: Partial<Blueprint> & { id: string }): Blueprint {
  return {
    name: partial.id,
    category: "image",
    description: "",
    arch: "x",
    runtime: "comfyui",
    source: "official",
    minimumVramGb: null,
    modelCount: 1,
    modelsReady: 0,
    totalSizeBytes: null,
    localSizeBytes: 0,
    dir: "",
    thumbnailPath: null,
    ...partial,
  }
}

function runtime(partial: Partial<RuntimeInstall> = {}): RuntimeInstall {
  return {
    id: "r1",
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

function specs(partial: Partial<SystemSpecs> = {}): SystemSpecs {
  return {
    ramBytes: 32 * 1024 ** 3,
    vramBytes: 12 * 1024 ** 3,
    gpuName: "Test GPU",
    ...partial,
  }
}

describe("first-run helpers", () => {
  it("round-trips first-run state", () => {
    const state = {
      step: "install" as const,
      blueprintId: "krea2-turbo",
      specsBypassed: true,
      chatModelId: null,
      startMode: null,
    }
    expect(parseFirstRunState(serializeFirstRunState(state))).toEqual(state)
    expect(parseFirstRunState("nope")).toBeNull()
    expect(parseFirstRunState(JSON.stringify({ step: "nope" }))).toBeNull()
    expect(
      parseFirstRunState(
        JSON.stringify({ step: "storage", blueprintId: null, hfSkipped: false })
      )
    ).toEqual({
      step: "storage",
      blueprintId: null,
      specsBypassed: false,
      chatModelId: null,
      startMode: null,
    })
    expect(
      parseFirstRunState(
        JSON.stringify({ step: "specs", blueprintId: null, hfSkipped: false })
      )
    ).toEqual({
      step: "specs",
      blueprintId: null,
      specsBypassed: false,
      chatModelId: null,
      startMode: null,
    })
  })

  it("reads a save on the retired Hugging Face step as Install", () => {
    expect(
      parseFirstRunState(
        JSON.stringify({
          step: "hf",
          blueprintId: "krea2-turbo",
          specsBypassed: true,
        })
      )
    ).toEqual({
      step: "install",
      blueprintId: "krea2-turbo",
      specsBypassed: true,
      chatModelId: null,
      startMode: null,
    })
    expect(parseFirstRunState(JSON.stringify({ step: 3 }))).toBeNull()
  })

  it("reads the start-mode step and its pick, and older saves without one", () => {
    expect(
      parseFirstRunState(
        JSON.stringify({ step: "mode", blueprintId: null, startMode: "studio" })
      )
    ).toMatchObject({ step: "mode", startMode: "studio" })
    expect(
      parseFirstRunState(JSON.stringify({ step: "storage" }))?.startMode
    ).toBeNull()
    expect(
      parseFirstRunState(JSON.stringify({ step: "storage", startMode: "x" }))
        ?.startMode
    ).toBeNull()
  })

  it("stands an older save past Blueprint for Chat, and an earlier one for no pick", () => {
    const save = (step: FirstRunStep, startMode: AppMode | null = null) => ({
      step,
      blueprintId: "krea2-turbo",
      specsBypassed: false,
      chatModelId: null,
      startMode,
    })
    expect(savedStartMode(null)).toBeNull()
    expect(savedStartMode(save("storage"))).toBeNull()
    expect(savedStartMode(save("blueprint"))).toBeNull()
    expect(savedStartMode(save("chat-model"))).toBe("chat")
    expect(savedStartMode(save("install"))).toBe("chat")
    expect(savedStartMode(save("install", "studio"))).toBe("studio")
  })

  it("asks for a chat model only with Chat on and starting in Chat", () => {
    expect(chatModelRequired(true, "chat")).toBe(true)
    expect(chatModelRequired(true, "studio")).toBe(false)
    expect(chatModelRequired(true, null)).toBe(false)
    expect(chatModelRequired(false, "chat")).toBe(false)
    expect(chatModelRequired(undefined, "chat")).toBe(false)
  })

  it("reads the Chat model step and its pick, and older saves without one", () => {
    expect(
      parseFirstRunState(
        JSON.stringify({
          step: "chat-model",
          blueprintId: "krea2-turbo",
          specsBypassed: false,
          chatModelId: "qwen3.5-4b",
        })
      )
    ).toEqual({
      step: "chat-model",
      blueprintId: "krea2-turbo",
      specsBypassed: false,
      chatModelId: "qwen3.5-4b",
      startMode: null,
    })
    // A save from before the step existed has no pick.
    expect(
      parseFirstRunState(
        JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          specsBypassed: false,
        })
      )?.chatModelId
    ).toBeNull()
    // An id that names no chat model reads as no pick.
    expect(
      parseFirstRunState(
        JSON.stringify({
          step: "chat-model",
          blueprintId: "krea2-turbo",
          chatModelId: "qwen3-vl-8b",
        })
      )?.chatModelId
    ).toBeNull()
  })

  it("shows the user's chat model pick, else the recommended one", () => {
    const models = makePromptToolsModels({ recommended: "qwen3.5-4b" })
    expect(pickChatModelId(null, "qwen3.5-9b")).toBeNull()
    expect(pickChatModelId(models, null)).toBe("qwen3.5-4b")
    expect(pickChatModelId(models, "qwen3.5-9b")).toBe("qwen3.5-9b")
    expect(
      pickChatModelId(
        makePromptToolsModels({ recommended: "qwen3.5-9b" }),
        null
      )
    ).toBe("qwen3.5-9b")
  })

  it("detects Comfy ready vs not", () => {
    expect(isComfyReady([])).toBe(false)
    expect(
      isComfyReady([runtime({ installState: "installing", installPath: "" })])
    ).toBe(false)
    expect(isComfyReady([runtime()])).toBe(true)
    expect(isComfyReady([runtime({ status: "running" })])).toBe(true)
    // Configure wrote the path, but extensions are still installing.
    expect(isComfyReady([runtime({ installState: "installing" })])).toBe(false)
    expect(isComfyReady([runtime({ installState: "failed" })])).toBe(false)
  })

  it("never gates the studio on a failed start", () => {
    const installed = bp({ id: "krea2-turbo", modelsReady: 1 })
    const timedOut = runtime({
      status: "stopped",
      lastStartError: "ComfyUI did not become healthy on port 8188 in time.",
    })
    expect(isComfyReady([timedOut])).toBe(true)
    // Even before the flag is saved, a failed start never counts as "not set up".
    expect(
      resolveFirstRunComplete({
        settings: {},
        runtimes: [timedOut],
        blueprints: [installed],
      }).complete
    ).toBe(true)
  })

  it("gates only on the saved first-run flag", () => {
    expect(needsFirstRun(false)).toBe(true)
    expect(needsFirstRun(true)).toBe(false)
    // Not read yet: never shows the wizard on a guess.
    expect(needsFirstRun(null)).toBe(false)
  })

  it("keeps first-run done whatever is installed later", () => {
    const flagged = { first_run_complete: "1" }
    // Every Blueprint uninstalled, ComfyUI failed: still done.
    expect(
      resolveFirstRunComplete({
        settings: flagged,
        runtimes: [runtime({ installState: "failed" })],
        blueprints: [bp({ id: "krea2-turbo", modelsReady: 0 })],
      })
    ).toEqual({ complete: true, migrate: false })
    expect(
      resolveFirstRunComplete({
        settings: flagged,
        runtimes: [],
        blueprints: [],
      })
    ).toEqual({ complete: true, migrate: false })
  })

  it("starts first-run on a fresh install and while the wizard is mid-way", () => {
    expect(
      resolveFirstRunComplete({ settings: {}, runtimes: [], blueprints: [] })
    ).toEqual({ complete: false, migrate: false })
    // Wizard progress saved: not done, even with ComfyUI already installed.
    expect(
      resolveFirstRunComplete({
        settings: {
          ui_first_run_v1: JSON.stringify({
            step: "install",
            blueprintId: "krea2-turbo",
          }),
        },
        runtimes: [runtime()],
        blueprints: [],
      })
    ).toEqual({ complete: false, migrate: false })
  })

  it("migrates installs from before the flag existed", () => {
    const installed = bp({ id: "krea2-turbo", modelsReady: 1 })
    // Old "done": wizard progress cleared, setup installed.
    expect(
      resolveFirstRunComplete({
        settings: { ui_first_run_v1: "" },
        runtimes: [runtime()],
        blueprints: [installed],
      })
    ).toEqual({ complete: true, migrate: true })
    // Last Official Blueprint already uninstalled: ComfyUI alone still counts.
    expect(
      resolveFirstRunComplete({
        settings: {},
        runtimes: [runtime()],
        blueprints: [],
      })
    ).toEqual({ complete: true, migrate: true })
    // Unreadable settings fall back to the same check.
    expect(
      resolveFirstRunComplete({
        settings: null,
        runtimes: [],
        blueprints: [installed],
      })
    ).toEqual({ complete: true, migrate: true })
  })

  it("finds the only installed Official Blueprint", () => {
    const a = bp({ id: "a", modelsReady: 1 })
    const b = bp({ id: "b", modelsReady: 1 })
    const mine = bp({ id: "mine", modelsReady: 1, source: "mine" })
    const missing = bp({ id: "missing", modelsReady: 0 })
    expect(soleInstalledOfficialBlueprintId([a, mine, missing])).toBe("a")
    expect(soleInstalledOfficialBlueprintId([a, b])).toBeNull()
    expect(soleInstalledOfficialBlueprintId([mine, missing])).toBeNull()
    expect(soleInstalledOfficialBlueprintId(null)).toBeNull()
  })

  it("detects an installed Official blueprint", () => {
    const installed = bp({ id: "krea2-turbo", modelsReady: 1 })
    expect(hasInstalledOfficialBlueprint([installed])).toBe(true)
    expect(hasInstalledOfficialBlueprint(null)).toBe(false)
    expect(hasInstalledOfficialBlueprint(undefined)).toBe(false)
  })

  it("lists every Official image Blueprint in first-run, token-needing ones too", () => {
    const list = officialBlueprintsForFirstRun([
      bp({ id: "a" }),
      bp({ id: "b", requiresHfToken: true }),
      bp({ id: "c", source: "mine" }),
      bp({ id: "d", category: "video" }),
      bp({ id: "e", requiresCivitaiToken: true }),
    ])
    expect(list.map((b) => b.id)).toEqual(["a", "b", "e"])
  })

  it("says which picks need an account", () => {
    expect(needsAccount(bp({ id: "a" }))).toBe(false)
    expect(needsAccount(bp({ id: "b", requiresHfToken: true }))).toBe(true)
    expect(needsAccount(bp({ id: "c", requiresCivitaiToken: true }))).toBe(true)
  })

  it("suggests the best pick that needs no account and fits the GPU", () => {
    const catalog = [
      bp({ id: "ideogram4-6", requiresHfToken: true, minimumVramGb: 16 }),
      bp({ id: "flux3-image-klein", requiresHfToken: true, minimumVramGb: 8 }),
      bp({ id: "krea2-turbo", requiresHfToken: true, minimumVramGb: 8 }),
      bp({ id: "z-image-turbo", name: "Z-Image Turbo", minimumVramGb: 8 }),
      bp({ id: "big-open", name: "A big open one", minimumVramGb: 24 }),
      bp({ id: "small-open", name: "B small open one", minimumVramGb: 8 }),
    ]
    // On 8 GB Ideogram doesn't fit, so the Z-Image Turbo backup is recommended and wins.
    expect(noAccountPick(catalog, 8)?.id).toBe("z-image-turbo")
    // On 24 GB every featured pick fits, so no backup: the first other one by name.
    expect(noAccountPick(catalog, 24)?.id).toBe("big-open")
    // A featured pick that needs no account comes before the rest.
    const openKrea = catalog.map((b) =>
      b.id === "krea2-turbo" ? { ...b, requiresHfToken: false } : b
    )
    expect(noAccountPick(openKrea, 8)?.id).toBe("krea2-turbo")
    expect(
      noAccountPick(
        catalog.filter((b) => needsAccount(b)),
        8
      )
    ).toBeNull()
  })

  it("recommends Ideogram 4.6, FLUX 3 Image Klein and Krea 2 Turbo, in that order", () => {
    expect(FIRST_RUN_RECOMMENDED.map((r) => r.id)).toEqual([
      "ideogram4-6",
      "flux3-image-klein",
      "krea2-turbo",
    ])
    const { recommended, rest } = partitionRecommended([
      bp({ id: "z-image-turbo", name: "Z" }),
      bp({ id: "other", name: "Other" }),
      bp({ id: "krea2-turbo", name: "Krea", requiresHfToken: true }),
      bp({ id: "flux3-image-klein", name: "Flux", requiresHfToken: true }),
      bp({ id: "ideogram4-6", name: "Ideogram", requiresHfToken: true }),
      bp({ id: "flux2-dev", name: "Flux 2" }),
    ])
    expect(recommended.map((b) => b.id)).toEqual([
      "ideogram4-6",
      "flux3-image-klein",
      "krea2-turbo",
    ])
    expect(rest.map((b) => b.id)).toEqual([
      "flux2-dev",
      "other",
      "z-image-turbo",
    ])
  })

  it("gates on RAM/VRAM minimums and fails closed for unknown VRAM", () => {
    expect(meetsMinimumSpecs(specs())).toBe(true)
    expect(
      meetsMinimumSpecs(
        specs({ ramBytes: 8 * 1024 ** 3, vramBytes: 12 * 1024 ** 3 })
      )
    ).toBe(false)
    expect(
      meetsMinimumSpecs(
        specs({ ramBytes: 32 * 1024 ** 3, vramBytes: 4 * 1024 ** 3 })
      )
    ).toBe(false)
    expect(meetsMinimumSpecs(specs({ vramBytes: null }))).toBe(false)
    expect(needsSpecsStep({ specs: specs(), specsBypassed: false })).toBe(false)
    expect(
      needsSpecsStep({
        specs: specs({ vramBytes: null }),
        specsBypassed: false,
      })
    ).toBe(true)
    expect(
      needsSpecsStep({
        specs: specs({ vramBytes: null }),
        specsBypassed: true,
      })
    ).toBe(false)
    expect(bytesToGb(8 * 1024 ** 3)).toBe(8)
    expect(formatSpecGb(8)).toBe("8 GB")
    expect(formatSpecGb(null)).toBe("Unknown")
  })

  it("forceFirstRunSpecs env previews Hardware even when over min", () => {
    const prev = process.env.NEXT_PUBLIC_FORCE_FIRST_RUN_SPECS
    try {
      process.env.NEXT_PUBLIC_FORCE_FIRST_RUN_SPECS = "1"
      expect(forceFirstRunSpecs()).toBe(true)
      expect(needsSpecsStep({ specs: specs(), specsBypassed: false })).toBe(
        true
      )
      expect(needsSpecsStep({ specs: specs(), specsBypassed: true })).toBe(
        false
      )
      expect(needsFirstRun(true)).toBe(true)
      expect(
        resolveFirstRunStep({
          persisted: {
            step: "blueprint",
            blueprintId: "krea2-turbo",
            specsBypassed: true,
            chatModelId: null,
            startMode: null,
          },
          gpu: null,
          savedVendor: "nvidia",
          storageChosen: true,
          specs: specs(),
        })
      ).toBe("specs")
      process.env.NEXT_PUBLIC_FORCE_FIRST_RUN_SPECS = "0"
      expect(forceFirstRunSpecs()).toBe(false)
    } finally {
      if (prev === undefined) {
        delete process.env.NEXT_PUBLIC_FORCE_FIRST_RUN_SPECS
      } else {
        process.env.NEXT_PUBLIC_FORCE_FIRST_RUN_SPECS = prev
      }
    }
  })

  it("merges VRAM from GpuInfo when system specs are missing", () => {
    const gpu = {
      available: true,
      name: "NVIDIA GeForce RTX 4080 SUPER",
      memoryTotal: "16376 MiB",
      driverVersion: null,
      vendor: "nvidia" as const,
      nvidiaVariant: null,
      needsVendorChoice: true,
      unsupportedReason: null,
      adapters: [
        {
          vendor: "nvidia" as const,
          name: "NVIDIA GeForce RTX 4080 SUPER",
          memoryTotal: "16376 MiB",
          driverVersion: null,
          computeCap: null,
          cudaVersion: null,
          integrated: false,
          cudaIndex: null,
          unsupportedReason: null,
        },
        {
          vendor: "amd" as const,
          name: "AMD Radeon(TM) Graphics",
          memoryTotal: "512 MiB",
          driverVersion: null,
          computeCap: null,
          cudaVersion: null,
          integrated: false,
          cudaIndex: null,
          unsupportedReason: null,
        },
      ],
      error: null,
    }
    expect(vramBytesFromGpu(gpu)).toBe(16376 * 1024 ** 2)
    const merged = mergeSystemSpecs(
      { ramBytes: 32 * 1024 ** 3, vramBytes: null, gpuName: null },
      gpu
    )
    expect(merged.vramBytes).toBe(16376 * 1024 ** 2)
    expect(merged.gpuName).toBe("NVIDIA GeForce RTX 4080 SUPER")
    expect(meetsMinimumSpecs(merged)).toBe(true)

    // Unit / invalid / fallbacks for memoryTotalToBytes + mergeSystemSpecs.
    expect(
      vramBytesFromGpu({
        ...gpu,
        memoryTotal: "2 TiB",
        adapters: [{ ...gpu.adapters[0], memoryTotal: "1 GiB" }],
      })
    ).toBe(2 * 1024 ** 4)
    expect(
      vramBytesFromGpu({
        ...gpu,
        memoryTotal: "not-a-size",
        adapters: [{ ...gpu.adapters[0], memoryTotal: "0 MiB" }],
      })
    ).toBeNull()
    expect(
      vramBytesFromGpu({
        ...gpu,
        memoryTotal: null,
        adapters: [{ ...gpu.adapters[0], memoryTotal: null }],
      })
    ).toBeNull()
    expect(
      mergeSystemSpecs(
        { ramBytes: null, vramBytes: 8 * 1024 ** 3, gpuName: "Fallback" },
        null
      )
    ).toEqual({
      ramBytes: null,
      vramBytes: 8 * 1024 ** 3,
      gpuName: "Fallback",
    })
    expect(
      mergeSystemSpecs(null, {
        ...gpu,
        name: null,
        adapters: [
          {
            vendor: "amd" as const,
            name: "RX 7900",
            memoryTotal: "20 GiB",
            driverVersion: null,
            computeCap: null,
            cudaVersion: null,
            integrated: false,
            cudaIndex: null,
            unsupportedReason: null,
          },
        ],
      }).gpuName
    ).toBe("RX 7900")
  })

  it("resolves step from specs, storage, GPU need, and persisted progress", () => {
    const gpu = {
      available: true,
      name: null,
      memoryTotal: null,
      driverVersion: null,
      vendor: null,
      nvidiaVariant: null,
      needsVendorChoice: true,
      unsupportedReason: null,
      adapters: [],
      error: null,
    }
    const under = specs({ vramBytes: 2 * 1024 ** 3 })
    const ok = specs()
    expect(
      resolveFirstRunStep({
        persisted: null,
        gpu,
        savedVendor: "",
        storageChosen: false,
        specs: under,
      })
    ).toBe("specs")
    expect(
      resolveFirstRunStep({
        persisted: {
          step: "specs",
          blueprintId: null,
          specsBypassed: true,
          chatModelId: null,
          startMode: null,
        },
        gpu,
        savedVendor: "",
        storageChosen: false,
        specs: under,
      })
    ).toBe("storage")
    expect(
      resolveFirstRunStep({
        persisted: null,
        gpu,
        savedVendor: "",
        storageChosen: false,
        specs: ok,
      })
    ).toBe("storage")
    expect(
      resolveFirstRunStep({
        persisted: {
          step: "storage",
          blueprintId: null,
          specsBypassed: false,
          chatModelId: null,
          startMode: null,
        },
        gpu,
        savedVendor: "",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("gpu")
    expect(
      resolveFirstRunStep({
        persisted: null,
        gpu,
        savedVendor: "",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("gpu")
    expect(
      resolveFirstRunStep({
        persisted: null,
        gpu: { ...gpu, needsVendorChoice: false },
        savedVendor: "",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("blueprint")
    expect(
      resolveFirstRunStep({
        persisted: {
          step: "blueprint",
          blueprintId: null,
          specsBypassed: false,
          chatModelId: null,
          startMode: null,
        },
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("blueprint")
    // A save on the old Hugging Face step carries on to Install (with a saved GPU).
    const oldHfSave = parseFirstRunState(
      JSON.stringify({ step: "hf", blueprintId: "krea2-turbo" })
    )
    expect(
      resolveFirstRunStep({
        persisted: oldHfSave,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("install")
    expect(
      resolveFirstRunStep({
        persisted: oldHfSave,
        gpu,
        savedVendor: "",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("gpu")
    expect(
      resolveFirstRunStep({
        persisted: {
          step: "blueprint",
          blueprintId: null,
          specsBypassed: false,
          chatModelId: null,
          startMode: null,
        },
        gpu,
        savedVendor: "",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("gpu")
    expect(
      resolveFirstRunStep({
        persisted: parseFirstRunState(
          JSON.stringify({ step: "hf", blueprintId: null })
        ),
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("blueprint")
    expect(
      resolveFirstRunStep({
        persisted: {
          step: "install",
          blueprintId: "krea2-turbo",
          specsBypassed: false,
          chatModelId: null,
          startMode: null,
        },
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("install")
    // Install with no GPU saved yet asks for it first: ComfyUI is built for that GPU.
    expect(
      resolveFirstRunStep({
        persisted: {
          step: "install",
          blueprintId: "krea2-turbo",
          specsBypassed: false,
          chatModelId: null,
          startMode: null,
        },
        gpu,
        savedVendor: "",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("gpu")
    expect(
      resolveFirstRunStep({
        persisted: {
          step: "gpu",
          blueprintId: null,
          specsBypassed: false,
          chatModelId: null,
          startMode: null,
        },
        gpu: { ...gpu, needsVendorChoice: false },
        savedVendor: "nvidia",
        storageChosen: true,
        specs: ok,
      })
    ).toBe("blueprint")
    expect(needsGpuStep(gpu, "")).toBe(true)
    expect(needsGpuStep(gpu, "nvidia")).toBe(false)
    expect(stepAfterStorage(gpu, "")).toBe("gpu")
    expect(stepAfterStorage({ ...gpu, needsVendorChoice: false }, "")).toBe(
      "blueprint"
    )
  })

  it("only recommends featured picks that fit the detected VRAM", () => {
    const catalog = [
      bp({ id: "ideogram4-6", name: "Ideogram", minimumVramGb: 16 }),
      bp({ id: "flux3-image-klein", name: "Flux", minimumVramGb: 8 }),
      bp({ id: "krea2-turbo", name: "Krea", minimumVramGb: 8 }),
    ]
    const eightGb = partitionRecommended(catalog, 8188 / 1024)
    expect(eightGb.recommended.map((b) => b.id)).toEqual([
      "flux3-image-klein",
      "krea2-turbo",
    ])
    expect(eightGb.rest.map((b) => b.id)).toEqual(["ideogram4-6"])
    // With the backup in the catalog, it fills in on 8 GB but not on a bigger card.
    const withBackup = [
      ...catalog,
      bp({ id: "z-image-turbo", name: "Z", minimumVramGb: 8 }),
    ]
    expect(
      partitionRecommended(withBackup, 8).recommended.map((b) => b.id)
    ).toEqual(["flux3-image-klein", "krea2-turbo", "z-image-turbo"])
    expect(
      partitionRecommended(withBackup, 24).recommended.map((b) => b.id)
    ).toEqual(["ideogram4-6", "flux3-image-klein", "krea2-turbo"])
    expect(
      partitionRecommended(withBackup).recommended.map((b) => b.id)
    ).not.toContain("z-image-turbo")
    // Unknown VRAM can't rule anything out.
    expect(partitionRecommended(catalog).recommended).toHaveLength(3)
    expect(partitionRecommended(catalog, 24).recommended).toHaveLength(3)
  })

  it("passes a normal 16 GB RAM / 8 GB VRAM PC", () => {
    // Windows' usable RAM total and an 8 GB card reporting 8188 MiB.
    const normal = specs({
      ramBytes: 15.6 * 1024 ** 3,
      vramBytes: 8188 * 1024 ** 2,
    })
    expect(meetsMinimumSpecs(normal)).toBe(true)
    expect(needsSpecsStep({ specs: normal, specsBypassed: false })).toBe(false)
  })

  it("shows Hardware for a GPU that can't run its build, even with enough memory", () => {
    const uhd = makeGpuInfo({
      available: true,
      vendor: "intel",
      unsupportedReason: "Intel(R) UHD Graphics 620 can't run it.",
    })
    expect(gpuUnsupportedReason(uhd)).toBe(
      "Intel(R) UHD Graphics 620 can't run it."
    )
    expect(belowHardwareFloor(specs(), uhd)).toBe(true)
    expect(belowHardwareFloor(specs(), makeGpuInfo())).toBe(false)
    expect(
      needsSpecsStep({ specs: specs(), gpu: uhd, specsBypassed: false })
    ).toBe(true)
    expect(
      needsSpecsStep({ specs: specs(), gpu: uhd, specsBypassed: true })
    ).toBe(false)
    expect(
      resolveFirstRunStep({
        persisted: null,
        gpu: uhd,
        savedVendor: "intel",
        storageChosen: true,
        specs: specs(),
      })
    ).toBe("specs")
  })

  it("sorts non-recommended blueprints by name", () => {
    const { rest } = partitionRecommended([
      bp({ id: "zeta", name: "Zeta" }),
      bp({ id: "alpha", name: "Alpha" }),
    ])
    expect(rest.map((b) => b.id)).toEqual(["alpha", "zeta"])
  })

  it("returns recommended blurbs only for known ids", () => {
    expect(recommendedBlurb("krea2-turbo")).toEqual(expect.any(String))
    expect(recommendedBlurb("not-a-real-id")).toBeNull()
  })
})
