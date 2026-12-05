import { describe, expect, it } from "vitest"
import { RECIPE_ARCHES } from "@/lib/arch"
import {
  MASK_MAX_EDGE,
  NO_OUTPAINT,
  OUTPAINT_FEATHER_DEFAULT,
  OUTPAINT_FEATHER_MAX,
  OUTPAINT_PAD_MAX,
  addGreyToPaint,
  asOutpaintEdgeFill,
  clampOutpaint,
  greyToPaint,
  hasPaint,
  inpaintSupported,
  invertPaint,
  maskCanvasSize,
  outpaintGrows,
  outpaintedSize,
  paintToGrey,
} from "./inpaint"

describe("outpaint", () => {
  it("keeps every side and the feathering in the host's range", () => {
    expect(OUTPAINT_PAD_MAX).toBe(2048)
    expect(OUTPAINT_FEATHER_MAX).toBe(512)
    expect(clampOutpaint(null)).toEqual(NO_OUTPAINT)
    expect(NO_OUTPAINT.feathering).toBe(OUTPAINT_FEATHER_DEFAULT)
    expect(
      clampOutpaint({
        left: -5,
        top: 12.6,
        right: 99999,
        bottom: Number.NaN,
        feathering: 9999,
      })
    ).toEqual({
      left: 0,
      top: 13,
      right: OUTPAINT_PAD_MAX,
      bottom: 0,
      feathering: OUTPAINT_FEATHER_MAX,
      edgeFill: "mirror",
    })
    expect(clampOutpaint({ feathering: null }).feathering).toBe(
      OUTPAINT_FEATHER_DEFAULT
    )
  })

  it("mirrors the edge unless the outpaint asks for plain", () => {
    expect(NO_OUTPAINT.edgeFill).toBe("mirror")
    expect(clampOutpaint({ left: 64 }).edgeFill).toBe("mirror")
    expect(clampOutpaint({ left: 64, edgeFill: null }).edgeFill).toBe("mirror")
    expect(clampOutpaint({ left: 64, edgeFill: "plain" }).edgeFill).toBe(
      "plain"
    )
    // A saved session may hold anything.
    expect(asOutpaintEdgeFill("smear")).toBe("mirror")
    expect(asOutpaintEdgeFill(undefined)).toBe("mirror")
    expect(asOutpaintEdgeFill("plain")).toBe("plain")
    // The edge fill alone grows nothing.
    expect(outpaintGrows({ edgeFill: "plain" })).toBe(false)
  })

  it("grows only when a side does, by the host's rule", () => {
    expect(outpaintGrows(null)).toBe(false)
    expect(outpaintGrows({ feathering: 100 })).toBe(false)
    expect(outpaintGrows({ left: 0, top: 0, right: 0, bottom: 0 })).toBe(false)
    expect(outpaintGrows({ bottom: 1 })).toBe(true)
    expect(
      outpaintedSize(1024, 768, { left: 128, right: 64, top: 32 })
    ).toEqual({ width: 1216, height: 800 })
    expect(outpaintedSize(512, 512, null)).toEqual({ width: 512, height: 512 })
  })
})

describe("inpaintSupported", () => {
  it("follows the Rust profile table, and an unknown arch can't", () => {
    // Every family has an inpaint path today (recipe::inpaint).
    for (const arch of RECIPE_ARCHES) expect(inpaintSupported(arch)).toBe(true)
    expect(inpaintSupported("dalle")).toBe(false)
    expect(inpaintSupported(null)).toBe(false)
    expect(inpaintSupported("")).toBe(false)
  })
})

describe("mask pixels", () => {
  it("paints on the image's own size, shrunk to fit the longest side", () => {
    expect(maskCanvasSize(1024, 768)).toEqual({ width: 1024, height: 768 })
    expect(maskCanvasSize(4096, 2048)).toEqual({
      width: MASK_MAX_EDGE,
      height: 1024,
    })
    expect(maskCanvasSize(100, 50, 10)).toEqual({ width: 10, height: 5 })
    expect(maskCanvasSize(0, 0)).toEqual({ width: 1, height: 1 })
  })

  it("turns strokes into the grey mask the host reads, and back", () => {
    const color = [244, 63, 94] as const
    // Two pixels: unpainted, and half painted.
    const strokes = new Uint8ClampedArray([0, 0, 0, 0, 244, 63, 94, 128])
    expect(hasPaint(strokes)).toBe(true)
    expect(hasPaint(new Uint8ClampedArray(8))).toBe(false)

    const grey = paintToGrey(strokes)
    expect(Array.from(grey)).toEqual([0, 0, 0, 255, 128, 128, 128, 255])

    const back = new Uint8ClampedArray(grey)
    greyToPaint(back, color)
    expect(Array.from(back)).toEqual([244, 63, 94, 0, 244, 63, 94, 128])

    invertPaint(back, color)
    expect(Array.from(back)).toEqual([244, 63, 94, 255, 244, 63, 94, 127])
  })

  it("adds a selection to the strokes, keeping the more painted of each pixel", () => {
    const color = [244, 63, 94] as const
    // Painted: nothing, fully, half.
    const strokes = new Uint8ClampedArray([
      0, 0, 0, 0, 244, 63, 94, 255, 244, 63, 94, 128,
    ])
    // Selected (grey): fully, not at all, a little.
    const grey = new Uint8ClampedArray([
      255, 255, 255, 255, 0, 0, 0, 255, 40, 40, 40, 255,
    ])
    expect(addGreyToPaint(strokes, grey, color)).toBe(true)
    expect(Array.from(strokes)).toEqual([
      244, 63, 94, 255, 244, 63, 94, 255, 244, 63, 94, 128,
    ])

    // A selection of nothing paints nothing and wipes nothing.
    const kept = new Uint8ClampedArray([244, 63, 94, 200])
    expect(addGreyToPaint(kept, new Uint8ClampedArray(4), color)).toBe(false)
    expect(Array.from(kept)).toEqual([244, 63, 94, 200])
  })
})
