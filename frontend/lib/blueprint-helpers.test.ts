import { describe, expect, it } from "vitest"
import type { Blueprint, GalleryRecipe, LoraPack } from "@/lib/host"
import {
  applyReuseAllSettings,
  catalogInstallLabel,
  catalogOriginLabel,
  isInstalled,
  lockedSeed,
  goneRecipeLoras,
  lorasFromRecipe,
  loraTriggerWords,
  pickDefaultBlueprintId,
  upscaleFromRecipe,
} from "./blueprint-helpers"
import { makeLoraPack } from "@/test/fixtures"

function bp(partial: Partial<Blueprint> & Pick<Blueprint, "id">): Blueprint {
  return {
    name: partial.id,
    category: "image",
    description: "",
    arch: "flux",
    runtime: "comfy",
    source: "official",
    minimumVramGb: null,
    modelCount: 1,
    modelsReady: 1,
    totalSizeBytes: null,
    localSizeBytes: 0,
    dir: "",
    thumbnailPath: null,
    ...partial,
  }
}

const recipe = (values: Record<string, unknown>): GalleryRecipe => ({
  batch: null,
  sourceId: null,
  backgroundRemoved: false,
  chat: null,
  keepUntouchedApplied: false,
  blueprintId: "a",
  blueprintName: "A",
  category: "image",
  runtime: "comfy",
  prompt: "hi",
  values,
})

describe("catalogOriginLabel / catalogInstallLabel", () => {
  it("maps source and install state", () => {
    expect(catalogOriginLabel("mine")).toBe("Mine")
    expect(catalogOriginLabel("official")).toBe("Official")
    expect(catalogInstallLabel(true)).toBe("Installed")
    expect(catalogInstallLabel(false)).toBe("Not installed")
  })
})

describe("isInstalled / pickDefaultBlueprintId", () => {
  it("checks readiness and picks preferred/tab/installed", () => {
    expect(isInstalled(bp({ id: "x", modelCount: 0 }))).toBe(true)
    expect(isInstalled(bp({ id: "x", modelsReady: 0, modelCount: 1 }))).toBe(
      false
    )
    const list = [
      bp({ id: "v", category: "video", modelsReady: 1 }),
      bp({ id: "i0", category: "image", modelsReady: 0 }),
      bp({ id: "i1", category: "image", modelsReady: 1 }),
    ]
    expect(pickDefaultBlueprintId(list, "i0")).toBe("i0")
    expect(pickDefaultBlueprintId(list, "gone")).toBe("i1")
    expect(pickDefaultBlueprintId([list[1]!], null)).toBe("i0")
    expect(pickDefaultBlueprintId([], null)).toBeNull()
  })
})

describe("applyReuseAllSettings", () => {
  it("copies values except prompt/loras/upscale", () => {
    expect(
      applyReuseAllSettings(
        { seed: 1, prompt: "old" },
        recipe({ seed: 9, prompt: "p", loras: [], upscale: {}, cfg: 2 })
      )
    ).toEqual({ seed: 9, prompt: "old", cfg: 2 })
  })

  it("leaves a Vary's start image to the Vary control", () => {
    expect(
      applyReuseAllSettings(
        { seed: 1 },
        recipe({ seed: 9, img2img: { path: "a.png", denoise: 0.4 } })
      )
    ).toEqual({ seed: 9 })
    expect(
      applyReuseAllSettings(
        { seed: 1 },
        recipe({
          seed: 9,
          controlnet: { path: "a.png", controlType: "pose", model: "p.pth" },
        })
      )
    ).toEqual({ seed: 9 })
    // The style reference to its own control.
    expect(
      applyReuseAllSettings(
        { seed: 1 },
        recipe({ seed: 9, styleReference: { path: "s.png", strength: 0.5 } })
      )
    ).toEqual({ seed: 9 })
    // And the layout boxes to the Layout control.
    expect(
      applyReuseAllSettings(
        { seed: 1 },
        recipe({ seed: 9, layout: { boxes: [] } })
      )
    ).toEqual({ seed: 9 })
  })
})

describe("lockedSeed", () => {
  it("locks only seeds the Seed control takes", () => {
    expect(lockedSeed(42)).toBe(42)
    expect(lockedSeed("7")).toBe(7)
    for (const notASeed of [0, -5, 1.5, 2 ** 60, "", " ", "x", null, true]) {
      expect(lockedSeed(notASeed)).toBeNull()
    }
  })
})

