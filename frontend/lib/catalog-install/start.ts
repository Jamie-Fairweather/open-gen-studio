import type { EnsureResult } from "@/lib/host"
import type { CatalogInstallHost, CatalogRow } from "./types"

/**
 * What `startCatalogInstall` did: the host's `ensure_download` result, or `runtime` when
 * the ComfyUI install was started (it reports through the runtime events, with no job id).
 */
export type CatalogInstallResult =
  EnsureResult | { status: "runtime"; jobId: null; message: null }

/**
 * Kick off a Catalog install. The row is the spec `ensure_download` queues; the runtime
 * goes through the host's own ComfyUI install (`installRuntime`).
 */
export async function startCatalogInstall(
  row: CatalogRow,
  host: CatalogInstallHost
): Promise<CatalogInstallResult> {
  if (row.kind === "runtime") {
    await host.installRuntime()
    return { status: "runtime", jobId: null, message: null }
  }
  return host.ensureDownload(row)
}
