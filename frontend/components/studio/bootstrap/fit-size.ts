/**
 * Fitting a size to the Blueprint that will make it (#468): its size
 * controls' limits and its size caps. Kept apart from the store so a slice
 * (Reuse all settings on the loaded Blueprint) can use it without an import
 * cycle.
 */
import type { BlueprintDetail } from "@/lib/host"
import {
  maxSideLength,
  nearestFittingSideLength,
  sizeFitsLimits,
  sizeFromAspectAndSide,
  sizeLimitsOf,
  type MaybeSizeCaps,
  type SizeLimits,
} from "@/lib/image-size"
import { notifyInfo } from "@/lib/notify"

/** One notice for a size the Blueprint can't make, so a new one replaces the last. */
const SIZE_LIMIT_TOAST_ID = "size-limit"

/** A width × height in pixels. */
export type Size = { width: number; height: number }

/** What fitting reads and sets on the studio: read live, after any earlier set. */
export type SizeFitStore = {
  aspectId: string
  sideLength: number
  setSideLength: (side: number) => void
}

/** A positive width×height from control values; null when either is missing. */
export function sizeOf(values: Record<string, unknown>): Size | null {
  const width = Number(values.width)
  const height = Number(values.height)
  return width > 0 && height > 0 ? { width, height } : null
}

/** "768", or "768 wide" when the width and height limits differ. */
function limitLabel(
  limit: number,
  side: "wide" | "tall",
  sameBoth: boolean
): string {
  return sameBoth ? String(limit) : `${limit} ${side}`
}

/** What the size notice says: the limit `size` broke, and the new side length. */
function sizeLimitNote(
  name: string,
  size: Size,
  limits: SizeLimits,
  caps: MaybeSizeCaps,
  sideLength: number
): string {
  const { minWidth, maxWidth, minHeight, maxHeight, maxPixels } = limits
  const after = `so the size was set to ${sideLength}.`
  if (maxPixels != null && size.width * size.height > maxPixels) {
    const side = maxSideLength(caps)
    return `${name} works up to about ${side} × ${side} pixels, ${after}`
  }
  if (maxWidth != null && size.width > maxWidth) {
    const label = limitLabel(maxWidth, "wide", maxWidth === maxHeight)
    return `${name} works up to ${label}, ${after}`
  }
  if (maxHeight != null && size.height > maxHeight) {
    const label = limitLabel(maxHeight, "tall", maxWidth === maxHeight)
    return `${name} works up to ${label}, ${after}`
  }
  if (minWidth != null && size.width < minWidth) {
    const label = limitLabel(minWidth, "wide", minWidth === minHeight)
    return `${name} needs at least ${label}, ${after}`
  }
  const label = limitLabel(minHeight ?? 0, "tall", minWidth === minHeight)
  return `${name} needs at least ${label}, ${after}`
}

/**
 * `size` when the Blueprint makes it: its size controls take it and it is
 * within its caps (#468). Otherwise the nearest side length that fits at the
 * studio's current aspect, set on the size picker and said in a notice. With
 * no side length that fits, `size` is left for the per-control clamp.
 */
export function fitSizeToBlueprint(
  store: SizeFitStore,
  detail: BlueprintDetail,
  size: Size
): Size {
  const caps = detail.sizeCaps
  const limits = sizeLimitsOf(detail.controls, caps)
  if (sizeFitsLimits(size, limits)) return size
  const { aspectId, sideLength } = store
  const fitted = nearestFittingSideLength(aspectId, sideLength, limits, caps)
  if (fitted === null) return size
  store.setSideLength(fitted)
  notifyInfo(
    "Size changed",
    sizeLimitNote(detail.name, size, limits, caps, fitted),
    SIZE_LIMIT_TOAST_ID
  )
  return sizeFromAspectAndSide(aspectId, fitted, caps)
}

/**
 * `values` with their width and height fitted to the Blueprint
 * (`fitSizeToBlueprint`); as they are when either is missing or the
 * Blueprint has no size controls.
 */
export function fitControlSizeToBlueprint(
  store: SizeFitStore,
  detail: BlueprintDetail,
  values: Record<string, unknown>
): Record<string, unknown> {
  const hasW = detail.controls.some((c) => c.id === "width")
  const hasH = detail.controls.some((c) => c.id === "height")
  const size = sizeOf(values)
  if (!hasW || !hasH || size === null) return values
  return { ...values, ...fitSizeToBlueprint(store, detail, size) }
}
