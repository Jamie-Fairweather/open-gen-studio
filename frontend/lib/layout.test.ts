import { describe, expect, it } from "vitest"
import { RECIPE_ARCHES } from "@/lib/arch"
import {
  LAYOUT_BOXES_MAX,
  LAYOUT_BOX_MIN,
  LAYOUT_LABEL_MAX_CHARS,
  boxFromDrag,
  clampLayoutBox,
  formatLayoutCount,
  growBox,
  labelledLayoutBoxes,
  layoutBoxesOf,
  layoutRequest,
  layoutSupported,
  moveBox,
  parseLayoutBoxes,
  resizeBox,
  type LayoutBox,
} from "./layout"

const box = (partial: Partial<LayoutBox> = {}): LayoutBox => ({
  x: 0.25,
  y: 0.25,
  width: 0.5,
  height: 0.5,
  label: "a red car",
  ...partial,
})

describe("layoutSupported", () => {
  it("is FLUX 3 only, from the Rust profile table", () => {
    const supported = RECIPE_ARCHES.filter((arch) => layoutSupported(arch))
    expect(supported).toEqual(["flux3"])
    expect(layoutSupported(null)).toBe(false)
    expect(layoutSupported("not-an-arch")).toBe(false)
  })
})

describe("clampLayoutBox", () => {
  it("fits a box inside the image at its smallest size or more", () => {
    expect(clampLayoutBox(box({ x: 0.8, width: 0.5 }))).toEqual(
      box({ x: 0.5, width: 0.5 })
    )
    expect(clampLayoutBox(box({ x: -0.2, y: -1 }))).toEqual(box({ x: 0, y: 0 }))
    expect(clampLayoutBox(box({ width: 0.001, height: 3 }))).toEqual(
      box({ y: 0, width: LAYOUT_BOX_MIN, height: 1 })
    )
    // No float dust.
    expect(clampLayoutBox(box({ x: 0.1 + 0.2 })).x).toBe(0.3)
    expect(
      clampLayoutBox(box({ label: "x".repeat(LAYOUT_LABEL_MAX_CHARS + 5) }))
        .label
    ).toHaveLength(LAYOUT_LABEL_MAX_CHARS)
  })

  it("never rounds a box flush with the far edge past it", () => {
    // Rounded on their own, x and width both go up: 0.8766 + 0.1235 > 1,
    // which the host refuses as past the edge.
    for (const side of [0.12345, 0.33335, 0.49995, 0.25005]) {
      const fitted = clampLayoutBox(
        box({ x: 1 - side, width: side, y: 1 - side, height: side })
      )
      expect(fitted.x + fitted.width).toBeLessThanOrEqual(1 + 1e-9)
      expect(fitted.y + fitted.height).toBeLessThanOrEqual(1 + 1e-9)
    }
  })
})

describe("parseLayoutBoxes", () => {
  it("keeps whole boxes, fitted, up to the limit, and drops junk", () => {
    expect(parseLayoutBoxes(null)).toEqual([])
    expect(parseLayoutBoxes("boxes")).toEqual([])
    expect(
      parseLayoutBoxes([
        box(),
        null,
        { x: 0.1, y: 0.1, width: 0.2, label: "no height" },
        { ...box(), x: Number.NaN },
        { ...box(), label: 3 },
        box({ x: 0.9, label: "" }),
      ])
    ).toEqual([box(), box({ x: 0.5, label: "" })])
    const many = Array.from({ length: LAYOUT_BOXES_MAX + 3 }, () => box())
    expect(parseLayoutBoxes(many)).toHaveLength(LAYOUT_BOXES_MAX)
  })

  it("reads a gallery image's stored values.layout", () => {
    expect(layoutBoxesOf({ layout: { boxes: [box()] } })).toEqual([box()])
    expect(layoutBoxesOf({})).toEqual([])
    expect(layoutBoxesOf({ layout: [box()] })).toEqual([])
  })
})

