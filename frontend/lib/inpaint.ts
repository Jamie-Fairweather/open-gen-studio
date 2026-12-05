import { isRecipeArch, RECIPE_ARCH_PROFILES } from "@/lib/arch"
import {
  OUTPAINT_FEATHER_DEFAULT,
  OUTPAINT_FEATHER_MAX,
  OUTPAINT_PAD_MAX,
  type OutpaintEdgeFill,
  type OutpaintRequest,
} from "@/lib/generated/bindings"

export {
  OUTPAINT_FEATHER_DEFAULT,
  OUTPAINT_FEATHER_MAX,
  OUTPAINT_PAD_MAX,
  type OutpaintEdgeFill,
  type OutpaintRequest,
}

/** The sides an outpaint grows, in the order the editor lists them. */
export const OUTPAINT_SIDES = ["left", "top", "right", "bottom"] as const

/** One side of the canvas an outpaint can grow. */
export type OutpaintSide = (typeof OUTPAINT_SIDES)[number]

/** Steps of the outpaint side sliders, in the start image's pixels. */
export const OUTPAINT_PAD_STEP = 32

/** Steps of the outpaint feathering slider. */
export const OUTPAINT_FEATHER_STEP = 8

/** The edge fills an outpaint offers, in the order the editor lists them. */
export const OUTPAINT_EDGE_FILLS: readonly OutpaintEdgeFill[] = [
  "mirror",
  "plain",
]

/** How the editor names each edge fill. */
export const OUTPAINT_EDGE_FILL_LABEL: Record<OutpaintEdgeFill, string> = {
  mirror: "Mirror",
  plain: "Plain",
}

/**
 * An edge fill the host takes: `plain`, else the default `mirror` (the
 * picture's edge mirrored into the new border).
 */
export function asOutpaintEdgeFill(value: unknown): OutpaintEdgeFill {
  return value === "plain" ? "plain" : "mirror"
}

/**
 * Longest side of the canvas the mask is painted on. A bigger start image gets a
 * smaller mask; the host scales it to the image, so only the edge gets softer.
 */
export const MASK_MAX_EDGE = 2048

/** An outpaint with every field set, in the host's ranges. */
export type Outpaint = {
  [K in keyof OutpaintRequest]-?: NonNullable<OutpaintRequest[K]>
}

/** What the mask editor hands back when the user applies it. */
export type InpaintEdit = {
  /**
   * The newly painted mask as a PNG (grey, white is repainted); null when the
   * user cleared it; undefined when the mask set before was left as it is.
   */
  mask?: Uint8Array | null
  /** How far the canvas grows; null grows nothing. */
  outpaint: Outpaint | null
  /** The start image's pixel size, to match the size's shape to the grown canvas. */
  imageSize: { width: number; height: number } | null
}

/** An outpaint that grows nothing, with the stock feathering and edge fill. */
export const NO_OUTPAINT: Outpaint = {
  left: 0,
  top: 0,
  right: 0,
  bottom: 0,
  feathering: OUTPAINT_FEATHER_DEFAULT,
  edgeFill: "mirror",
}

/** A whole number from 0 to `max`; junk is `fallback`. */
function clampPixels(value: unknown, max: number, fallback: number): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return fallback
  return Math.min(max, Math.max(0, Math.round(value)))
}

/**
 * Every field of an outpaint, in the host's ranges: sides from 0 to
 * `OUTPAINT_PAD_MAX`, feathering from 0 to `OUTPAINT_FEATHER_MAX`. Missing or
 * junk sides are 0, and missing feathering and edge fill are the defaults.
 */
export function clampOutpaint(
  outpaint: Partial<OutpaintRequest> | null | undefined
): Outpaint {
  const o = outpaint ?? {}
  return {
    left: clampPixels(o.left, OUTPAINT_PAD_MAX, 0),
    top: clampPixels(o.top, OUTPAINT_PAD_MAX, 0),
    right: clampPixels(o.right, OUTPAINT_PAD_MAX, 0),
    bottom: clampPixels(o.bottom, OUTPAINT_PAD_MAX, 0),
    feathering: clampPixels(
      o.feathering,
      OUTPAINT_FEATHER_MAX,
      OUTPAINT_FEATHER_DEFAULT
    ),
    edgeFill: asOutpaintEdgeFill(o.edgeFill),
  }
}

