import {
  IMG2IMG_DENOISE_DEFAULT,
  IMG2IMG_DENOISE_MAX,
  IMG2IMG_DENOISE_MIN,
  type Img2ImgRequest,
  type InpaintArea,
} from "@/lib/generated/bindings"
import type { StudioTab } from "@/lib/host"
import {
  clampOutpaint,
  inpaintSupported,
  outpaintGrows,
  type OutpaintRequest,
} from "@/lib/inpaint"

export { IMG2IMG_DENOISE_DEFAULT, IMG2IMG_DENOISE_MAX, IMG2IMG_DENOISE_MIN }
export type { InpaintArea }

/** How the Studio names each inpaint area, in the order it offers them. */
export const INPAINT_AREA_LABEL: Record<InpaintArea, string> = {
  mask: "Around the mask",
  whole: "Whole image",
}

/** An inpaint area the host takes: `whole`, else the default `mask`. */
export function asInpaintArea(value: unknown): InpaintArea {
  return value === "whole" ? "whole" : "mask"
}

/** Steps of the Vary strength slider. */
export const VARY_STRENGTH_STEP = 0.05

/**
 * The image the next Generate starts from (a Vary, img2img in ComfyUI terms): a
 * gallery image or one the user dropped or picked. With a painted mask or an
 * outpaint, only part of it is repainted (inpaint).
 */
export type StartImage = {
  /** The image's file: a gallery image, or an upload the host saved. */
  path: string
  /** The gallery row, when it is a gallery image; null for a dropped image. */
  sourceId: string | null
  /**
   * The size's aspect has been matched to the image once. Until then the prompt
   * bar matches it as soon as the picture loads; after that the user's pick stays.
   */
  fitted: boolean
  /**
   * The mask painted over it (an upload the host saved: white is repainted,
   * black is kept); missing or null repaints the whole image.
   */
  maskPath?: string | null
  /** How far the canvas grows around it (outpaint); missing or null grows nothing. */
  outpaint?: OutpaintRequest | null
  /**
   * How much of the picture an inpaint samples: around the mask (missing, null
   * or `mask`, the default) or the whole image. An outpaint always samples it all.
   */
  inpaintArea?: InpaintArea | null
}

/**
 * What a start image does: redraws all of it (`vary`), repaints under a mask
 * (`inpaint`), or grows its canvas (`outpaint`, with or without a mask).
 */
export type VaryMode = "vary" | "inpaint" | "outpaint"

/** How the Studio names each Vary mode. */
export const VARY_MODE_LABEL: Record<VaryMode, string> = {
  vary: "Vary",
  inpaint: "Inpaint",
  outpaint: "Outpaint",
}

/** What a request (or a start image) does, by the host's rule: see `VaryMode`. */
function modeOf(maskPath: unknown, outpaint: unknown): VaryMode {
  const grows =
    !!outpaint &&
    typeof outpaint === "object" &&
    !Array.isArray(outpaint) &&
    outpaintGrows(outpaint as Partial<OutpaintRequest>)
  if (grows) return "outpaint"
  if (typeof maskPath === "string" && maskPath.trim() !== "") return "inpaint"
  return "vary"
}

/** What `image` does: see `VaryMode`. */
export function varyMode(image: StartImage): VaryMode {
  return modeOf(image.maskPath, image.outpaint)
}

/**
 * A strength the host takes: from `IMG2IMG_DENOISE_MIN` to `IMG2IMG_DENOISE_MAX`,
 * in slider steps. Junk (not a number) is the default.
 */
export function clampVaryStrength(value: number): number {
  if (!Number.isFinite(value)) return IMG2IMG_DENOISE_DEFAULT
  const stepped = Math.round(value / VARY_STRENGTH_STEP) * VARY_STRENGTH_STEP
  const clamped = Math.min(
    IMG2IMG_DENOISE_MAX,
    Math.max(IMG2IMG_DENOISE_MIN, stepped)
  )
  // No float dust (0.35000000000000003) in what is sent and stored.
  return Math.round(clamped * 100) / 100
}

/** A strength as people read it: `60%`. */
export function formatVaryStrength(value: number): string {
  return `${Math.round(clampVaryStrength(value) * 100)}%`
}

/**
 * The `values.img2img` a Generate sends, or null when it starts from noise:
 * no start image, or a tab other than Image (video and audio can't vary yet).
 * Its mask and outpaint go only to a Blueprint whose arch can inpaint; on any
 * other the whole image is varied, as the prompt bar says.
 */
export function varyRequest(input: {
  startImage?: StartImage | null
  varyStrength?: number
  studioTab: StudioTab
  activeArch?: string | null
}): Img2ImgRequest | null {
  const { startImage } = input
  if (!startImage || input.studioTab !== "image") return null
  const inpaint = inpaintSupported(input.activeArch)
  const maskPath = inpaint ? startImage.maskPath?.trim() : ""
  const outpaint =
    inpaint && outpaintGrows(startImage.outpaint)
      ? clampOutpaint(startImage.outpaint)
      : null
  return {
    path: startImage.path,
    denoise: clampVaryStrength(input.varyStrength ?? IMG2IMG_DENOISE_DEFAULT),
    ...(startImage.sourceId ? { sourceId: startImage.sourceId } : {}),
    ...(maskPath ? { maskPath } : {}),
    ...(outpaint ? { outpaint } : {}),
    ...(maskPath && asInpaintArea(startImage.inpaintArea) === "whole"
      ? { inpaintArea: "whole" as const }
      : {}),
  }
}

/**
 * What a Blueprint's `flowType` still needs before a Generate can send
 * `request` (the `varyRequest`): a start image for `img2img` and `inpaint`, and
 * a mask or an outpaint on it for `inpaint`. Null when nothing is missing.
 */
export function flowNeeds(
  flowType: string | null | undefined,
  request: Img2ImgRequest | null
): "start-image" | "mask" | null {
  const flow = flowType?.trim()
  if (flow !== "img2img" && flow !== "inpaint") return null
  if (!request) return "start-image"
  if (
    flow === "inpaint" &&
    modeOf(request.maskPath, request.outpaint) === "vary"
  )
    return "mask"
  return null
}

/** A gallery image's stored `values.img2img`, when it names a start image. */
type StoredImg2Img = {
  path: string
  denoise?: unknown
  maskPath?: unknown
  outpaint?: unknown
}

/** The `values.img2img` record of a gallery image's stored values, if any. */
function img2imgOf(values: Record<string, unknown>): StoredImg2Img | null {
  const raw = values.img2img
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null
  const { path } = raw as { path?: unknown }
  if (typeof path !== "string" || !path) return null
  return raw as StoredImg2Img
}

/**
 * The Vary strength a gallery image was made with, from its stored values; null
 * when it started from noise (or the record is junk).
 */
export function varyStrengthOf(values: Record<string, unknown>): number | null {
  const img2img = img2imgOf(values)
  if (!img2img) return null
  const { denoise } = img2img
  return typeof denoise === "number" && Number.isFinite(denoise)
    ? clampVaryStrength(denoise)
    : IMG2IMG_DENOISE_DEFAULT
}

/**
 * What a gallery image's start image did (see `VaryMode`), from its stored
 * values; null when it started from noise (or the record is junk).
 */
export function varyModeOf(values: Record<string, unknown>): VaryMode | null {
  const img2img = img2imgOf(values)
  return img2img ? modeOf(img2img.maskPath, img2img.outpaint) : null
}
