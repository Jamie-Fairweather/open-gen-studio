import type { JobQueueItem } from "@/lib/host"
import { onGenerateLane } from "./lane-state"
import type { FinishGenerateLaneInput, FinishGenerateLaneResult } from "./types"

/** Store slice `finishGenerateJob` writes (queue, the Job's progress, live preview). */
export type GenerateLaneHost = {
  jobQueue: readonly JobQueueItem[]
  setJobQueue: (
    next: JobQueueItem[] | ((prev: JobQueueItem[]) => JobQueueItem[])
  ) => void
  dropGenProgress: (jobId: string) => void
  clearLivePreview: () => void
}

/** Drop a finished generate Job and decide whether the live preview stays. */
export function finishGenerateLane(
  input: FinishGenerateLaneInput
): FinishGenerateLaneResult {
  const queue = input.queue.filter((item) => item.jobId !== input.jobId)
  return {
    queue,
    clearPreview: !queue.some((item) => onGenerateLane(item.kind)),
  }
}

/**
 * Apply finishGenerateLane to the studio store. The lane state itself is read
 * from the queue, so dropping the Job is enough to move it on.
 */
export function finishGenerateJob(
  getStore: () => GenerateLaneHost,
  jobId: string
) {
  const store = getStore()
  const next = finishGenerateLane({ jobId, queue: store.jobQueue })
  store.setJobQueue(next.queue)
  store.dropGenProgress(jobId)
  if (next.clearPreview) store.clearLivePreview()
}
