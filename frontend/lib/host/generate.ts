import { commands } from "@/lib/generated/bindings"
import type { Job, JobHistoryPage, JobQueueSnapshot, PageCursor } from "./types"

/** Current GPU jobs via `list_jobs`. */
export async function listJobs(): Promise<Job[]> {
  return commands.listJobs()
}

/** Queue a generate via `generate_image`; returns immediately and runs when a slot is free. */
export async function generateImage(
  blueprintId: string,
  values: Record<string, unknown>
): Promise<Job> {
  return commands.generateImage(blueprintId, values)
}

/** Cancel a queued, running or paused job via `cancel_job`; a finished job comes back unchanged. */
export async function cancelJob(id: string): Promise<Job> {
  return commands.cancelJob(id)
}

/** GPU-queue snapshot (active + pending) via `list_job_queue`. */
export async function listJobQueue(): Promise<JobQueueSnapshot> {
  return commands.listJobQueue()
}

/** Rows per History page. */
export const HISTORY_PAGE_SIZE = 100

/**
 * One page of finished jobs via `list_job_history`, newest first, each carrying only
 * its own gallery rows. Pass the previous page's `next` as `before` for the next page.
 */
export async function listJobHistory(
  before: PageCursor | null = null,
  limit: number = HISTORY_PAGE_SIZE
): Promise<JobHistoryPage> {
  return commands.listJobHistory(before, limit)
}

/** Pause the running job via `pause_job`; it holds the GPU lane until resumed or cancelled. */
export async function pauseJob(id: string): Promise<Job> {
  return commands.pauseJob(id)
}

/** Resume a paused job via `resume_job`. */
export async function resumeJob(id: string): Promise<Job> {
  return commands.resumeJob(id)
}

/** Rewrite pending-job order via `reorder_job_queue`. */
export async function reorderJobQueue(
  orderedIds: string[]
): Promise<JobQueueSnapshot> {
  return commands.reorderJobQueue(orderedIds)
}

/** Empty the pending queue via `clear_job_queue`. */
export async function clearJobQueue(): Promise<void> {
  await commands.clearJobQueue()
}

/** Remove one history row via `delete_job_history_item`; `deleteGallery` also deletes its output files. */
export async function deleteJobHistoryItem(
  id: string,
  deleteGallery: boolean
): Promise<void> {
  await commands.deleteJobHistoryItem(id, deleteGallery)
}

/** Wipe job history via `clear_job_history`; `deleteGallery` also deletes output files. */
export async function clearJobHistory(deleteGallery: boolean): Promise<void> {
  await commands.clearJobHistory(deleteGallery)
}
