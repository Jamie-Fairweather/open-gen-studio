import { describe, expect, it } from "vitest"
import type {
  BlueprintDetail,
  LoraPack,
  LoraVariantInfo,
  UpscaleModelInfo,
} from "@/lib/host"
import {
  describeMissingModels,
  findMissingModels,
  hasMissingModels,
} from "./missing-models"
import { sentLoraStack, skippedLoraStack } from "./payload"
import { planGenerateSubmit } from "./plan-submit"
import type { FindMissingModelsInput } from "./types"
import { makeLicense } from "@/test/fixtures"

function variant(arch: string, ready: boolean): LoraVariantInfo {
  return {
    arch,
    filename: `${arch}.safetensors`,
    path: "loras",
    url: "u",
    ready,
    triggerWords: [],
    license: null,
  }
}

function pack(id: string, variants: LoraVariantInfo[]): LoraPack {
  return {
    id,
    name: id.toUpperCase(),
    description: "",
    source: "mine",
    triggerWords: [],
    defaultStrength: null,
    strengthMin: null,
    strengthMax: null,
    arches: variants.map((v) => v.arch),
    variants,
    variantsReady: variants.filter((v) => v.ready).length,
    variantCount: variants.length,
    helperFor: [],
    thumbnailPath: null,
  }
}

function upscaler(id: string, ready: boolean): UpscaleModelInfo {
  return {
    id,
    name: `Model ${id}`,
    description: "",
    filename: `${id}.pth`,
    url: "u",
    scale: 4,
    kind: "sr",
    ready,
    isDefault: false,
    license: makeLicense(),
  }
}

const detail = {
  id: "bp",
  arch: "flux",
  controls: [],
  capabilities: { negative: false, loras: true },
} as unknown as BlueprintDetail

function input(
  partial: Partial<FindMissingModelsInput> = {}
): FindMissingModelsInput {
  return {
    prompt: "cat",
    controlValues: {},
    activeDetail: detail,
    activeArch: "flux",
    loraStack: [
      { id: "ready", strength: 1 },
      { id: "missing", strength: 1 },
      { id: "sdxl-only", strength: 1 },
    ],
    loraPacks: [
      pack("ready", [variant("flux", true)]),
      // Installed for SDXL only: the flux file is what this job needs.
      pack("missing", [variant("flux", false), variant("sdxl", true)]),
      pack("sdxl-only", [variant("sdxl", false)]),
    ],
    studioTab: "image",
    upscaleEnabled: false,
    upscaleModelId: "4x-ultrasharp",
    usduEnabled: false,
    usduScale: 2,
    usduSteps: 8,
    usduDenoise: 0.15,
    upscaleModels: [upscaler("4x-ultrasharp", false), upscaler("ok", true)],
    ...partial,
  }
}

describe("findMissingModels", () => {
  it("lists stacked LoRAs whose file for the Blueprint's arch is not installed", () => {
    // "sdxl-only" is not sent to a flux Blueprint, so it is not missing either.
    expect(findMissingModels(input())).toEqual({
      loras: [{ id: "missing", name: "MISSING", arch: "flux" }],
      upscaler: null,
    })
  })

  it("ignores the stack when the Blueprint takes no LoRAs or has no arch", () => {
    const noLoras = {
      ...detail,
      capabilities: { negative: false, loras: false },
    } as BlueprintDetail
    expect(findMissingModels(input({ activeDetail: noLoras })).loras).toEqual(
      []
    )
    expect(findMissingModels(input({ activeArch: null })).loras).toEqual([])
  })

  it("flags the Refine upscaler only when it is on, sent and not installed", () => {
    expect(findMissingModels(input({ upscaleEnabled: true })).upscaler).toEqual(
      { id: "4x-ultrasharp", name: "Model 4x-ultrasharp" }
    )
    expect(
      findMissingModels(input({ upscaleEnabled: true, upscaleModelId: "ok" }))
        .upscaler
    ).toBeNull()
    // Refine is image-only: a video tab never sends it.
    expect(
      findMissingModels(input({ upscaleEnabled: true, studioTab: "video" }))
        .upscaler
    ).toBeNull()
    expect(
      findMissingModels(input({ upscaleEnabled: true, studioTab: "chat" }))
        .upscaler
    ).toBeNull()
    // The list has not loaded yet: leave it to the host's own check.
    expect(
      findMissingModels(input({ upscaleEnabled: true, upscaleModels: [] }))
        .upscaler
    ).toBeNull()
  })
})

describe("LoRA families", () => {
  const pony = {
    ...detail,
    arch: "pony",
    capabilities: { negative: true, loras: true },
  } as BlueprintDetail
  const ponyInput = input({ activeDetail: pony, activeArch: "pony" })

  it("sends an SDXL LoRA to a Pony Blueprint and installs the SDXL file", () => {
    expect(sentLoraStack(ponyInput).map((e) => e.id)).toEqual([
      "missing",
      "sdxl-only",
    ])
    // "missing" has an installed SDXL file; "sdxl-only" needs its SDXL file.
    expect(findMissingModels(ponyInput).loras).toEqual([
      { id: "sdxl-only", name: "SDXL-ONLY", arch: "sdxl" },
    ])
  })

  it("names what it leaves out instead of dropping it silently", () => {
    expect(skippedLoraStack(ponyInput).map((e) => e.id)).toEqual(["ready"])
    expect(skippedLoraStack(input()).map((e) => e.id)).toEqual(["sdxl-only"])
    // A pack that is gone is left out too.
    expect(
      skippedLoraStack(input({ loraStack: [{ id: "deleted", strength: 1 }] }))
    ).toEqual([{ id: "deleted", strength: 1 }])
    // No LoRAs on this Blueprint at all: nothing is "skipped".
    const noLoras = {
      ...detail,
      capabilities: { negative: false, loras: false },
    } as BlueprintDetail
    expect(skippedLoraStack(input({ activeDetail: noLoras }))).toEqual([])
  })
})

describe("describeMissingModels", () => {
  it("names each missing model in one plain sentence", () => {
    expect(
      describeMissingModels({
        loras: [{ id: "a", name: "Detail", arch: "flux" }],
        upscaler: null,
      })
    ).toBe("Detail (LoRA) isn't installed yet. Install, then Generate again.")
    expect(
      describeMissingModels({
        loras: [{ id: "a", name: "Detail", arch: "flux" }],
        upscaler: { id: "u", name: "4x UltraSharp" },
      })
    ).toBe(
      "Detail (LoRA), 4x UltraSharp (upscaler) aren't installed yet. Install, then Generate again."
    )
  })
})

describe("planGenerateSubmit with missing models", () => {
  const base = {
    catalogReady: true,
    blueprintId: "bp1",
    installed: true,
    detailState: "ready" as const,
    prompt: "cat",
  }

  it("offers Install first instead of queueing a job that will fail", () => {
    const missing = findMissingModels(input({ upscaleEnabled: true }))
    expect(hasMissingModels(missing)).toBe(true)
    expect(planGenerateSubmit({ ...base, missingModels: missing })).toEqual({
      action: "install-models-first",
      missing,
    })
    // Still waits for the Blueprint's own detail first.
    expect(
      planGenerateSubmit({
        ...base,
        detailState: "loading",
        missingModels: missing,
      })
    ).toEqual({ action: "wait-detail" })
  })

  it("submits when nothing is missing", () => {
    const none = { loras: [], upscaler: null }
    expect(hasMissingModels(none)).toBe(false)
    expect(planGenerateSubmit({ ...base, missingModels: none })).toEqual({
      action: "submit",
      blueprintId: "bp1",
    })
  })
})
