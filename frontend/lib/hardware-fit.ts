/**
 * Slack when comparing reported memory with a GB requirement. Windows and drivers report a
 * little under the size on the box (16 GB RAM can read 15.6 GiB, an 8 GB card 8188 MiB),
 * so a strict compare would call normal PCs short.
 */
export const MEMORY_TOLERANCE = 0.05

/** True when `actualGb` meets `requiredGb`, allowing `MEMORY_TOLERANCE`. Unknown is false. */
export function hasAtLeastGb(
  actualGb: number | null | undefined,
  requiredGb: number
): boolean {
  if (actualGb == null || !Number.isFinite(actualGb)) return false
  return actualGb >= requiredGb * (1 - MEMORY_TOLERANCE)
}

/** Whether a Blueprint's VRAM need fits the detected GPU. */
export type VramFit = "fits" | "needs-more"

/**
 * Compare a Blueprint's `minimumVramGb` with the detected VRAM. Null when either is unknown,
 * so no badge is shown rather than a guess.
 */
export function blueprintVramFit(
  minimumVramGb: number | null | undefined,
  vramGb: number | null | undefined
): VramFit | null {
  if (minimumVramGb == null || vramGb == null || !Number.isFinite(vramGb)) {
    return null
  }
  return hasAtLeastGb(vramGb, minimumVramGb) ? "fits" : "needs-more"
}

/** Badge text for a `VramFit`. */
export const VRAM_FIT_LABEL: Record<VramFit, string> = {
  fits: "Fits your GPU",
  "needs-more": "Needs more VRAM",
}

/** "12 GB VRAM" from a manifest's `minimumVramGb`; null when the manifest doesn't say. */
export function vramRequirementLabel(
  minimumVramGb: number | null | undefined
): string | null {
  return minimumVramGb == null ? null : `${minimumVramGb} GB VRAM`
}
