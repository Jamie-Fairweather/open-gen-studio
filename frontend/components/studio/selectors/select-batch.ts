import { gpuLaneHolder, onImageLane } from "@/lib/generate-lane"
import {
  parseGalleryRecipe,
  type GalleryItem,
  type GenerateBatch,
} from "@/lib/host"
import type { StudioStore } from "../studio-store-types"
import { selectPreviewItem, selectTabGallery } from "./select-catalog"

/**
 * One cell of the variations grid, by batch index: the saved image, or where that
 * image's job is. `empty` is a job that ended without an image (failed or cancelled),
 * or an image on a gallery page not loaded yet.
 */
export type BatchSlot = GalleryItem | "live" | "paused" | "queued" | "empty"

/**
 * The batch the stage is about: while following a generate, the batch of the job
 * holding the lane (none for a single image, or for a job Chat queued); otherwise the
 * batch of the image on stage.
 */
export function selectStageBatch(s: StudioStore): GenerateBatch | null {
  if (s.followLive) {
    const holder = gpuLaneHolder(s.jobQueue)
    if (holder?.kind === "generate" && onImageLane(holder)) {
      return holder.batch ?? null
    }
  }
  const item = selectPreviewItem(s)
  return item ? (parseGalleryRecipe(item)?.batch ?? null) : null
}

/**
 * The variations grid for the stage's batch, one slot per image in batch order; empty
 * when the stage shows a single image. Slots are gallery rows or strings, so the
 * result is shallow-stable for `useStudioSelector`.
 */
export function selectStageBatchSlots(s: StudioStore): BatchSlot[] {
  const batch = selectStageBatch(s)
  if (!batch || batch.count < 2) return []
  const slots: BatchSlot[] = Array.from({ length: batch.count }, () => "empty")
  for (const item of selectTabGallery(s)) {
    const own = parseGalleryRecipe(item)?.batch
    if (!own || own.id !== batch.id || own.index >= batch.count) continue
    if (slots[own.index] === "empty") slots[own.index] = item
  }
  for (const job of s.jobQueue) {
    const own = job.batch
    if (!own || own.id !== batch.id || own.index >= batch.count) continue
    if (slots[own.index] !== "empty") continue
    slots[own.index] =
      job.status === "running"
        ? "live"
        : job.status === "paused"
          ? "paused"
          : "queued"
  }
  return slots
}

/** The stage shows the variations grid: grid view is on and the stage is about a batch. */
export function selectShowVariationsGrid(s: StudioStore): boolean {
  return s.stageView === "grid" && selectStageBatchSlots(s).length > 0
}
