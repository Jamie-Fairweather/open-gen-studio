import type { DownloadSpec, EnsureResult } from "@/lib/host"
import type { CatalogInstallHost, CatalogRow } from "./types"

/** Build a DownloadSpec from a Catalog row (runtime is handled separately). */
export function downloadSpecFor(
  row: Exclude<CatalogRow, { kind: "runtime" }>
): DownloadSpec {
  switch (row.kind) {
    case "blueprint":
      return { kind: "blueprint", id: row.id }
    case "lora":
      return { kind: "lora", id: row.id, arch: row.arch }
    case "upscale":
      return { kind: "upscale", id: row.id }
    case "promptTools":
      return { kind: "promptTools", provider: row.provider }
  }
}

/**
 * What `startCatalogInstall` did: the host's `ensure_download` result, or `runtime` when
 * the ComfyUI install was started (it reports through the runtime events, with no job id).
 */
export type CatalogInstallResult =
  EnsureResult | { status: "runtime"; jobId: null; message: null }

/** Kick off Catalog install: runtime path vs a queued ensureDownload. */
export async function startCatalogInstall(
  row: CatalogRow,
  host: CatalogInstallHost
): Promise<CatalogInstallResult> {
  if (row.kind === "runtime") {
    await host.installRuntime()
    return { status: "runtime", jobId: null, message: null }
  }
  return host.ensureDownload(downloadSpecFor(row))
}
