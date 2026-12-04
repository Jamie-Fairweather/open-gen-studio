import { describe, expect, it } from "vitest"
import { RECIPE_ARCHES, RECIPE_ARCH_PROFILES } from "@/lib/arch"
import {
  CONTROLNET_STRENGTH_DEFAULT,
  CONTROLNET_STRENGTH_MAX,
  CONTROLNET_STRENGTH_MIN,
  CONTROL_TYPES,
  CONTROL_TYPE_INFO,
  clampControlStrength,
  controlNetArchList,
  controlNetFamily,
  controlNetModelNames,
  controlNetOf,
  controlNetRequest,
  formatControlStrength,
  needsControlNetModel,
  type ControlNetInput,
} from "./controlnet"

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
    expect(controlNetFamily("z-image")).toBeNull()
    expect(controlNetFamily("not-an-arch")).toBeNull()
    expect(controlNetFamily(null)).toBeNull()
    for (const arch of RECIPE_ARCHES) {
      expect(controlNetFamily(arch)).toBe(RECIPE_ARCH_PROFILES[arch].controlnet)
    }
    // Families only: Pony and Illustrious are SDXL.
    const list = controlNetArchList()
    expect(list).toContain("SDXL")
    expect(list).toContain("Flux.1")
    expect(list).toMatch(/, [^,]+ or [^,]+$/)
    expect(list).not.toContain("Pony")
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
