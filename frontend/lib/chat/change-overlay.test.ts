import { describe, expect, it } from "vitest"
import {
  CHANGE_FILL_ALPHA,
  CHANGE_LIME,
  paintChangeOverlay,
  traceSize,
} from "./change-overlay"

/** A grey RGBA mask, `width`×`height`, white where `changed(x, y)`. */
function mask(
  width: number,
  height: number,
  changed: (x: number, y: number) => boolean
): Uint8ClampedArray {
  const data = new Uint8ClampedArray(width * height * 4)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const o = (y * width + x) * 4
      const v = changed(x, y) ? 255 : 0
      data.set([v, v, v, 255], o)
    }
  }
  return data
}

/** The overlay pixel at (x, y). */
function at(data: Uint8ClampedArray, width: number, x: number, y: number) {
  const o = (y * width + x) * 4
  return Array.from(data.slice(o, o + 4))
}

describe("change overlay", () => {
  it("outlines the changed area in lime, fills it faintly and clears the rest", () => {
    // A 10×10 picture with a 6×6 changed square from (2, 2) to (7, 7).
    const data = mask(10, 10, (x, y) => x >= 2 && x <= 7 && y >= 2 && y <= 7)
    paintChangeOverlay(data, 10, 10, 1)
    const outline = [...CHANGE_LIME, 255]
    const fill = [...CHANGE_LIME, CHANGE_FILL_ALPHA]
    expect(at(data, 10, 0, 0)).toEqual([0, 0, 0, 0])
    expect(at(data, 10, 1, 5)).toEqual([0, 0, 0, 0])
    expect(at(data, 10, 2, 2)).toEqual(outline)
    expect(at(data, 10, 7, 5)).toEqual(outline)
    expect(at(data, 10, 4, 4)).toEqual(fill)
    expect(at(data, 10, 5, 5)).toEqual(fill)
  })

  it("draws a wider outline when asked", () => {
    const data = mask(10, 10, (x, y) => x >= 2 && x <= 7 && y >= 2 && y <= 7)
    paintChangeOverlay(data, 10, 10, 2)
    expect(at(data, 10, 3, 5)[3]).toBe(255)
    expect(at(data, 10, 4, 4)[3]).toBe(CHANGE_FILL_ALPHA)
  })

  it("doesn't frame the picture's own border", () => {
    // The left half changed: only its inner edge (x = 4) is outlined.
    const data = mask(10, 10, (x) => x < 5)
    paintChangeOverlay(data, 10, 10, 1)
    expect(at(data, 10, 0, 0)[3]).toBe(CHANGE_FILL_ALPHA)
    expect(at(data, 10, 2, 9)[3]).toBe(CHANGE_FILL_ALPHA)
    expect(at(data, 10, 4, 5)[3]).toBe(255)
    expect(at(data, 10, 5, 5)[3]).toBe(0)
  })

  it("traces a big mask at a small size, keeping its shape", () => {
    expect(traceSize(2048, 1024)).toEqual({ width: 512, height: 256 })
    expect(traceSize(1024, 2048)).toEqual({ width: 256, height: 512 })
    expect(traceSize(300, 200)).toEqual({ width: 300, height: 200 })
    expect(traceSize(0, 0)).toEqual({ width: 1, height: 1 })
  })
})
