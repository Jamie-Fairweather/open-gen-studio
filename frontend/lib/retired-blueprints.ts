import { isInstalled, pickDefaultBlueprintId } from "@/lib/blueprint-helpers"
import type { Blueprint } from "@/lib/generated/bindings"

/** An Official Blueprint an update removed: its display name and what replaces it. */
export interface RetiredBlueprint {
  /** Name to show, since the Catalog no longer lists it. */
  name: string
  /** Id of the Official Blueprint that took its place. */
  successor: string
}

/**
 * Official Blueprints removed by updates (2026-12 models audit, #246 / #247). A saved
 * selection, session or link can still name them; startup maps them to their successor.
 */
export const RETIRED_BLUEPRINTS: Readonly<Record<string, RetiredBlueprint>> = {
  "flux-schnell": { name: "Flux.1 Schnell", successor: "flux2-klein-4b" },
  sd15: { name: "Stable Diffusion 1.5", successor: "sdxl-base" },
  "sd35-large": { name: "SD 3.5 Large", successor: "flux3-image-klein" },
  "sd35-large-turbo": {
    name: "SD 3.5 Large Turbo",
    successor: "flux2-klein-4b",
  },
  "qwen-image-distill": {
    name: "Qwen Image Distill",
    successor: "qwen-image-2512-fast",
  },
  "noobai-vpred": { name: "NoobAI XL V-Pred", successor: "animagine-xl-4" },
}

/** What startup selects when the saved Blueprint is gone, and what to tell the user. */
export interface FallbackPick {
  /** Blueprint to select, or null when the Catalog is empty. */
  id: string | null
  /** Name of the saved Blueprint that is gone (retired or deleted). */
  missingName: string
}

/**
 * When the saved `preferred` Blueprint is no longer in the Catalog, choose what to select
 * instead: its successor if that is installed, otherwise the usual default. Returns null
 * when `preferred` is unset or still listed (nothing to report).
 */
export function fallbackForMissingBlueprint(
  bps: Blueprint[],
  preferred: string | null | undefined
): FallbackPick | null {
  if (!preferred || bps.some((bp) => bp.id === preferred)) return null
  const retired = RETIRED_BLUEPRINTS[preferred]
  const successor = retired
    ? bps.find((bp) => bp.id === retired.successor && isInstalled(bp))
    : undefined
  return {
    id: successor?.id ?? pickDefaultBlueprintId(bps, null),
    missingName: retired?.name ?? preferred,
  }
}
