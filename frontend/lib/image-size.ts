/** Aspect ratio + side-length → pixel size (area-preserving). */

import type { SizeCaps } from "@/lib/generated/bindings"

export type { SizeCaps }

/** Preset aspect for the size slider; `id` is the ratio string, `w`/`h` are the integer parts used to preserve area. */
export type AspectRatio = {
  id: string
  /** Short id shown in the toolbar, e.g. "16:9". */
  label: string
  /** Longer name for the select, e.g. "16:9 (Standard Widescreen)". */
  name: string
  w: number
  h: number
}

export const ASPECT_RATIOS: AspectRatio[] = [
  { id: "1:1", label: "1:1", name: "1:1 (Square)", w: 1, h: 1 },
  { id: "4:3", label: "4:3", name: "4:3 (Old PC)", w: 4, h: 3 },
  { id: "3:2", label: "3:2", name: "3:2 (Semi-wide)", w: 3, h: 2 },
  { id: "8:5", label: "8:5", name: "8:5", w: 8, h: 5 },
  {
    id: "16:9",
    label: "16:9",
    name: "16:9 (Standard Widescreen)",
    w: 16,
    h: 9,
  },
  {
    id: "21:9",
    label: "21:9",
    name: "21:9 (Ultra-Widescreen)",
    w: 21,
    h: 9,
  },
  { id: "3:4", label: "3:4", name: "3:4", w: 3, h: 4 },
  { id: "2:3", label: "2:3", name: "2:3 (Semi-tall)", w: 2, h: 3 },
  { id: "5:8", label: "5:8", name: "5:8", w: 5, h: 8 },
  { id: "9:16", label: "9:16", name: "9:16 (Tall)", w: 9, h: 16 },
  { id: "9:21", label: "9:21", name: "9:21 (Ultra-Tall)", w: 9, h: 21 },
]

export const SIDE_LENGTH_MIN = 256
/** The slider's top when no Blueprint caps are known, and the outer ceiling for any. */
export const SIDE_LENGTH_MAX = 4096
/** The slider's step when no Blueprint caps are known. */
export const SIDE_LENGTH_STEP = 64
export const SIDE_LENGTH_DEFAULT = 1024

/** Quick picks shown above the fine slider. */
export const SIDE_LENGTH_PRESETS = [512, 768, 1024, 1536, 2048] as const

/** The grid width and height snap to when no Blueprint caps are known. */
const DIMENSION_STEP = 16

/**
 * A Blueprint's size caps (`BlueprintDetail.sizeCaps`, #468), or none while no
 * Blueprint is loaded: then the slider keeps its old 256–4096 range in 64 px
 * steps and sizes snap to 16 px.
 */
export type MaybeSizeCaps = SizeCaps | null | undefined

/** Snap n to the nearest multiple (or Math.round if multiple ≤ 0). */
export function roundTo(n: number, multiple: number): number {
  if (multiple <= 0) return Math.round(n)
  return Math.max(multiple, Math.round(n / multiple) * multiple)
}

/** The largest width × height `caps` allow, in pixels; null when open. */
export function maxPixelsOf(caps: MaybeSizeCaps): number | null {
  const mp = caps?.maxMegapixels
  return mp != null && mp > 0 ? Math.round(mp * 1e6) : null
}

/** The grid sizes snap to: the Blueprint's step, else 16 px. */
function dimensionStep(caps: MaybeSizeCaps): number {
  return caps && caps.step > 0 ? caps.step : DIMENSION_STEP
}

/** The size slider's step: the Blueprint's grid, else 64 px. */
export function sideLengthStep(caps: MaybeSizeCaps): number {
  return caps && caps.step > 0 ? caps.step : SIDE_LENGTH_STEP
}

/**
 * The size slider's top for a Blueprint: the side whose square is its largest
 * picture (√maxMegapixels), rounded down to its step and never past its
 * longest side or `SIDE_LENGTH_MAX`. 1.05 MP on a 64 px grid is 1024, 1.8 MP
 * on 16 px is 1328 (Qwen Image's native size).
 */
export function maxSideLength(caps: MaybeSizeCaps): number {
  const step = sideLengthStep(caps)
  const pixels = maxPixelsOf(caps)
  let side = SIDE_LENGTH_MAX
  if (pixels != null) side = Math.min(side, Math.sqrt(pixels))
  if (caps && caps.maxSide > 0) side = Math.min(side, caps.maxSide)
  return Math.max(SIDE_LENGTH_MIN, Math.floor(side / step) * step)
}

/** The quick picks a Blueprint's slider shows: those up to its top. */
export function sideLengthPresets(caps: MaybeSizeCaps): number[] {
  const max = maxSideLength(caps)
  return SIDE_LENGTH_PRESETS.filter((preset) => preset <= max)
}

/** Clamp side length to the slider's range for `caps` and snap to its step. */
export function clampSideLength(side: number, caps?: MaybeSizeCaps): number {
  const max = maxSideLength(caps)
  const clamped = Math.min(max, Math.max(SIDE_LENGTH_MIN, side))
  return Math.min(max, roundTo(clamped, sideLengthStep(caps)))
}

/**
 * Keep ~side² pixels for the given aspect, each dimension on the Blueprint's
 * grid (16 px without caps). With caps, a wide or tall shape whose long side
 * would pass `maxSide`, or whose rounding would pass `maxMegapixels`, shrinks
 * a step at a time, keeping its shape: SDXL's 16:9 at 1024 is its 1344 × 768
 * bucket, and Krea 2 RAW's 16:9 is never more than 1024 wide.
 */
