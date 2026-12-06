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
  runsIpAdapter,
  styleModelsFor,
  styleReferenceArchList,
  styleReferenceOf,
  styleReferenceRequest,
  styleReferencesOf,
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
    expect(styleReferenceOf("krea2")).toBe("krea2StyleLora")
    expect(styleReferenceOf("flux2")).toBeNull()
    expect(styleReferenceOf("not-an-arch")).toBeNull()
    expect(styleReferenceOf(null)).toBeNull()
    for (const arch of RECIPE_ARCHES) {
      expect(styleReferencesOf(arch)).toEqual(
        RECIPE_ARCH_PROFILES[arch].styleReferences
      )
      expect(styleReferenceOf(arch)).toBe(
        RECIPE_ARCH_PROFILES[arch].styleReferences[0] ?? null
      )
    }
    // Families only: Pony and Illustrious run SDXL's.
    const list = styleReferenceArchList()
    expect(list).toContain("SDXL")
    expect(list).toContain("Flux.1")
    expect(list).toContain("Krea 2")
    expect(list).not.toContain("Pony")
    expect(list).toMatch(/ or [^,]+$/)
  })

  it("runs the way picked where the arch runs it, else the arch's first", () => {
    expect(styleReferencesOf("flux")).toEqual(["fluxRedux", "fluxUso"])
    expect(styleReferenceOf("flux", "fluxUso")).toBe("fluxUso")
    expect(styleReferenceOf("flux", "fluxRedux")).toBe("fluxRedux")
    expect(styleReferenceOf("flux", null)).toBe("fluxRedux")
    // A pick from another arch (USO, then an SDXL Blueprint) falls back.
    expect(styleReferenceOf("sdxl", "fluxUso")).toBe("ipAdapterSdxl")
    expect(styleReferenceOf("flux2", "fluxUso")).toBeNull()
    expect(runsIpAdapter("ipAdapterSdxl")).toBe(true)
    expect(runsIpAdapter("fluxUso")).toBe(false)
    expect(runsIpAdapter("krea2StyleLora")).toBe(false)
  })

  it("names the way it runs only where the arch offers a choice", () => {
    const flux = { ...ready, activeArch: "flux" }
    expect(styleReferenceRequest(flux)).toEqual({
      path: "C:/gallery/look.png",
      strength: 0.8,
      method: "fluxRedux",
    })
    expect(styleReferenceRequest({ ...flux, styleMethod: "fluxUso" })).toEqual({
      path: "C:/gallery/look.png",
      strength: 0.8,
      method: "fluxUso",
    })
    // A pick the arch doesn't run sends the arch's own, as before there was a choice.
    expect(styleReferenceRequest({ ...ready, styleMethod: "fluxUso" })).toEqual(
      { path: "C:/gallery/look.png", strength: 0.8 }
    )
    expect(styleReferenceRequest({ ...ready, activeArch: "krea2" })).toEqual({
      path: "C:/gallery/look.png",
      strength: 0.8,
    })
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
    expect(styleReferenceRequest({ ...ready, studioTab: "chat" })).toBeNull()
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
    // USO picked: its row, not Redux's.
    const usoRow = makeControlModel({
      ...reduxRow,
      id: "style-flux-uso",
      name: "USO",
      styleReference: "fluxUso",
    })
    const uso = { ...flux, styleMethod: "fluxUso" as const }
    expect(
      missingStyleModels(uso, [{ ...reduxRow, ready: true }, usoRow])
    ).toBe(usoRow)
    expect(
      missingStyleModels(uso, [reduxRow, { ...usoRow, ready: true }])
    ).toBe(null)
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
