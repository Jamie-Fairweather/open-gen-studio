import { commands } from "@/lib/generated/bindings"
import type {
  DownloadSnapshot,
  DownloadSpec,
  EnsureOpts,
  EnsureResult,
} from "./types"

/** Start or reuse a managed download via `ensure_download`. Returns once queued; progress comes from download events. */
export async function ensureDownload(
  spec: DownloadSpec,
  opts?: EnsureOpts
): Promise<EnsureResult> {
  return commands.ensureDownload(spec, opts ?? null)
}

/** Current download-manager snapshot via `list_downloads`. */
export async function listDownloads(): Promise<DownloadSnapshot> {
  return commands.listDownloads()
}

/** Hold a managed download via `pause_download` without deleting the partial file. */
export async function pauseDownload(jobId: string): Promise<void> {
  await commands.pauseDownload(jobId)
}

/** Continue a paused download via `resume_download`. */
export async function resumeDownload(jobId: string): Promise<void> {
  await commands.resumeDownload(jobId)
}

/** Abort a managed download via `cancel_download` and drop the job. */
export async function cancelDownload(jobId: string): Promise<void> {
  await commands.cancelDownload(jobId)
}

/** Drop every finished job from Downloads history; installed files stay. */
export async function clearDownloadHistory(): Promise<void> {
  await commands.clearDownloadHistory()
}
