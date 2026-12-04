import { describe, expect, it } from "vitest"
import {
  IMG2IMG_DENOISE_DEFAULT,
  IMG2IMG_DENOISE_MAX,
  IMG2IMG_DENOISE_MIN,
  clampVaryStrength,
  formatVaryStrength,
  varyRequest,
  varyStrengthOf,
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
