import type { DownloadJobView, DownloadSnapshot } from "@/lib/host"

/** The download job id is anywhere in the queue snapshot (running, queued, or finished). */
export function snapshotHasJob(
  snapshot: DownloadSnapshot,
  jobId: string
): boolean {
  return (
    snapshot.active?.id === jobId ||
    snapshot.queued.some((job) => job.id === jobId) ||
    snapshot.history.some((job) => job.id === jobId)
  )
}

/**
 * Newest finished job matching `match`. The backend sends history newest first (sorted
 * by finish time, descending, in `list_download_history`), so the first match wins.
 */
export function latestFinishedJob(
  snapshot: DownloadSnapshot,
  match: (job: DownloadJobView) => boolean
): DownloadJobView | null {
  return snapshot.history.find(match) ?? null
}

/** The job to show for `match`: the running one, else the next queued, else the newest finished. */
export function currentOrLatestJob(
  snapshot: DownloadSnapshot,
  match: (job: DownloadJobView) => boolean
): DownloadJobView | null {
  if (snapshot.active && match(snapshot.active)) return snapshot.active
  return snapshot.queued.find(match) ?? latestFinishedJob(snapshot, match)
}
