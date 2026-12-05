import type { BlueprintDetail, LoraStackEntry } from "@/lib/host"
import type { LayoutBox } from "@/lib/layout"
import type { OutpaintRequest } from "@/lib/inpaint"
import type { InpaintArea, StartImage } from "@/lib/vary"

/**
 * The Vary start image as the session saves it. The host stores `path` and
 * `maskPath` relative to the library folder (`db::settings`), and its upload
 * sweep keeps the files a saved session names, so a dropped image and a painted
 * mask are still there after a restart.
 */
export type PersistedStartImage = {
  path: string
  sourceId: string | null
  maskPath: string | null
  outpaint: OutpaintRequest | null
  /** How much of the picture an inpaint samples. Missing in older sessions: `mask`. */
  inpaintArea?: InpaintArea
}

/** Image-page fields restored after Blueprint detail merge. */
export type ImageSessionV1 = {
  v: 1
  /**
   * Blueprint that `controlValues` were saved from. The controls are only
   * restored onto this Blueprint. Null in sessions saved before this field
   * existed; those restore onto the first Blueprint detail that loads.
   */
  blueprintId: string | null
  prompt: string
  aspectId: string
  sideLength: number
  controlValues: Record<string, unknown>
  loraStack: LoraStackEntry[]
  upscaleEnabled: boolean
  upscaleModelId: string
  usduEnabled: boolean
  usduScale: 2 | 4
  usduSteps: number
  usduDenoise: number
  selectedGalleryId: string | null
  followLive: boolean
  /** Images per Generate (1 when saved by builds without a batch count). */
  batchCount: number
  /** The Vary start image, mask and outpaint (null when saved by older builds). */
  startImage: PersistedStartImage | null
  /** How much of it a Vary redraws (the default when saved by older builds). */
  varyStrength: number
  /** Edit mode is on (off when saved by older builds). */
  editMode: boolean
  /** Layout boxes the next Generate places things in (none when saved by older builds). */
  layoutBoxes: LayoutBox[]
}

/** Minimal store shape needed to serialize the image page. */
export type ImageSessionSource = {
  /** Loaded Blueprint detail; `controlValues` belong to it. */
  detail: Pick<BlueprintDetail, "id"> | null
  prompt: string
  aspectId: string
  sideLength: number
  controlValues: Record<string, unknown>
  loraStack: LoraStackEntry[]
  upscaleEnabled: boolean
  upscaleModelId: string
  usduEnabled: boolean
  usduScale: 2 | 4
  usduSteps: number
  usduDenoise: number
  selectedGalleryId: string | null
  followLive: boolean
  batchCount: number
  startImage: StartImage | null
  varyStrength: number
  editMode: boolean
  layoutBoxes: readonly LayoutBox[]
}
