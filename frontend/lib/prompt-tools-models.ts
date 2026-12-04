import { hasAtLeastGb } from "@/lib/hardware-fit"
import type { PromptToolsModelInfo } from "@/lib/host"

/** Bytes in a GiB, the unit GPU memory is sold in ("12 GB" cards report about 12 GiB). */
const GIB = 1024 ** 3

/**
 * The GPU memory the host read, as the whole GB on the box (a 12 GB card reports a little
 * under 12 GiB). Null when the host couldn't read it.
 */
export function vramGbOnBox(vramBytes: number | null): number | null {
  return vramBytes == null ? null : Math.round(vramBytes / GIB)
}

/**
 * The badge on the model the host recommends: it names the GPU memory it went by, or just
 * "Recommended" when that memory couldn't be read (the 4B is picked then).
 */
export function recommendedBadge(vramBytes: number | null): string {
  const gb = vramGbOnBox(vramBytes)
  return gb == null ? "Recommended" : `Recommended for your GPU (${gb} GB)`
}

/**
 * A short warning for picking `model` on this GPU: it needs more memory than the card has.
 * When the memory is unknown only a model other than the recommended one warns, since the
 * host already picked the safe one. Null when there is nothing to warn about.
 */
export function smallGpuWarning(
  model: PromptToolsModelInfo,
  vramBytes: number | null
): string | null {
  if (vramBytes == null) {
    return model.recommended
      ? null
      : `May be slow or run out of memory if your GPU has less than ${model.vramGb} GB.`
  }
  if (hasAtLeastGb(vramBytes / GIB, model.vramGb)) return null
  return `May be slow or run out of memory on ${vramGbOnBox(vramBytes)} GB.`
}
