import { isRecipeArch, RECIPE_ARCH_PROFILES } from "@/lib/arch"
import {
  LAYOUT_BOXES_MAX,
  LAYOUT_BOX_MIN,
  LAYOUT_LABEL_MAX_CHARS,
  type LayoutBox as HostLayoutBox,
  type LayoutRequest,
} from "@/lib/generated/bindings"
import type { StudioTab } from "@/lib/host"

export { LAYOUT_BOXES_MAX, LAYOUT_BOX_MIN, LAYOUT_LABEL_MAX_CHARS }

/**
 * One layout box as the Studio holds it: the host's `LayoutBox` (shares of the
 * image's width and height, and a label) with every number set. Specta types a
 * Rust `f64` as `number | null` (a NaN goes out as null); the Studio never
 * holds one.
 */
export type LayoutBox = {
  [K in keyof HostLayoutBox]-?: NonNullable<HostLayoutBox[K]>
}

/** A point on the image, as shares of its width and height (0 to 1). */
export type LayoutPoint = { x: number; y: number }

/** A corner of a box that the editor drags to resize it. */
export type LayoutCorner = "nw" | "ne" | "sw" | "se"

/** How far one arrow-key press moves or resizes a box, as a share of the image. */
export const LAYOUT_NUDGE = 0.01

/**
 * Whether an `arch` Blueprint places things where the user draws boxes. From
 * the Rust profile table, the fact the compiler checks (FLUX 3 for now).
 */
export function layoutSupported(arch: string | null | undefined): boolean {
  if (!arch || !isRecipeArch(arch)) return false
  return RECIPE_ARCH_PROFILES[arch].layout !== null
}

/** `n` kept between `lo` and `hi`. */
function clamp(n: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, n))
}

/** No float dust (0.30000000000000004) in what is sent and stored. */
function tidy(n: number): number {
  return Math.round(n * 10000) / 10000
}

/**
 * `box` made one the host takes: at least `LAYOUT_BOX_MIN` a side, inside the
 * image, and a label no longer than `LAYOUT_LABEL_MAX_CHARS` (it is kept as
 * typed otherwise, blank or not: Generate leaves out a box with no label).
 */
export function clampLayoutBox(box: LayoutBox): LayoutBox {
  // The sides are tidied first and the edges kept inside them, so rounding
  // both up (x 0.12345, width 0.87655) can't push a box past the image.
  const width = tidy(clamp(box.width, LAYOUT_BOX_MIN, 1))
  const height = tidy(clamp(box.height, LAYOUT_BOX_MIN, 1))
  return {
    x: tidy(clamp(box.x, 0, 1 - width)),
    y: tidy(clamp(box.y, 0, 1 - height)),
    width,
    height,
    label: box.label.slice(0, LAYOUT_LABEL_MAX_CHARS),
  }
}

/**
 * Boxes from a saved session or a gallery image's stored values: each one with
 * four numbers and a text label, fitted into the image, at most
 * `LAYOUT_BOXES_MAX`. Anything else (junk, an older format) is left out.
 */
export function parseLayoutBoxes(raw: unknown): LayoutBox[] {
  if (!Array.isArray(raw)) return []
  const out: LayoutBox[] = []
  for (const item of raw) {
    if (out.length >= LAYOUT_BOXES_MAX) break
    if (!item || typeof item !== "object") continue
    const { x, y, width, height, label } = item as Record<string, unknown>
    const numbers = [x, y, width, height]
    if (!numbers.every((n) => typeof n === "number" && Number.isFinite(n))) {
      continue
    }
    if (typeof label !== "string") continue
    out.push(
      clampLayoutBox({
        x: x as number,
        y: y as number,
        width: width as number,
        height: height as number,
        label,
      })
    )
  }
  return out
}

/** The boxes a gallery image was made with, from its stored `values.layout`. */
export function layoutBoxesOf(values: Record<string, unknown>): LayoutBox[] {
  const layout = values.layout
  if (!layout || typeof layout !== "object" || Array.isArray(layout)) return []
  return parseLayoutBoxes((layout as { boxes?: unknown }).boxes)
}

