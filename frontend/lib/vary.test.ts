import { describe, expect, it } from "vitest"
import type { Blueprint } from "@/lib/host"
import { RECIPE_ARCH_PROFILES } from "@/lib/arch"
import {
  IMG2IMG_DENOISE_DEFAULT,
  IMG2IMG_DENOISE_MAX,
  IMG2IMG_DENOISE_MIN,
  clampVaryStrength,
  editArchList,
  editBlueprints,
  editSupported,
  editsStartImage,
  flowNeeds,
  formatVaryStrength,
  varyMode,
  varyModeOf,
  varyRequest,
  varyStrengthOf,
  type StartImage,
} from "./vary"

describe("Vary strength", () => {
  it("keeps to the host's range in slider steps", () => {
    expect(IMG2IMG_DENOISE_MIN).toBe(0.05)
    expect(IMG2IMG_DENOISE_MAX).toBe(1)
    expect(clampVaryStrength(0.6)).toBe(0.6)
    expect(clampVaryStrength(0.333)).toBe(0.35)
    expect(clampVaryStrength(0.1 + 0.2)).toBe(0.3)
    expect(clampVaryStrength(0)).toBe(IMG2IMG_DENOISE_MIN)
    expect(clampVaryStrength(-3)).toBe(IMG2IMG_DENOISE_MIN)
    expect(clampVaryStrength(7)).toBe(IMG2IMG_DENOISE_MAX)
    expect(clampVaryStrength(Number.NaN)).toBe(IMG2IMG_DENOISE_DEFAULT)
  })

  it("reads as a percentage", () => {
    expect(formatVaryStrength(0.6)).toBe("60%")
    expect(formatVaryStrength(0.05)).toBe("5%")
    expect(formatVaryStrength(1)).toBe("100%")
  })
})

describe("varyRequest", () => {
  const gallery = { path: "C:/gallery/a.png", sourceId: "g1", fitted: true }
  const dropped = { path: "C:/up/upload_1.png", sourceId: null, fitted: true }

  it("sends the start image, its strength and its gallery row", () => {
    expect(
      varyRequest({
        startImage: gallery,
        varyStrength: 0.4,
        studioTab: "image",
      })
    ).toEqual({ path: "C:/gallery/a.png", denoise: 0.4, sourceId: "g1" })
    // A dropped image has no gallery row to link back to.
    expect(
      varyRequest({ startImage: dropped, varyStrength: 2, studioTab: "image" })
    ).toEqual({ path: "C:/up/upload_1.png", denoise: 1 })
    expect(
      varyRequest({ startImage: dropped, studioTab: "image" })?.denoise
    ).toBe(IMG2IMG_DENOISE_DEFAULT)
  })

  it("sends nothing without an image, or off the Image tab", () => {
    expect(varyRequest({ startImage: null, studioTab: "image" })).toBeNull()
    expect(varyRequest({ studioTab: "image" })).toBeNull()
    expect(varyRequest({ startImage: gallery, studioTab: "video" })).toBeNull()
    expect(varyRequest({ startImage: gallery, studioTab: "chat" })).toBeNull()
  })
})

