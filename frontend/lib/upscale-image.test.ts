import { describe, expect, it } from "vitest"
import { makeBlueprint, makeGalleryRecipe, makeUpscaler } from "@/test/fixtures"
import {
  buildUpscaleRequest,
  initialUpscalePicks,
  refineBlockedReason,
  sourceBlueprint,
  upscaleNotReadyReason,
  type UpscalePicks,
} from "./upscale-image"

const picks: UpscalePicks = {
  modelId: "4x-nomos2-hq-dat2",
  usduEnabled: true,
  usduScale: 4,
  usduSteps: 20,
  usduDenoise: 0.4,
}

const sr = makeUpscaler()
const supir = makeUpscaler({ id: "supir-v0q", name: "SUPIR", kind: "supir" })

describe("refineBlockedReason", () => {
  const sdxl = makeBlueprint({ id: "sdxl", name: "SDXL", arch: "sdxl" })

  it("lets an image refine when the Blueprint that made it is installed", () => {
    const recipe = makeGalleryRecipe({ blueprintId: "sdxl" })
    expect(refineBlockedReason(recipe, [sdxl])).toBeNull()
    expect(sourceBlueprint(recipe, [sdxl])).toBe(sdxl)
  })

  it("says why an image can only be upscaled", () => {
    expect(refineBlockedReason(null, [sdxl])).toMatch(/doesn't say which/)
    expect(refineBlockedReason(makeGalleryRecipe(), [sdxl])).toMatch(
      /can only be upscaled/
    )
    const gone = makeGalleryRecipe({
      blueprintId: "flux",
      blueprintName: "Flux Dev",
    })
    expect(refineBlockedReason(gone, [sdxl])).toBe(
      "Flux Dev isn't installed, so this image can only be upscaled."
    )
    expect(sourceBlueprint(gone, [sdxl])).toBeNull()
    const missingModels = makeBlueprint({
      id: "sdxl",
      name: "SDXL",
      modelCount: 2,
      modelsReady: 1,
    })
    expect(
      refineBlockedReason(makeGalleryRecipe({ blueprintId: "sdxl" }), [
        missingModels,
      ])
    ).toBe("Install SDXL's models to refine with it.")
  })
})

describe("initialUpscalePicks", () => {
  it("starts from Refine, with the image's own arch refine defaults", () => {
    expect(initialUpscalePicks(picks, "krea2", false)).toEqual({
      ...picks,
      usduSteps: 8,
      usduDenoise: 0.15,
    })
    // Unknown arch: keep what Refine holds.
    expect(initialUpscalePicks(picks, null, false)).toEqual(picks)
  })

  it("starts with the refine off when the image can't be refined", () => {
    expect(initialUpscalePicks(picks, null, true).usduEnabled).toBe(false)
  })
})

describe("buildUpscaleRequest", () => {
  it("sends the refine knobs only while the refine is on", () => {
    expect(buildUpscaleRequest(picks, [sr])).toEqual({
      modelId: sr.id,
      usdu: true,
      usduScale: 4,
      usduSteps: 20,
      usduDenoise: 0.4,
    })
    expect(buildUpscaleRequest({ ...picks, usduEnabled: false }, [sr])).toEqual(
      { modelId: sr.id, usdu: false }
    )
  })

  it("never asks SUPIR or SeedVR2 to refine, and resolves a model the list lacks", () => {
    expect(
      buildUpscaleRequest({ ...picks, modelId: supir.id }, [sr, supir])
    ).toEqual({ modelId: supir.id, usdu: false })
    const seedvr2 = makeUpscaler({
      id: "seedvr2-3b",
      kind: "seedvr2",
      scale: 2,
    })
    expect(
      buildUpscaleRequest({ ...picks, modelId: seedvr2.id }, [sr, seedvr2])
    ).toEqual({ modelId: seedvr2.id, usdu: false })
    expect(
      buildUpscaleRequest({ ...picks, modelId: "gone", usduEnabled: false }, [
        sr,
      ])
    ).toEqual({ modelId: sr.id, usdu: false })
  })
})

describe("upscaleNotReadyReason", () => {
  it("waits for the model to be downloaded", () => {
    expect(upscaleNotReadyReason(picks, [sr])).toBeNull()
    expect(upscaleNotReadyReason(picks, [{ ...sr, ready: false }])).toBe(
      "Download Nomos2 first."
    )
    expect(upscaleNotReadyReason(picks, [])).toMatch(/No upscale models/)
  })
})