describe("upscaleFromRecipe", () => {
  it("defaults when missing/invalid and parses object fields", () => {
    const d = upscaleFromRecipe(recipe({}), "flux")
    expect(d.enabled).toBe(false)
    expect(d.usduSteps).toBe(12)
    expect(d.usduDenoise).toBe(0.2)

    const u = upscaleFromRecipe(
      recipe({
        upscale: {
          modelId: "m1",
          usdu: true,
          usduScale: 4,
          usduSteps: 99,
          usduDenoise: 0.01,
        },
      }),
      "krea2"
    )
    expect(u).toMatchObject({
      enabled: true,
      modelId: "m1",
      usduEnabled: true,
      usduScale: 4,
      usduSteps: 40,
      usduDenoise: 0.05,
    })

    const bad = upscaleFromRecipe(
      recipe({ upscale: { modelId: "", usduSteps: "x", usduDenoise: "y" } }),
      "sdxl"
    )
    expect(bad.modelId).toBe("4x-nomos2-hq-dat2")
    expect(bad.usduSteps).toBe(12)
    expect(bad.usduDenoise).toBe(0.25)
    expect(upscaleFromRecipe(recipe({ upscale: [] })).enabled).toBe(false)
  })
})

describe("lorasFromRecipe", () => {
  const packs: LoraPack[] = [
    {
      id: "pack1",
      name: "P",
      description: "",
      source: "mine",
      triggerWords: [],
      defaultStrength: null,
      strengthMin: null,
      strengthMax: null,
      arches: ["flux"],
      variants: [
        {
          arch: "flux",
          filename: "a.safetensors",
          path: "loras",
          url: "",
          ready: true,
          triggerWords: [],
          license: null,
        },
      ],
      variantsReady: 1,
      variantCount: 1,
      helperFor: [],
      thumbnailPath: null,
    },
  ]

  it("maps id/filename entries and skips invalid", () => {
    expect(lorasFromRecipe(recipe({ loras: "nope" }), packs)).toEqual([])
    expect(
      lorasFromRecipe(
        recipe({
          loras: [
            null,
            { strength: 0.5 },
            { id: "pack1", strength: Number.NaN },
            { id: "pack1", strength: "bad" },
            { id: "pack1", strength: 0.8 },
            { filename: "a.safetensors", strength: 0.3 },
            { filename: "missing.safetensors", strength: 1 },
          ],
        }),
        packs
      )
    ).toEqual([
      { id: "pack1", strength: 0.8 },
      { id: "pack1", strength: 0.3 },
    ])
  })

  it("leaves out LoRAs whose pack is gone, and names them", () => {
    // An image made with a pack an update retired (#299) still reuses, without it.
    const made = recipe({
      loras: [
        {
          id: "cinematic-shot",
          filename: "zy_Cinematic_Shot_K2.safetensors",
          strength: 1,
        },
        { id: "pack1", strength: 0.8 },
        { id: "official@age-slider", strength: -2 },
        { filename: "old-only.safetensors", strength: 1 },
      ],
    })
    expect(lorasFromRecipe(made, packs)).toEqual([
      { id: "pack1", strength: 0.8 },
    ])
    expect(goneRecipeLoras(made, packs)).toEqual([
      "Cinematic Shot",
      "THE age slider",
      "old-only.safetensors",
    ])
    expect(
      goneRecipeLoras(recipe({ loras: [{ id: "pack1", strength: 1 }] }), packs)
    ).toEqual([])
  })
})

describe("loraTriggerWords", () => {
  const variant = (arch: string, triggerWords: string[]) => ({
    arch,
    filename: `${arch}.safetensors`,
    path: "loras",
    url: "",
    ready: true,
    triggerWords,
    license: null,
  })
  const pack = makeLoraPack({
    triggerWords: ["pack_word"],
    variants: [variant("krea2", ["krea_word"]), variant("flux", [])],
  })

  it("uses the arch variant's own words, else the pack's", () => {
    expect(loraTriggerWords(pack, "krea2")).toEqual(["krea_word"])
    expect(loraTriggerWords(pack, "flux")).toEqual(["pack_word"])
    expect(loraTriggerWords(pack, "sdxl")).toEqual(["pack_word"])
    expect(loraTriggerWords(pack, null)).toEqual(["pack_word"])
  })

  it("never puts one variant's words on another arch", () => {
    const krea2Only = makeLoraPack({
      triggerWords: [],
      variants: [variant("krea2", ["zy_cinematic"]), variant("sdxl", [])],
    })
    expect(loraTriggerWords(krea2Only, "sdxl")).toEqual([])
    expect(loraTriggerWords(krea2Only, "krea2")).toEqual(["zy_cinematic"])
  })
})
