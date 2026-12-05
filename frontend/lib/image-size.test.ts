import { describe, expect, it } from "vitest"
import {
  aspectIdFromSize,
  clampSideLength,
  nearestFittingSideLength,
  roundTo,
  SIDE_LENGTH_DEFAULT,
  SIDE_LENGTH_MAX,
  SIDE_LENGTH_MIN,
  sideLengthFromSize,
  sizeFitsLimits,
  sizeFromAspectAndSide,
  sizeLimitsOf,
  syncSizeControls,
  type SizeLimits,
} from "./image-size"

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
  }

  it("reads the width and height control ranges; missing ones are open", () => {
    expect(
      sizeLimitsOf([
        { id: "width", min: 64, max: 768 },
        { id: "height", max: 1024 },
        { id: "steps", min: 1, max: 50 },
      ])
    ).toEqual({ minWidth: 64, maxWidth: 768, minHeight: null, maxHeight: 1024 })
    expect(sizeLimitsOf([])).toEqual(open)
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
