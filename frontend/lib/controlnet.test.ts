import { describe, expect, it } from "vitest"
import { RECIPE_ARCHES, RECIPE_ARCH_PROFILES } from "@/lib/arch"
import {
  CONTROLNET_STRENGTH_DEFAULT,
  CONTROLNET_STRENGTH_MAX,
  CONTROLNET_STRENGTH_MIN,
  CONTROL_TYPES,
  CONTROL_TYPE_INFO,
  canPreprocess,
  clampControlStrength,
  controlNetArchList,
  controlNetCatalogFor,
  controlNetFamily,
  controlNetModelNames,
  controlNetModelsDir,
  controlNetOf,
  controlNetRequest,
  formatControlStrength,
  needsControlNetModel,
  suggestedControlNet,
  type ControlNetInput,
} from "./controlnet"
import { makeControlModel } from "@/test/fixtures"

const ready: ControlNetInput = {
  controlImage: { path: "C:/data/prompt-tools/upload_1.png" },
  controlType: "depth",
  controlModel: "union.safetensors",
  controlStrength: 1.2,
  studioTab: "image",
  activeArch: "sdxl",
}

describe("controlnet", () => {
  it("takes each arch's ControlNet family from the Rust profiles", () => {
    expect(controlNetFamily("sdxl")).toBe("sdxl")
    expect(controlNetFamily("pony")).toBe("sdxl")
    expect(controlNetFamily("illustrious")).toBe("sdxl")
    expect(controlNetFamily("flux")).toBe("flux")
    expect(controlNetFamily("flux2")).toBeNull()
    expect(controlNetFamily("krea2")).toBeNull()
    expect(controlNetFamily("z-image")).toBe("z-image")
    // No Official SD 3.5 Blueprint is left, and its ControlNets left with them.
    expect(controlNetFamily("sd3.5")).toBeNull()
    expect(controlNetModelsDir("sd3.5")).toBeNull()
    expect(controlNetFamily("not-an-arch")).toBeNull()
    expect(controlNetFamily(null)).toBeNull()
    for (const arch of RECIPE_ARCHES) {
      expect(controlNetFamily(arch)).toBe(
        RECIPE_ARCH_PROFILES[arch].controlnet?.family ?? null
      )
    }
    // Families only: Pony and Illustrious are SDXL.
    const list = controlNetArchList()
    expect(list).toContain("SDXL")
    expect(list).toContain("Flux.1")
    expect(list).toContain("Z-Image")
    expect(list).toMatch(/, [^,]+ or [^,]+$/)
    expect(list).not.toContain("Pony")
    expect(list).not.toContain("SD 3.5")
  })

  it("reads each arch's ControlNet files from the folder its method loads", () => {
    expect(controlNetModelsDir("sdxl")).toBe("controlnet")
    expect(controlNetModelsDir("pony")).toBe("controlnet")
    expect(controlNetModelsDir("flux")).toBe("controlnet")
    // Z-Image's Fun ControlNets are model patches.
    expect(controlNetModelsDir("z-image")).toBe("model_patches")
    expect(controlNetModelsDir("flux2")).toBeNull()
    expect(controlNetModelsDir("not-an-arch")).toBeNull()
    expect(controlNetModelsDir(undefined)).toBeNull()
  })

  it("names every control type Rust lists", () => {
    expect(CONTROL_TYPES[0]).toBe("canny")
    for (const type of CONTROL_TYPES) {
      expect(CONTROL_TYPE_INFO[type].label).not.toBe("")
      expect(CONTROL_TYPE_INFO[type].hint).not.toBe("")
    }
  })

  it("offers only model files straight inside the controlnet folder", () => {
    const entry = (relativePath: string) => ({ relativePath, bytes: 1 })
    expect(
      controlNetModelNames([
        entry("controlnet/union.safetensors"),
        entry("controlnet/Canny.PTH"),
        entry("controlnet/sub/deep.safetensors"),
        entry("controlnet/readme.txt"),
        entry("controlnet/union.safetensors.part"),
        entry("loras/style.safetensors"),
        entry("controlnetx/other.safetensors"),
        entry("controlnet/depth.bin"),
      ])
    ).toEqual(["Canny.PTH", "depth.bin", "union.safetensors"])
    expect(controlNetModelNames([])).toEqual([])
    // Another folder when asked: Z-Image's Fun ControlNets in `model_patches`.
    expect(
      controlNetModelNames(
        [
          entry("model_patches/fun.safetensors"),
          entry("controlnet/union.safetensors"),
        ],
        "model_patches"
      )
    ).toEqual(["fun.safetensors"])
  })

  it("clamps the strength to the host's range in slider steps", () => {
    expect(clampControlStrength(0)).toBe(CONTROLNET_STRENGTH_MIN)
    expect(clampControlStrength(9)).toBe(CONTROLNET_STRENGTH_MAX)
    expect(clampControlStrength(0.83)).toBe(0.85)
    expect(clampControlStrength(0.35000000000000003)).toBe(0.35)
    expect(clampControlStrength(Number.NaN)).toBe(CONTROLNET_STRENGTH_DEFAULT)
    expect(formatControlStrength(1.25)).toBe("1.25")
    expect(formatControlStrength(0.8)).toBe("0.8")
  })

  it("sends a control image only with a model, on the Image tab, to an arch that takes one", () => {
    expect(controlNetRequest(ready)).toEqual({
      path: "C:/data/prompt-tools/upload_1.png",
      controlType: "depth",
      model: "union.safetensors",
      strength: 1.2,
    })
    expect(needsControlNetModel(ready)).toBe(false)

    // Defaults for what was never set.
    expect(
      controlNetRequest({
        ...ready,
        controlType: undefined,
        controlStrength: undefined,
      })
    ).toMatchObject({ controlType: "canny", strength: 0.8 })

    for (const off of [
      { controlImage: null },
      { studioTab: "video" as const },
      { activeArch: "flux2" },
      { activeArch: null },
    ]) {
      expect(controlNetRequest({ ...ready, ...off })).toBeNull()
      expect(needsControlNetModel({ ...ready, ...off })).toBe(false)
    }

    // An image but no model: nothing is sent, and Generate must ask for one.
    for (const controlModel of ["", "  ", undefined]) {
      expect(controlNetRequest({ ...ready, controlModel })).toBeNull()
      expect(needsControlNetModel({ ...ready, controlModel })).toBe(true)
    }
  })

  it("asks for a map from a photo only for a type a preprocessor makes", () => {
    expect(CONTROL_TYPES.filter(canPreprocess)).toEqual([
      "depth",
      "pose",
      "lineart",
    ])
    expect(controlNetRequest({ ...ready, controlPreprocess: true })).toEqual({
      path: "C:/data/prompt-tools/upload_1.png",
      controlType: "depth",
      model: "union.safetensors",
      strength: 1.2,
      preprocess: true,
    })
    // Edges are traced and tile reads the picture: nothing to make.
    for (const controlType of ["canny", "tile"] as const) {
      expect(
        controlNetRequest({ ...ready, controlType, controlPreprocess: true })
      ).not.toHaveProperty("preprocess")
    }
    expect(
      controlNetRequest({ ...ready, controlPreprocess: false })
    ).not.toHaveProperty("preprocess")
  })

  it("offers the catalog's ControlNets for the family, an installed reader first", () => {
    const sd15 = makeControlModel({ id: "a", family: "sd15" })
    const union = makeControlModel({
      id: "u",
      family: "sdxl",
      controlTypes: ["canny", "depth"],
    })
    const depth = makeControlModel({
      id: "d",
      family: "sdxl",
      controlTypes: ["depth"],
      ready: true,
    })
    const style = makeControlModel({
      id: "s",
      kind: "styleReference",
      family: null,
      styleReference: "ipAdapterSdxl",
    })
    const catalog = [sd15, union, depth, style]
    expect(controlNetCatalogFor(catalog, "sdxl")).toEqual([union, depth])
    expect(controlNetCatalogFor(catalog, null)).toEqual([])
    expect(suggestedControlNet(catalog, "sdxl", "depth")).toBe(depth)
    expect(suggestedControlNet(catalog, "sdxl", "canny")).toBe(union)
    expect(suggestedControlNet(catalog, "sdxl", "pose")).toBeNull()
    expect(suggestedControlNet(catalog, "flux", "depth")).toBeNull()
  })

  it("reads what a gallery image's control image showed", () => {
    expect(
      controlNetOf({
        controlnet: {
          path: "a.png",
          controlType: "lineart",
          model: "l",
          strength: 0.5,
        },
      })
    ).toEqual({ controlType: "lineart", strength: 0.5 })
    expect(controlNetOf({})).toBeNull()
    expect(controlNetOf({ controlnet: [] })).toBeNull()
  })
})
