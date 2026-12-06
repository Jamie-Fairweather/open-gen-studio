import type { JobProgress, JobStatus, JobUpdated } from "@/lib/host"
import type { GetStore } from "@/components/studio/bootstrap/host-listeners-shared"

/** True for a job status that ends the job. */
function isTerminal(status: JobStatus): boolean {
  return status === "completed" || status === "failed" || status === "cancelled"
}

/**
 * A `jobs://progress` event of a Job Chat queued (`isChatJob`). `host-listeners-jobs.ts`
 * sends it here instead of to the Image screens, so the stage, the mask editor and Tools
 * never see it.
 */
export function routeChatJobProgress(getStore: GetStore, p: JobProgress) {
  getStore().handleChatJobProgress(p)
}

/**
 * A `jobs://updated` event of a Job Chat queued (`isChatJob`). A finished one leaves the
 * shared Job rail even if its `jobs://queue` snapshot was missed (no ghost chips), and
 * nothing else on the Image screens moves: no lane finish, toast or live-preview change.
 */
export function routeChatJobUpdate(getStore: GetStore, job: JobUpdated) {
  if (isTerminal(job.status)) {
    getStore().setJobQueue((prev) => prev.filter((i) => i.jobId !== job.id))
  }
  getStore().handleChatJobUpdate(job)
}