/** True when an outpaint adds at least one pixel on some side (the host's rule). */
export function outpaintGrows(
  outpaint: Partial<OutpaintRequest> | null | undefined
): boolean {
  const o = clampOutpaint(outpaint)
  return o.left > 0 || o.top > 0 || o.right > 0 || o.bottom > 0
}

/** A `width` x `height` image's size once `outpaint` has grown it. */
export function outpaintedSize(
  width: number,
  height: number,
  outpaint: Partial<OutpaintRequest> | null | undefined
): { width: number; height: number } {
  const o = clampOutpaint(outpaint)
  return {
    width: width + o.left + o.right,
    height: height + o.top + o.bottom,
  }
}

/**
 * Whether an `arch` Blueprint can repaint part of an image (inpaint and
 * outpaint): from the Rust profile table, the same fact the compiler checks.
 * An unknown arch can't.
 */
export function inpaintSupported(arch: string | null | undefined): boolean {
  return Boolean(
    arch && isRecipeArch(arch) && RECIPE_ARCH_PROFILES[arch].inpaint
  )
}

/**
 * The size of the canvas a mask for a `width` x `height` image is painted on:
 * the image's own size, shrunk to fit `maxEdge` with its shape kept.
 */
export function maskCanvasSize(
  width: number,
  height: number,
  maxEdge = MASK_MAX_EDGE
): { width: number; height: number } {
  const w = Math.max(1, Math.round(width))
  const h = Math.max(1, Math.round(height))
  const scale = Math.min(1, maxEdge / Math.max(w, h))
  return {
    width: Math.max(1, Math.round(w * scale)),
    height: Math.max(1, Math.round(h * scale)),
  }
}

/**
 * The editor paints the mask as coloured, see-through strokes (RGBA): how much a
 * pixel is repainted is its alpha. True when any pixel is painted at all.
 */
export function hasPaint(rgba: Uint8ClampedArray): boolean {
  for (let i = 3; i < rgba.length; i += 4) {
    if (rgba[i] > 0) return true
  }
  return false
}

/** RGB of the editor's strokes. */
export type PaintColor = readonly [number, number, number]

/**
 * Swap what is painted and what is not, in place: every alpha becomes its
 * opposite, in the stroke colour.
 */
export function invertPaint(rgba: Uint8ClampedArray, color: PaintColor): void {
  for (let i = 0; i < rgba.length; i += 4) {
    rgba[i] = color[0]
    rgba[i + 1] = color[1]
    rgba[i + 2] = color[2]
    rgba[i + 3] = 255 - rgba[i + 3]
  }
}

/**
 * The mask the host reads, from the editor's strokes: opaque grey, white where
 * painted (repaint) and black where not (keep), soft edges kept.
 */
export function paintToGrey(
  rgba: Uint8ClampedArray
): Uint8ClampedArray<ArrayBuffer> {
  const out = new Uint8ClampedArray(rgba.length)
  for (let i = 0; i < rgba.length; i += 4) {
    const a = rgba[i + 3]
    out[i] = a
    out[i + 1] = a
    out[i + 2] = a
    out[i + 3] = 255
  }
  return out
}

/**
 * The editor's strokes from a saved mask (grey, white is repainted), in place:
 * its red channel becomes the alpha, in the stroke colour. The inverse of
 * `paintToGrey`.
 */
export function greyToPaint(rgba: Uint8ClampedArray, color: PaintColor): void {
  for (let i = 0; i < rgba.length; i += 4) {
    const a = rgba[i]
    rgba[i] = color[0]
    rgba[i + 1] = color[1]
    rgba[i + 2] = color[2]
    rgba[i + 3] = a
  }
}

/**
 * Add a selection (a saved mask, grey, white is selected) to the editor's strokes,
 * in place: each pixel keeps the more painted of the two, in the stroke colour, so
 * Select by name adds to what is painted and never wipes it. Both must be the same
 * size. Returns whether the selection painted anything.
 */
export function addGreyToPaint(
  paint: Uint8ClampedArray,
  grey: Uint8ClampedArray,
  color: PaintColor
): boolean {
  let added = false
  const end = Math.min(paint.length, grey.length)
  for (let i = 0; i < end; i += 4) {
    const a = grey[i]
    if (a > 0) added = true
    if (a > paint[i + 3]) {
      paint[i] = color[0]
      paint[i + 1] = color[1]
      paint[i + 2] = color[2]
      paint[i + 3] = a
    }
  }
  return added
}