describe("Edit mode", () => {
  const picture = {
    path: "C:/gallery/sky.png",
    sourceId: "g1",
    fitted: true,
    maskPath: "C:/up/upload_mask.png",
    outpaint: { left: 64 },
  }

  it("is offered only on archs whose profile edits", () => {
    expect(editSupported("flux2")).toBe(true)
    for (const arch of [
      "flux",
      "sdxl",
      "qwen-image",
      "dalle",
      null,
      undefined,
    ]) {
      expect(editSupported(arch)).toBe(false)
    }
    expect(editsStartImage({ editMode: true, activeArch: "flux2" })).toBe(true)
    expect(editsStartImage({ editMode: false, activeArch: "flux2" })).toBe(
      false
    )
    expect(editsStartImage({ editMode: true, activeArch: "sdxl" })).toBe(false)
    // A Blueprint that only edits always edits, where its arch can.
    expect(editsStartImage({ activeArch: "flux2", flowType: " edit " })).toBe(
      true
    )
    expect(editsStartImage({ activeArch: "sdxl", flowType: "edit" })).toBe(
      false
    )
  })

  it("lists the installed Image Blueprints that can edit, for Edit's pick", () => {
    const bp = (id: string, arch: string, extra: Partial<Blueprint> = {}) =>
      ({
        id,
        name: `${id} name`,
        category: "image",
        arch,
        modelCount: 2,
        modelsReady: 2,
        ...extra,
      }) as Blueprint
    expect(
      editBlueprints([
        bp("klein", "flux2"),
        bp("sdxl", "sdxl"),
        bp("qwen", "qwen-image"),
        bp("qwen-edit", "qwen-image", { flowType: "edit" }),
        bp("dev", "flux2", { modelsReady: 1 }),
        bp("vid", "flux2", { category: "video" }),
      ])
    ).toEqual([
      { id: "klein", name: "klein name" },
      { id: "qwen-edit", name: "qwen-edit name" },
    ])
    // Named for "install one of these": from the profile table.
    expect(editArchList()).toContain("Flux.2")
    expect(editArchList()).toContain("Ideogram 4.6")
    expect(editArchList()).not.toContain("SDXL")
  })

  it("is offered on every Ideogram 4.6 Blueprint, never on Ideogram 4", () => {
    // Ideogram 4.6 edits with the same model (its graph snaps back what didn't change).
    expect(RECIPE_ARCH_PROFILES["ideogram4.6"].edit).toBe(
      "referenceMultiLatentSnapback"
    )
    for (const flow of ["txt2img", "edit", "", null, undefined]) {
      expect(editSupported("ideogram4.6", flow)).toBe(true)
    }
    expect(editSupported("ideogram4", "txt2img")).toBe(false)
  })

  it("is offered on Qwen Image only for a Blueprint made to edit", () => {
    // Qwen Image 2512 is no edit model; Qwen Image Edit 2511 (flowType edit) is.
    expect(editSupported("qwen-image", "edit")).toBe(true)
    expect(editSupported("qwen-image", " edit ")).toBe(true)
    for (const flow of ["txt2img", "img2img", "", null, undefined]) {
      expect(editSupported("qwen-image", flow)).toBe(false)
    }
    // Flux.2 edits with any of its Blueprints.
    expect(editSupported("flux2", "txt2img")).toBe(true)
    expect(editSupported("flux2", "edit")).toBe(true)
    // Edit mode left on from a Flux.2 Blueprint varies on Qwen Image 2512...
    expect(
      editsStartImage({
        editMode: true,
        activeArch: "qwen-image",
        flowType: "txt2img",
      })
    ).toBe(false)
    // ...and the edit Blueprint always edits.
    expect(
      editsStartImage({
        editMode: false,
        activeArch: "qwen-image",
        flowType: "edit",
      })
    ).toBe(true)
    expect(
      varyRequest({
        startImage: picture,
        varyStrength: 0.4,
        studioTab: "image",
        activeArch: "qwen-image",
        activeDetail: { flowType: "edit" },
      })
    ).toEqual({ path: picture.path, edit: true, sourceId: "g1" })
  })

  it("sends the picture to edit, with no strength, mask or outpaint", () => {
    expect(
      varyRequest({
        startImage: picture,
        varyStrength: 0.4,
        studioTab: "image",
        activeArch: "flux2",
        editMode: true,
      })
    ).toEqual({ path: "C:/gallery/sky.png", edit: true, sourceId: "g1" })
    expect(
      varyRequest({
        startImage: { ...picture, sourceId: null },
        studioTab: "image",
        activeArch: "flux2",
        activeDetail: { flowType: "edit" },
      })
    ).toEqual({ path: "C:/gallery/sky.png", edit: true })
  })

  it("varies the picture where the Blueprint can't edit, or off the Image tab", () => {
    const sent = varyRequest({
      startImage: picture,
      studioTab: "image",
      activeArch: "sdxl",
      editMode: true,
    })
    expect(sent).not.toHaveProperty("edit")
    expect(sent?.maskPath).toBe("C:/up/upload_mask.png")
    expect(
      varyRequest({
        startImage: picture,
        studioTab: "video",
        activeArch: "flux2",
        editMode: true,
      })
    ).toBeNull()
  })

  it("names a gallery image that was an edit, with no strength", () => {
    const values = { img2img: { path: "a.png", edit: true, sourceId: "g1" } }
    expect(varyModeOf(values)).toBe("edit")
    expect(varyStrengthOf(values)).toBeNull()
    expect(varyModeOf({ img2img: { path: "a.png", edit: "yes" } })).toBe("vary")
  })
})