/** The boxes that say what goes in them: Generate sends only these. */
export function labelledLayoutBoxes(boxes: readonly LayoutBox[]): LayoutBox[] {
  return boxes.filter((b) => b.label.trim() !== "")
}

/** The Studio's layout state, as a Generate reads it. */
export type LayoutInput = {
  layoutBoxes?: readonly LayoutBox[]
  studioTab: StudioTab
  activeArch: string | null
}

/**
 * The `values.layout` a Generate sends, or null when it has none: no labelled
 * box, a tab other than Image, or a Blueprint whose arch takes no layout.
 * Labels go trimmed; a box with none is left out.
 */
export function layoutRequest(input: LayoutInput): LayoutRequest | null {
  if (input.studioTab !== "image" || !layoutSupported(input.activeArch)) {
    return null
  }
  const boxes = labelledLayoutBoxes(input.layoutBoxes ?? [])
    .slice(0, LAYOUT_BOXES_MAX)
    .map((b) => ({ ...clampLayoutBox(b), label: b.label.trim() }))
  return boxes.length > 0 ? { boxes } : null
}

/**
 * The box a drag from `from` to `to` draws, fitted into the image; null when
 * the drag is too short to mean a box (a click).
 */
export function boxFromDrag(
  from: LayoutPoint,
  to: LayoutPoint,
  label = ""
): LayoutBox | null {
  const x0 = clamp(Math.min(from.x, to.x), 0, 1)
  const y0 = clamp(Math.min(from.y, to.y), 0, 1)
  const x1 = clamp(Math.max(from.x, to.x), 0, 1)
  const y1 = clamp(Math.max(from.y, to.y), 0, 1)
  // Smaller than half the smallest box either way: a click, not a drag.
  if (x1 - x0 < LAYOUT_BOX_MIN / 2 && y1 - y0 < LAYOUT_BOX_MIN / 2) return null
  return clampLayoutBox({
    x: x0,
    y: y0,
    width: x1 - x0,
    height: y1 - y0,
    label,
  })
}

/** `box` moved by `dx`, `dy` (shares of the image), stopping at the edges. */
export function moveBox(box: LayoutBox, dx: number, dy: number): LayoutBox {
  return clampLayoutBox({ ...box, x: box.x + dx, y: box.y + dy })
}

/**
 * `box` with its `corner` dragged to `to`: the opposite corner stays put, and
 * the box keeps at least `LAYOUT_BOX_MIN` a side, inside the image.
 */
export function resizeBox(
  box: LayoutBox,
  corner: LayoutCorner,
  to: LayoutPoint
): LayoutBox {
  const right = box.x + box.width
  const bottom = box.y + box.height
  const px = clamp(to.x, 0, 1)
  const py = clamp(to.y, 0, 1)
  const west = corner === "nw" || corner === "sw"
  const north = corner === "nw" || corner === "ne"
  const x0 = west ? Math.min(px, right - LAYOUT_BOX_MIN) : box.x
  const x1 = west ? right : Math.max(px, box.x + LAYOUT_BOX_MIN)
  const y0 = north ? Math.min(py, bottom - LAYOUT_BOX_MIN) : box.y
  const y1 = north ? bottom : Math.max(py, box.y + LAYOUT_BOX_MIN)
  return clampLayoutBox({
    ...box,
    x: x0,
    y: y0,
    width: x1 - x0,
    height: y1 - y0,
  })
}

/**
 * `box` grown (or shrunk, for negative values) by `dw`, `dh` from its top-left
 * corner: what Shift+arrow keys do in the editor.
 */
export function growBox(box: LayoutBox, dw: number, dh: number): LayoutBox {
  return clampLayoutBox({
    ...box,
    width: Math.min(box.width + dw, 1 - box.x),
    height: Math.min(box.height + dh, 1 - box.y),
  })
}

/** A box count as people read it: `1 box`, `3 boxes`. */
export function formatLayoutCount(count: number): string {
  return count === 1 ? "1 box" : `${count} boxes`
}
