import type { Blueprint, BlueprintDetail, StudioTab } from "@/lib/host"
import { isInstalled } from "@/lib/blueprint-helpers"
import type { DetailLoad } from "./catalog"

/**
 * Blueprints scoped to the active tab. Tools works on the Image tab's Blueprints: Prompt
 * Tools write prompts for the active Image Blueprint (its arch picks "Auto", its negative
 * control takes Use in Studio's negative), so that Blueprint stays loaded on /tools.
 */
export function computeTabBlueprints(
  blueprints: Blueprint[],
  studioTab: StudioTab
): Blueprint[] {
  if (studioTab === "downloads") return blueprints
  if (studioTab === "creator" || studioTab === "settings") return []
  const category = studioTab === "tools" ? "image" : studioTab
  return blueprints.filter((bp) => bp.category.toLowerCase() === category)
}

/** Mirrors StudioProvider's `activeSelectedId` - falls back to the first installed blueprint. */
export function computeActiveSelectedId(
  tabBlueprints: Blueprint[],
  selectedId: string | null
): string | null {
  return selectedId && tabBlueprints.some((bp) => bp.id === selectedId)
    ? selectedId
    : (tabBlueprints.find(isInstalled)?.id ?? tabBlueprints[0]?.id ?? null)
}

/** Mirrors StudioProvider's `activeDetail` - only valid when it matches the active selection. */
export function computeActiveDetail(
  detail: BlueprintDetail | null,
  activeSelectedId: string | null
): BlueprintDetail | null {
  return activeSelectedId && detail?.id === activeSelectedId ? detail : null
}

/**
 * Whether the active selection's detail is in the controls: "ready" once it
 * is applied and no reload of it is in flight, "failed" when its load failed
 * with nothing applied, else "loading".
 */
export function computeDetailState(
  detail: BlueprintDetail | null,
  detailLoad: DetailLoad | null,
  activeSelectedId: string | null
): "ready" | "loading" | "failed" {
  const load = detailLoad?.id === activeSelectedId ? detailLoad : null
  if (computeActiveDetail(detail, activeSelectedId)) {
    return load?.status === "loading" ? "loading" : "ready"
  }
  return load?.status === "failed" ? "failed" : "loading"
}
