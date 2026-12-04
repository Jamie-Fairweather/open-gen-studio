import {
  IMG2IMG_DENOISE_DEFAULT,
  IMG2IMG_DENOISE_MAX,
  IMG2IMG_DENOISE_MIN,
  type Img2ImgRequest,
} from "@/lib/generated/bindings"
import type { StudioTab } from "@/lib/host"

export { IMG2IMG_DENOISE_DEFAULT, IMG2IMG_DENOISE_MAX, IMG2IMG_DENOISE_MIN }

/** Steps of the Vary strength slider. */
export const VARY_STRENGTH_STEP = 0.05

/**
 * The image the next Generate starts from (a Vary, img2img in ComfyUI terms): a
 * gallery image or one the user dropped or picked.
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
 */
export function varyRequest(input: {
  startImage?: StartImage | null
  varyStrength?: number
  studioTab: StudioTab
}): Img2ImgRequest | null {
  const { startImage } = input
  if (!startImage || input.studioTab !== "image") return null
  return {
    path: startImage.path,
    denoise: clampVaryStrength(input.varyStrength ?? IMG2IMG_DENOISE_DEFAULT),
    ...(startImage.sourceId ? { sourceId: startImage.sourceId } : {}),
  }
}

/**
 * The Vary strength a gallery image was made with, from its stored values; null
 * when it started from noise (or the record is junk).
 */
export function varyStrengthOf(values: Record<string, unknown>): number | null {
  const raw = values.img2img
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null
  const { path, denoise } = raw as { path?: unknown; denoise?: unknown }
  if (typeof path !== "string" || !path) return null
  return typeof denoise === "number" && Number.isFinite(denoise)
    ? clampVaryStrength(denoise)
    : IMG2IMG_DENOISE_DEFAULT
}
