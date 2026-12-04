import { describe, expect, it } from "vitest"
import { RECIPE_ARCHES, RECIPE_ARCH_PROFILES } from "@/lib/arch"
import { makeControlModel } from "@/test/fixtures"
import {
  STYLE_STRENGTH_DEFAULT,
  STYLE_STRENGTH_MAX,
  STYLE_STRENGTH_MIN,
  clampStyleStrength,
  formatStyleStrength,
  missingStyleModels,
  styleModelsFor,
  styleReferenceArchList,
  styleReferenceOf,
  styleReferenceRequest,
  styleStrengthOf,
  type StyleReferenceInput,
} from "./style-reference"

const ready: StyleReferenceInput = {
  styleImage: { path: "C:/gallery/look.png", sourceId: "g1" },
  styleStrength: 0.8,
  studioTab: "image",
  activeArch: "sdxl",
}

const reduxRow = makeControlModel({
  id: "style-flux-redux",
  name: "Flux Redux",
  kind: "styleReference",
  family: null,
  controlTypes: [],
  styleReference: "fluxRedux",
  filename: null,
})

describe("style reference", () => {
  it("takes how each arch runs one from the Rust profiles", () => {
    expect(styleReferenceOf("sd15")).toBe("ipAdapterSd15")
    expect(styleReferenceOf("sdxl")).toBe("ipAdapterSdxl")
    expect(styleReferenceOf("pony")).toBe("ipAdapterSdxl")
    expect(styleReferenceOf("illustrious")).toBe("ipAdapterSdxl")
    expect(styleReferenceOf("flux")).toBe("fluxRedux")
    expect(styleReferenceOf("flux2")).toBeNull()
    expect(styleReferenceOf("not-an-arch")).toBeNull()
    expect(styleReferenceOf(null)).toBeNull()
    for (const arch of RECIPE_ARCHES) {
      expect(styleReferenceOf(arch)).toBe(
        RECIPE_ARCH_PROFILES[arch].styleReference
      )
    }
    // Families only: Pony and Illustrious run SDXL's.
    const list = styleReferenceArchList()
    expect(list).toContain("SDXL")
    expect(list).toContain("Flux.1")
    expect(list).not.toContain("Pony")
    expect(list).toMatch(/ or [^,]+$/)
  })

  it("sends the picture on the Image tab for an arch that takes one", () => {
    expect(styleReferenceRequest(ready)).toEqual({
      path: "C:/gallery/look.png",
      strength: 0.8,
    })
    expect(
      styleReferenceRequest({ ...ready, styleStrength: undefined })
    ).toEqual({ path: "C:/gallery/look.png", strength: STYLE_STRENGTH_DEFAULT })
    expect(styleReferenceRequest({ ...ready, styleImage: null })).toBeNull()
    expect(styleReferenceRequest({ ...ready, studioTab: "video" })).toBeNull()
    expect(
      styleReferenceRequest({ ...ready, activeArch: "z-image" })
    ).toBeNull()
  })

  it("asks for the style models only when the catalog says they are missing", () => {
    const flux = { ...ready, activeArch: "flux" }
    expect(missingStyleModels(flux, [reduxRow])).toEqual(reduxRow)
    expect(missingStyleModels(flux, [{ ...reduxRow, ready: true }])).toBeNull()
    // Before the catalog loads the host checks for itself.
    expect(missingStyleModels(flux, null)).toBeNull()
    // Another arch's row is not this one's.
    expect(missingStyleModels(ready, [reduxRow])).toBeNull()
    // Nothing sent, nothing needed.
    expect(missingStyleModels({ ...flux, styleImage: null }, [reduxRow])).toBe(
      null
    )
    expect(styleModelsFor([reduxRow], "fluxRedux")).toBe(reduxRow)
    expect(styleModelsFor([reduxRow], null)).toBeNull()
  })

  it("clamps and formats the strength", () => {
    expect(clampStyleStrength(0)).toBe(STYLE_STRENGTH_MIN)
    expect(clampStyleStrength(9)).toBe(STYLE_STRENGTH_MAX)
    expect(clampStyleStrength(0.63)).toBe(0.65)
    expect(clampStyleStrength(Number.NaN)).toBe(STYLE_STRENGTH_DEFAULT)
    expect(formatStyleStrength(0.6)).toBe("60%")
  })

  it("reads a gallery image's style strength from its stored values", () => {
    expect(styleStrengthOf({})).toBeNull()
    expect(styleStrengthOf({ styleReference: null })).toBeNull()
    expect(styleStrengthOf({ styleReference: "a.png" })).toBeNull()
    expect(styleStrengthOf({ styleReference: { strength: 1 } })).toBeNull()
    expect(
      styleStrengthOf({ styleReference: { path: "a.png", strength: 0.9 } })
    ).toBe(0.9)
    expect(styleStrengthOf({ styleReference: { path: "a.png" } })).toBe(
      STYLE_STRENGTH_DEFAULT
    )
  })
})
