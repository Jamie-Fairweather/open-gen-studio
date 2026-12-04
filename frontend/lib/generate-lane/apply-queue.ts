import type { JobQueueSnapshot } from "@/lib/host"
import type { ApplyGenerateQueueResult } from "./types"

/** Derive generating / active Job from a GPU-queue snapshot. */
export function applyGenerateQueue(
  items: readonly { kind: string; status: string; jobId: string }[]
): ApplyGenerateQueueResult {
  const running = items.find(
    (item) => item.kind === "generate" && item.status === "running"
  )
  if (running) return { action: "running", jobId: running.jobId }
  if (items.some((item) => item.kind === "generate")) {
    return { action: "queued" }
  }
  return { action: "idle" }
}

/** Store fields `applyJobQueueSnapshot` reads and writes. */
export type JobQueueSnapshotHost = {
  receiveJobQueue: (snap: JobQueueSnapshot) => boolean
  setGenerating: (next: boolean) => void
  setActiveJobId: (next: string | null) => void
}

/**
 * Show a host queue snapshot and derive generating / active Job from it. The one path for
 * every snapshot (`jobs://queue` events and the queue a clear or move returns), so an
 * older snapshot never overwrites a newer one.
 */
export function applyJobQueueSnapshot(
  getStore: () => JobQueueSnapshotHost,
  snap: JobQueueSnapshot
) {
  const store = getStore()
  if (!store.receiveJobQueue(snap)) return
  const plan = applyGenerateQueue(snap.items)
  store.setGenerating(plan.action !== "idle")
  if (plan.action === "running") {
    store.setActiveJobId(plan.jobId)
  } else if (plan.action === "idle") {
    store.setActiveJobId(null)
  }
}