describe("layoutRequest", () => {
  const input = {
    layoutBoxes: [box({ label: " a red car " }), box({ label: "" })],
    studioTab: "image" as const,
    activeArch: "flux3",
  }

  it("sends the labelled boxes, trimmed, on a FLUX 3 image Blueprint", () => {
    expect(layoutRequest(input)).toEqual({ boxes: [box()] })
    expect(labelledLayoutBoxes(input.layoutBoxes)).toHaveLength(1)
  })

  it("sends nothing without a labelled box, off the Image tab or on another arch", () => {
    expect(layoutRequest({ ...input, layoutBoxes: [] })).toBeNull()
    expect(
      layoutRequest({ ...input, layoutBoxes: [box({ label: "  " })] })
    ).toBeNull()
    expect(layoutRequest({ ...input, studioTab: "video" })).toBeNull()
    expect(layoutRequest({ ...input, studioTab: "chat" })).toBeNull()
    expect(layoutRequest({ ...input, activeArch: "sdxl" })).toBeNull()
    expect(layoutRequest({ ...input, activeArch: null })).toBeNull()
  })
})

describe("editing a box", () => {
  it("draws a box from a drag in any direction, inside the image", () => {
    expect(boxFromDrag({ x: 0.6, y: 0.8 }, { x: 0.2, y: 0.4 })).toEqual(
      box({ x: 0.2, y: 0.4, width: 0.4, height: 0.4, label: "" })
    )
    expect(boxFromDrag({ x: 0.5, y: 0.5 }, { x: 1.4, y: 1.2 })).toEqual(
      box({ x: 0.5, y: 0.5, width: 0.5, height: 0.5, label: "" })
    )
    // A thin drag still makes a box at the smallest size.
    expect(boxFromDrag({ x: 0.1, y: 0.1 }, { x: 0.5, y: 0.1 })?.height).toBe(
      LAYOUT_BOX_MIN
    )
    // A click is no box.
    expect(boxFromDrag({ x: 0.5, y: 0.5 }, { x: 0.505, y: 0.5 })).toBeNull()
  })

  it("moves a box, stopping at the edges", () => {
    expect(moveBox(box(), 0.1, -0.1)).toEqual(box({ x: 0.35, y: 0.15 }))
    expect(moveBox(box(), 1, -1)).toEqual(box({ x: 0.5, y: 0 }))
  })

  it("resizes from a corner, keeping the opposite one and the smallest size", () => {
    expect(resizeBox(box(), "se", { x: 0.9, y: 1.5 })).toEqual(
      box({ width: 0.65, height: 0.75 })
    )
    expect(resizeBox(box(), "nw", { x: 0.1, y: 0.05 })).toEqual(
      box({ x: 0.1, y: 0.05, width: 0.65, height: 0.7 })
    )
    // Past the opposite corner: it stops at the smallest box.
    expect(resizeBox(box(), "ne", { x: 0, y: 1 })).toEqual(
      box({ y: 0.73, width: LAYOUT_BOX_MIN, height: LAYOUT_BOX_MIN })
    )
    expect(resizeBox(box(), "sw", { x: 0.3, y: 0.6 })).toEqual(
      box({ x: 0.3, width: 0.45, height: 0.35 })
    )
  })

  it("grows from the top-left corner, inside the image", () => {
    expect(growBox(box(), 0.01, -0.01)).toEqual(
      box({ width: 0.51, height: 0.49 })
    )
    expect(growBox(box(), 1, 1)).toEqual(box({ width: 0.75, height: 0.75 }))
    expect(growBox(box(), -1, 0).width).toBe(LAYOUT_BOX_MIN)
  })
})

describe("formatLayoutCount", () => {
  it("says boxes as people read them", () => {
    expect(formatLayoutCount(1)).toBe("1 box")
    expect(formatLayoutCount(3)).toBe("3 boxes")
  })
})
