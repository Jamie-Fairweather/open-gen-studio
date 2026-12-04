import { commands } from "@/lib/generated/bindings"
import type { Job, JobHistoryPage, JobQueueSnapshot, PageCursor } from "./types"

/** Current GPU jobs via `list_jobs`. */
export async function listJobs(): Promise<Job[]> {
  return commands.listJobs()
}

/**
 * Queue `count` generates via `generate_images`, one image each with the next seed; resolves
 * at once with the jobs in batch order, which run when the GPU is free.
 */
export async function generateImages(
  blueprintId: string,
  values: Record<string, unknown>,
  count: number
): Promise<Job[]> {
  return commands.generateImages(blueprintId, values, count)
}

/**
 * Queue a failed or cancelled generate again via `retry_job`: a new job with the same
 * Blueprint, prompt and seed. Rejects (with the reason) when it can't be queued, e.g. the
 * Blueprint's models are gone.
 */
export async function retryJob(id: string): Promise<Job> {
  return commands.retryJob(id)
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

/**
 * Move one waiting job to `toIndex` among the waiting jobs via `reorder_job_queue`, and get
 * the queue after the move. Rejects when the job is no longer waiting (it started or ended).
 */
export async function reorderJobQueue(
  jobId: string,
  toIndex: number
): Promise<JobQueueSnapshot> {
  return commands.reorderJobQueue(jobId, toIndex)
}

/**
 * Cancel the waiting jobs via `clear_job_queue`, and the running or paused job too unless
 * `waitingOnly`. Resolves with the queue after the clear: a running job stays in it as
 * "Cancelling…" until its run has stopped.
 */
export async function clearJobQueue(
  waitingOnly: boolean
): Promise<JobQueueSnapshot> {
  return commands.clearJobQueue(waitingOnly)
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
