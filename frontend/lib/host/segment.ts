import { commands } from "@/lib/generated/bindings"
import type { ControlModelInfo, Job } from "./types"

/**
 * Queue a Select by name job via `select_mask_by_name`: mask what `query` names
 * ("the dog") in the picture at `imagePath` (the mask editor's start image). The
 * mask comes back on the job's `done` progress event as `maskPath`; for a phrase
 * that matches nothing, that `done` has no mask and says "Couldn't find …".
 * Rejects at once when the phrase is empty, the picture can't be read, or the
 * model isn't installed.
 */
export async function selectMaskByName(
  imagePath: string,
  query: string
): Promise<Job> {
  return commands.selectMaskByName(imagePath, query)
}

/**
 * Queue a Remove background job for gallery image `id` via `remove_background`:
 * a copy with only its main subject kept (a PNG with alpha) lands as a new
 * gallery image linked to it. Rejects at once when the image is gone, isn't a
 * picture, or the model isn't installed.
 */
export async function removeBackground(id: string): Promise<Job> {
  return commands.removeBackground(id)
}

/**
 * The catalog row Select by name and Remove background need installed (the
 * WeVisOne-VL model), from a `listControlModels` answer; null when the list
 * has none (still loading, or an older host).
 */
export function segmentationModel(
  catalog: readonly ControlModelInfo[] | null
): ControlModelInfo | null {
  return catalog?.find((m) => m.kind === "segmentation") ?? null
}
