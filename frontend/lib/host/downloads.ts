import { commands } from "@/lib/generated/bindings"
import type {
  DownloadSnapshot,
  DownloadSpec,
  EnsureOpts,
  EnsureResult,
  UninstallSummary,
} from "./types"

/** Start or reuse a managed download via `ensure_download`. Returns once queued; progress comes from download events. */
export async function ensureDownload(
  spec: DownloadSpec,
  opts?: EnsureOpts
): Promise<EnsureResult> {
  return commands.ensureDownload(spec, opts ?? null)
}

/**
 * Remove what the Catalog row `spec` installed that nothing else needs via
 * `uninstall_catalog_row`: an upscale model (SUPIR's node goes with the last SUPIR model),
 * a left-over SUPIR node, or the Prompt Tools model. Refused, with the reason, while a
 * queued job uses it; files still in use come back in `failed`.
 */
export async function uninstallCatalogRow(
  spec: DownloadSpec
): Promise<UninstallSummary> {
  return commands.uninstallCatalogRow(spec)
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
