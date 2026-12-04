import type { BlueprintDetail, LoraStackEntry } from "@/lib/host"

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
}
