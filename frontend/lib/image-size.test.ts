import { describe, expect, it } from "vitest"
import { RECIPE_ARCH_DEFAULTS } from "@/lib/generated/bindings"
import {
  aspectIdFromSize,
  clampSideLength,
  maxSideLength,
  nearestFittingSideLength,
  roundTo,
  SIDE_LENGTH_DEFAULT,
  SIDE_LENGTH_MAX,
  SIDE_LENGTH_MIN,
  sideLengthFromSize,
  sideLengthPresets,
  sideLengthStep,
  sizeFitsLimits,
  sizeFromAspectAndSide,
  sizeLimitsOf,
  syncSizeControls,
  type SizeCaps,
  type SizeLimits,
} from "./image-size"

/** RealVisXL, Animagine and Pony: about a megapixel on 64 px buckets. */
const SDXL: SizeCaps = RECIPE_ARCH_DEFAULTS.sdxl.sizeCaps
/** Krea 2 RAW: no side past 1024. */
const KREA2_RAW: SizeCaps = RECIPE_ARCH_DEFAULTS.krea2.sizeCaps
/** Qwen Image 2512: 1.8 MP on 16 px, native 1328. */
const QWEN: SizeCaps = RECIPE_ARCH_DEFAULTS["qwen-image"].sizeCaps
/** FLUX.1 Dev: 2.0 MP on 16 px. */
const FLUX: SizeCaps = RECIPE_ARCH_DEFAULTS.flux.sizeCaps

describe("a Blueprint's size caps", () => {
  it("put the slider's top at the side whose square is the largest picture", () => {
    expect(maxSideLength(SDXL)).toBe(1024)
    expect(maxSideLength(QWEN)).toBe(1328)
    expect(maxSideLength({ maxMegapixels: 2.0, maxSide: 2048, step: 16 })).toBe(
      1408
    )
    expect(maxSideLength(FLUX)).toBe(1408)
    expect(maxSideLength(KREA2_RAW)).toBe(1024)
    // FLUX 3 Image Klein's native 4K, and no caps at all: the old 4096.
    expect(maxSideLength(RECIPE_ARCH_DEFAULTS.flux3.sizeCaps)).toBe(4096)
    expect(maxSideLength(null)).toBe(SIDE_LENGTH_MAX)
  })

  it("move the slider in the Blueprint's grid and hide quick picks above its top", () => {
    expect(sideLengthStep(SDXL)).toBe(64)
    expect(sideLengthStep(QWEN)).toBe(16)
    expect(sideLengthStep(null)).toBe(64)
    expect(sideLengthPresets(SDXL)).toEqual([512, 768, 1024])
    expect(sideLengthPresets(QWEN)).toEqual([512, 768, 1024])
    expect(sideLengthPresets(null)).toEqual([512, 768, 1024, 1536, 2048])
    // Qwen's native 1328 is on its slider; SDXL's top is 1024.
    expect(clampSideLength(1328, QWEN)).toBe(1328)
    expect(clampSideLength(4096, SDXL)).toBe(1024)
  })

  it("keep sizes on the Blueprint's grid and inside its longest side", () => {
    // SDXL's own 16:9 bucket, not 1360 x 768.
    expect(sizeFromAspectAndSide("16:9", 1024, SDXL)).toEqual({
      width: 1344,
      height: 768,
    })
    expect(sizeFromAspectAndSide("16:9", 1024)).toEqual({
      width: 1360,
      height: 768,
    })
    // Krea 2 RAW: 16:9 never goes past 1024 wide.
    for (const side of [512, 768, 1024]) {
      const { width, height } = sizeFromAspectAndSide("16:9", side, KREA2_RAW)
      expect(width).toBeLessThanOrEqual(1024)
      expect(width / height).toBeCloseTo(16 / 9, 1)
    }
    expect(sizeFromAspectAndSide("16:9", 1024, KREA2_RAW)).toEqual({
      width: 1024,
      height: 576,
    })
    // Rounding never tips a size past the Blueprint's megapixels.
    for (const aspect of ["4:3", "3:2", "21:9", "3:4", "9:16"]) {
      const { width, height } = sizeFromAspectAndSide(aspect, 1024, SDXL)
      expect(width * height).toBeLessThanOrEqual(1_050_000)
      expect([width % 64, height % 64]).toEqual([0, 0])
    }
  })
})

describe("roundTo", () => {
  it("rounds to multiples and handles non-positive multiple", () => {
    expect(roundTo(70, 64)).toBe(64)
    expect(roundTo(10.4, 0)).toBe(10)
    expect(roundTo(10.6, -1)).toBe(11)
  })
})