describe("varyStrengthOf", () => {
  it("reads how much a gallery image's Vary changed", () => {
    expect(varyStrengthOf({ img2img: { path: "a.png", denoise: 0.35 } })).toBe(
      0.35
    )
    expect(varyStrengthOf({ img2img: { path: "a.png" } })).toBe(
      IMG2IMG_DENOISE_DEFAULT
    )
  })

  it("is null for an image made from noise or a junk record", () => {
    expect(varyStrengthOf({})).toBeNull()
    expect(varyStrengthOf({ img2img: null })).toBeNull()
    expect(varyStrengthOf({ img2img: "a.png" })).toBeNull()
    expect(varyStrengthOf({ img2img: [] })).toBeNull()
    expect(varyStrengthOf({ img2img: { denoise: 0.5 } })).toBeNull()
  })
})

describe("inpaint and outpaint", () => {
  const masked = {
    path: "C:/gallery/a.png",
    sourceId: "g1",
    fitted: true,
    maskPath: "C:/up/upload_mask.png",
    outpaint: { left: 64, right: 0, feathering: 16 },
  }

  it("sends the mask and outpaint to an arch that can inpaint", () => {
    expect(
      varyRequest({
        startImage: masked,
        varyStrength: 1,
        studioTab: "image",
        activeArch: "sdxl",
      })
    ).toEqual({
      path: "C:/gallery/a.png",
      denoise: 1,
      sourceId: "g1",
      maskPath: "C:/up/upload_mask.png",
      outpaint: {
        left: 64,
        top: 0,
        right: 0,
        bottom: 0,
        feathering: 16,
        edgeFill: "mirror",
      },
    })
    // An outpaint of nothing, or a blank mask, is not sent.
    expect(
      varyRequest({
        startImage: { ...masked, maskPath: " ", outpaint: { left: 0 } },
        studioTab: "image",
        activeArch: "flux2",
      })
    ).toEqual({ path: "C:/gallery/a.png", denoise: 0.6, sourceId: "g1" })
  })

  it("sends the whole-image inpaint area only with a mask", () => {
    // Junk, as a saved session could hold.
    const send = (extra: Record<string, unknown>) =>
      varyRequest({
        startImage: { ...masked, outpaint: null, ...extra } as StartImage,
        studioTab: "image",
        activeArch: "sdxl",
      })
    expect(send({ inpaintArea: "whole" })?.inpaintArea).toBe("whole")
    // Around the mask is the default, so it is left out.
    for (const inpaintArea of ["mask", null, undefined, "junk"]) {
      expect(send({ inpaintArea })).not.toHaveProperty("inpaintArea")
    }
    // No mask, nothing to choose.
    expect(send({ maskPath: null, inpaintArea: "whole" })).not.toHaveProperty(
      "inpaintArea"
    )
  })

  it("varies the whole image where the Blueprint can't inpaint", () => {
    for (const activeArch of [null, "dalle"]) {
      expect(
        varyRequest({ startImage: masked, studioTab: "image", activeArch })
      ).toEqual({ path: "C:/gallery/a.png", denoise: 0.6, sourceId: "g1" })
    }
  })

  it("names what a start image does", () => {
    const plain = { path: "a.png", sourceId: null, fitted: true }
    expect(varyMode(plain)).toBe("vary")
    expect(varyMode({ ...plain, maskPath: "m.png" })).toBe("inpaint")
    expect(varyMode({ ...plain, outpaint: { top: 32 } })).toBe("outpaint")
    expect(varyMode(masked)).toBe("outpaint")
    expect(varyModeOf({ img2img: { path: "a.png", maskPath: "m.png" } })).toBe(
      "inpaint"
    )
    expect(varyModeOf({ img2img: { path: "a.png", outpaint: "wide" } })).toBe(
      "vary"
    )
    expect(varyModeOf({})).toBeNull()
  })

  it("says what an img2img, inpaint or edit Blueprint still needs", () => {
    expect(flowNeeds("edit", null)).toBe("start-image")
    expect(flowNeeds("edit", { path: "a.png", edit: true })).toBeNull()
  })

  it("says what an img2img or inpaint Blueprint still needs", () => {
    const vary = { path: "a.png", denoise: 0.6 }
    const inpaint = { ...vary, maskPath: "m.png" }
    expect(flowNeeds(undefined, null)).toBeNull()
    expect(flowNeeds("txt2img", null)).toBeNull()
    expect(flowNeeds("img2img", null)).toBe("start-image")
    expect(flowNeeds("img2img", vary)).toBeNull()
    expect(flowNeeds("inpaint", null)).toBe("start-image")
    expect(flowNeeds("inpaint", vary)).toBe("mask")
    expect(flowNeeds(" inpaint ", inpaint)).toBeNull()
    expect(
      flowNeeds("inpaint", { ...vary, outpaint: { bottom: 64 } })
    ).toBeNull()
  })
})
