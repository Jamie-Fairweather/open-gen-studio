import type {
  DownloadJobView,
  DownloadSnapshot,
  ModelProvider,
} from "@/lib/host"

/** The parts of a download snapshot that hold unfinished jobs. */
export type UnfinishedLists<T> = {
  active: T | null
  paused: T[]
  queued: T[]
}

/**
 * Every job that has not finished: the running one, then the paused ones, then those
 * waiting. A paused job is still the user's download, so "is X being installed?" checks
 * must look here rather than at `active` and `queued` alone.
 */
export function unfinishedJobs<T>(snapshot: UnfinishedLists<T>): T[] {
  return [
    ...(snapshot.active ? [snapshot.active] : []),
    ...snapshot.paused,
    ...snapshot.queued,
  ]
}

/** True while any download is running, paused or waiting (the titlebar dot). */
export function hasUnfinishedDownloads(
  snapshot: UnfinishedLists<unknown>
): boolean {
  return (
    snapshot.active != null ||
    snapshot.paused.length > 0 ||
    snapshot.queued.length > 0
  )
}

/**
 * Key-taking hosts (Hugging Face, CivitAI) that an unfinished download still needs and
 * the app has no key for. Downloads only asks for a key when this is not empty, so someone
 * who skipped CivitAI isn't nagged until they queue something from it.
 */
export function providersMissingKeys(
  snapshot: DownloadSnapshot,
  has: { huggingFace: boolean; civitAi: boolean }
): ModelProvider[] {
  const missing: ModelProvider[] = []
  for (const job of unfinishedJobs<DownloadJobView>(snapshot)) {
    for (const provider of job.providers) {
      const hasKey =
        provider === "huggingFace"
          ? has.huggingFace
          : provider === "civitAi"
            ? has.civitAi
            : true
      if (!hasKey && !missing.includes(provider)) missing.push(provider)
    }
  }
  return missing
}