describe("clampSideLength", () => {
  it("clamps and snaps to step", () => {
    expect(clampSideLength(0)).toBe(SIDE_LENGTH_MIN)
    expect(clampSideLength(99999)).toBe(SIDE_LENGTH_MAX)
    expect(clampSideLength(1000)).toBe(1024)
  })
})

describe("sizeFromAspectAndSide", () => {
  it("computes size and falls back for unknown aspect", () => {
    expect(sizeFromAspectAndSide("1:1", 1024)).toEqual({
      width: 1024,
      height: 1024,
    })
    const fallback = sizeFromAspectAndSide("nope", 1024)
    expect(fallback.width).toBe(1024)
    expect(fallback.height).toBe(1024)
  })
})

describe("aspectIdFromSize / sideLengthFromSize / syncSizeControls", () => {
  it("maps size to closest aspect and side, with defaults for invalid", () => {
    expect(aspectIdFromSize(1920, 1080)).toBe("16:9")
    expect(aspectIdFromSize(0, 10)).toBe("1:1")
    expect(sideLengthFromSize(1024, 1024)).toBe(1024)
    expect(sideLengthFromSize(-1, 10)).toBe(SIDE_LENGTH_DEFAULT)
    expect(syncSizeControls(1920, 1080)).toEqual({
      aspectId: "16:9",
      sideLength: sideLengthFromSize(1920, 1080),
    })
  })
})

describe("size limits", () => {
  const open: SizeLimits = {
    minWidth: null,
    maxWidth: null,
    minHeight: null,
    maxHeight: null,
    maxPixels: null,
  }

  it("reads the width and height control ranges; missing ones are open", () => {
    expect(
      sizeLimitsOf([
        { id: "width", min: 64, max: 768 },
        { id: "height", max: 1024 },
        { id: "steps", min: 1, max: 50 },
      ])
    ).toEqual({
      minWidth: 64,
      maxWidth: 768,
      minHeight: null,
      maxHeight: 1024,
      maxPixels: null,
    })
    expect(sizeLimitsOf([])).toEqual(open)
  })

  it("lowers the control ranges to the Blueprint's caps", () => {
    const controls = [
      { id: "width", min: 64, max: 16384 },
      { id: "height", min: 64, max: 16384 },
    ]
    expect(sizeLimitsOf(controls, SDXL)).toEqual({
      minWidth: 64,
      maxWidth: 1536,
      minHeight: 64,
      maxHeight: 1536,
      maxPixels: 1_050_000,
    })
    // A smaller control max wins over the caps.
    expect(sizeLimitsOf([{ id: "width", max: 768 }], SDXL).maxWidth).toBe(768)
  })

  it("refuses a size over maxPixels", () => {
    const limits = sizeLimitsOf([], SDXL)
    expect(sizeFitsLimits({ width: 1024, height: 1024 }, limits)).toBe(true)
    expect(sizeFitsLimits({ width: 1344, height: 768 }, limits)).toBe(true)
    expect(sizeFitsLimits({ width: 1152, height: 1152 }, limits)).toBe(false)
    expect(sizeFitsLimits({ width: 2048, height: 2048 }, limits)).toBe(false)
  })

  it("finds the largest side that fits a small Blueprint", () => {
    const limits = sizeLimitsOf([], SDXL)
    expect(nearestFittingSideLength("1:1", 2048, limits, SDXL)).toBe(1024)
    expect(nearestFittingSideLength("16:9", 2048, limits, SDXL)).toBe(1024)
    const krea = sizeLimitsOf([], KREA2_RAW)
    expect(nearestFittingSideLength("16:9", 1536, krea, KREA2_RAW)).toBe(1024)
  })

  it("checks a size against each bound", () => {
    const sd15 = { ...open, maxWidth: 768, maxHeight: 768 }
    expect(sizeFitsLimits({ width: 768, height: 768 }, sd15)).toBe(true)
    expect(sizeFitsLimits({ width: 1024, height: 576 }, sd15)).toBe(false)
    expect(sizeFitsLimits({ width: 99999, height: 1 }, open)).toBe(true)
    expect(
      sizeFitsLimits({ width: 256, height: 256 }, { ...open, minHeight: 512 })
    ).toBe(false)
  })

  it("finds the nearest slider step that fits at the same aspect", () => {
    const sd15 = { ...open, maxWidth: 768, maxHeight: 768 }
    expect(nearestFittingSideLength("1:1", 1024, sd15)).toBe(768)
    // 16:9 at 576 is 768x432; 640 would be 848 wide.
    expect(nearestFittingSideLength("16:9", 1024, sd15)).toBe(576)
    expect(
      nearestFittingSideLength("1:1", 256, { ...open, minWidth: 512 })
    ).toBe(512)
    // Nothing on the slider is that small.
    expect(
      nearestFittingSideLength("1:1", 1024, { ...open, maxWidth: 128 })
    ).toBe(null)
  })
})
