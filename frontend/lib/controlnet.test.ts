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
  controlModelFor,
  controlNetArchList,
  controlNetCatalogFor,
  controlNetChoices,
  controlNetFamily,
  controlNetModelNames,
  controlNetModelsDir,
  controlNetOf,
  controlNetRequest,
  defaultControlNetModel,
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
      // Chat makes its pictures from the conversation, never the Image form.
      { studioTab: "chat" as const },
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

  describe("picking the ControlNet model", () => {
    const sd15Canny = makeControlModel({
      id: "sd15-canny",
      family: "sd15",
      controlTypes: ["canny"],
      filename: "sd15_canny.safetensors",
    })
    const sd15Depth = makeControlModel({
      id: "sd15-depth",
      family: "sd15",
      controlTypes: ["depth"],
      filename: "sd15_depth.safetensors",
    })
    const sdxlUnion = makeControlModel({
      id: "sdxl-union-promax",
      family: "sdxl",
      controlTypes: ["canny", "depth", "pose"],
      filename: "xinsir-union-promax.safetensors",
    })
    const fluxCanny = makeControlModel({
      id: "flux-canny",
      family: "flux",
      controlTypes: ["canny"],
      filename: "flux-canny.safetensors",
    })
    const style = makeControlModel({
      id: "style",
      kind: "styleReference",
      family: null,
      filename: null,
      styleReference: "ipAdapterSdxl",
    })
    const catalog = [sd15Canny, sd15Depth, sdxlUnion, fluxCanny, style]
    // A retired SD 3.5 file and the user's own: the catalog knows neither.
    const everything = [
      "flux-canny.safetensors",
      "my-sdxl-tile.safetensors",
      "sd15_canny.safetensors",
      "sd15_depth.safetensors",
      "sd3.5_large_controlnet_canny.safetensors",
      "xinsir-union-promax.safetensors",
    ]

    it("defaults to the family's installed catalog ControlNet for the type", () => {
      expect(defaultControlNetModel(everything, catalog, "sdxl", "canny")).toBe(
        "xinsir-union-promax.safetensors"
      )
      expect(defaultControlNetModel(everything, catalog, "sd15", "canny")).toBe(
        "sd15_canny.safetensors"
      )
      expect(defaultControlNetModel(everything, catalog, "sd15", "depth")).toBe(
        "sd15_depth.safetensors"
      )
      expect(defaultControlNetModel(everything, catalog, "flux", "canny")).toBe(
        "flux-canny.safetensors"
      )
      // Nothing for the family reads the type.
      expect(defaultControlNetModel(everything, catalog, "flux", "pose")).toBe(
        ""
      )
      expect(defaultControlNetModel(everything, catalog, null, "canny")).toBe(
        ""
      )
    })

    it("picks nothing with nothing installed, or before the lists land", () => {
      expect(defaultControlNetModel([], catalog, "sdxl", "canny")).toBe("")
      expect(defaultControlNetModel(null, catalog, "sdxl", "canny")).toBe("")
      expect(defaultControlNetModel(everything, null, "sdxl", "canny")).toBe("")
    })

    it("never picks another family's file, nor the user's own", () => {
      // `sd3.5_*` and `sd15_*` sort before `xinsir-*`: neither is SDXL's.
      const notSdxl = [
        "my-sdxl-tile.safetensors",
        "sd15_canny.safetensors",
        "sd3.5_large_controlnet_canny.safetensors",
      ]
      expect(defaultControlNetModel(notSdxl, catalog, "sdxl", "canny")).toBe("")
      expect(
        controlModelFor({
          picked: "",
          pickedFamily: null,
          installed: notSdxl,
          catalog,
          family: "sdxl",
          controlType: "canny",
        })
      ).toBe("")
    })

    it("offers the family's catalog files and the user's own, marked", () => {
      expect(controlNetChoices(everything, catalog, "sdxl")).toEqual([
        { name: "my-sdxl-tile.safetensors", yours: true },
        { name: "sd3.5_large_controlnet_canny.safetensors", yours: true },
        { name: "xinsir-union-promax.safetensors", yours: false },
      ])
      // Before the catalog lands nothing can be told apart.
      expect(controlNetChoices(["a.safetensors"], null, "sdxl")).toEqual([
        { name: "a.safetensors", yours: false },
      ])
    })

    it("keeps a hand pick only while it fits the Blueprint's family", () => {
      const sdxl = {
        installed: everything,
        catalog,
        family: "sdxl" as const,
        controlType: "canny" as const,
      }
      // The user's own file, picked on an SDXL Blueprint.
      const mine = {
        ...sdxl,
        picked: "my-sdxl-tile.safetensors",
        pickedFamily: "sdxl" as const,
      }
      expect(controlModelFor(mine)).toBe("my-sdxl-tile.safetensors")
      // On an SD 1.5 Blueprint it is let go: that family's default instead.
      expect(controlModelFor({ ...mine, family: "sd15" })).toBe(
        "sd15_canny.safetensors"
      )
      // On Flux, with nothing that reads the type: nothing, not an error.
      expect(
        controlModelFor({ ...mine, family: "flux", controlType: "pose" })
      ).toBe("")
      // A catalog file goes by the family the catalog says it is for.
      const sd15File = {
        ...sdxl,
        picked: "sd15_canny.safetensors",
        pickedFamily: "sdxl" as const,
      }
      expect(controlModelFor(sd15File)).toBe("xinsir-union-promax.safetensors")
      expect(controlModelFor({ ...sd15File, family: "sd15" })).toBe(
        "sd15_canny.safetensors"
      )
      // A hand pick of the family's file stays, whatever the type.
      expect(
        controlModelFor({
          ...sdxl,
          picked: "xinsir-union-promax.safetensors",
          pickedFamily: "sdxl",
          controlType: "lineart",
        })
      ).toBe("xinsir-union-promax.safetensors")
      // A pick no longer installed falls back to the default.
      expect(
        controlModelFor({
          ...mine,
          installed: ["xinsir-union-promax.safetensors"],
        })
      ).toBe("xinsir-union-promax.safetensors")
      // While the folder isn't listed a fitting hand pick stands.
      expect(controlModelFor({ ...mine, installed: null })).toBe(
        "my-sdxl-tile.safetensors"
      )
      // No family, no ControlNet.
      expect(controlModelFor({ ...mine, family: null })).toBe("")
    })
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