export function sizeFromAspectAndSide(
  aspectId: string,
  sideLength: number,
  caps?: MaybeSizeCaps
): { width: number; height: number } {
  const aspect =
    ASPECT_RATIOS.find((a) => a.id === aspectId) ?? ASPECT_RATIOS[0]
  const step = dimensionStep(caps)
  const side = clampSideLength(sideLength, caps)
  const area = side * side
  const widthFor = (h: number) => roundTo(h * (aspect.w / aspect.h), step)
  let height = roundTo(Math.sqrt(area * (aspect.h / aspect.w)), step)
  let width = widthFor(height)
  if (caps) {
    const maxPixels = maxPixelsOf(caps)
    const maxSide = caps.maxSide > 0 ? caps.maxSide : Infinity
    const over = () =>
      Math.max(width, height) > maxSide ||
      (maxPixels != null && width * height > maxPixels)
    while (over() && height > step && width > step) {
      height -= step
      width = widthFor(height)
    }
  }
  return { width, height }
}

/** Closest known aspect for a width×height pair. */
export function aspectIdFromSize(width: number, height: number): string {
  if (!(width > 0) || !(height > 0)) return ASPECT_RATIOS[0].id
  const target = width / height
  let best = ASPECT_RATIOS[0]
  let bestErr = Infinity
  for (const a of ASPECT_RATIOS) {
    const err = Math.abs(a.w / a.h - target)
    if (err < bestErr) {
      bestErr = err
      best = a
    }
  }
  return best.id
}

/** Side length whose area matches width×height (snapped to slider steps). */
export function sideLengthFromSize(
  width: number,
  height: number,
  caps?: MaybeSizeCaps
): number {
  if (!(width > 0) || !(height > 0)) return SIDE_LENGTH_DEFAULT
  return clampSideLength(Math.sqrt(width * height), caps)
}

/** Derive aspect + side slider from a width×height pair (gallery reuse). */
export function syncSizeControls(
  width: number,
  height: number,
  caps?: MaybeSizeCaps
): { aspectId: string; sideLength: number } {
  return {
    aspectId: aspectIdFromSize(width, height),
    sideLength: sideLengthFromSize(width, height, caps),
  }
}

/**
 * The smallest and largest width and height a Blueprint makes, from Rust's
 * control ranges and its size caps; null is an open bound.
 */
export type SizeLimits = {
  minWidth: number | null
  maxWidth: number | null
  minHeight: number | null
  maxHeight: number | null
  /** The most width × height pixels: the caps' `maxMegapixels`. */
  maxPixels: number | null
}

/** The smaller of two maximums, either of which may be open (null). */
function lowerMax(a: number | null, b: number | null): number | null {
  if (a == null) return b
  if (b == null) return a
  return Math.min(a, b)
}

/**
 * The size limits of a Blueprint's `width` and `height` controls, lowered to
 * its caps (#468): no side past `maxSide`, no more than `maxMegapixels`.
 * Missing ones are open. The controls themselves keep ComfyUI's whole range,
 * so Upscale and Edit still take a bigger picture; these limits are for the
 * size of a new one.
 */
export function sizeLimitsOf(
  controls: ReadonlyArray<{
    id: string
    min?: number | null
    max?: number | null
  }>,
  caps?: MaybeSizeCaps
): SizeLimits {
  const width = controls.find((c) => c.id === "width")
  const height = controls.find((c) => c.id === "height")
  const maxSide = caps && caps.maxSide > 0 ? caps.maxSide : null
  return {
    minWidth: width?.min ?? null,
    maxWidth: lowerMax(width?.max ?? null, maxSide),
    minHeight: height?.min ?? null,
    maxHeight: lowerMax(height?.max ?? null, maxSide),
    maxPixels: maxPixelsOf(caps),
  }
}

/** Whether a width×height pair is inside `limits`. */
export function sizeFitsLimits(
  size: { width: number; height: number },
  limits: SizeLimits
): boolean {
  const { minWidth, maxWidth, minHeight, maxHeight, maxPixels } = limits
  return (
    (minWidth == null || size.width >= minWidth) &&
    (maxWidth == null || size.width <= maxWidth) &&
    (minHeight == null || size.height >= minHeight) &&
    (maxHeight == null || size.height <= maxHeight) &&
    (maxPixels == null || size.width * size.height <= maxPixels)
  )
}

/**
 * The size-slider step nearest `sideLength` whose size at `aspectId` fits
 * `limits` (the smaller one on a tie), on the slider `caps` give; null when no
 * step fits.
 */
export function nearestFittingSideLength(
  aspectId: string,
  sideLength: number,
  limits: SizeLimits,
  caps?: MaybeSizeCaps
): number | null {
  const step = sideLengthStep(caps)
  const max = maxSideLength(caps)
  let best: number | null = null
  for (let side = SIDE_LENGTH_MIN; side <= max; side += step) {
    const size = sizeFromAspectAndSide(aspectId, side, caps)
    if (!sizeFitsLimits(size, limits)) continue
    if (
      best === null ||
      Math.abs(side - sideLength) < Math.abs(best - sideLength)
    )
      best = side
  }
  return best
}
