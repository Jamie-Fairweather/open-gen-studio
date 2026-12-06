import type { Blueprint, BlueprintDetail, StudioTab } from "@/lib/host"
import { isInstalled } from "@/lib/blueprint-helpers"
import type { DetailLoad } from "./catalog"

/**
 * Blueprints scoped to the active tab. Tools and Chat work on the Image tab's Blueprints:
 * Prompt Tools write prompts for the active Image Blueprint (its arch picks "Auto", its
 * negative control takes Use in Studio's negative), and a new chat thread makes pictures
 * with it, so that Blueprint stays loaded on /tools and /chat.
 */
export function computeTabBlueprints(
  blueprints: Blueprint[],
  studioTab: StudioTab
): Blueprint[] {
  if (studioTab === "downloads") return blueprints
  if (studioTab === "creator" || studioTab === "settings") return []
  const category =
    studioTab === "tools" || studioTab === "chat" ? "image" : studioTab
  return blueprints.filter((bp) => bp.category === category)
}

/**
 * The Blueprint this tab works with: the selected one when it belongs to the tab, else the
 * tab's first installed Blueprint, else its first one.
 */
export function computeActiveSelectedId(
  tabBlueprints: Blueprint[],
  selectedId: string | null
): string | null {
  return selectedId && tabBlueprints.some((bp) => bp.id === selectedId)
    ? selectedId
    : (tabBlueprints.find(isInstalled)?.id ?? tabBlueprints[0]?.id ?? null)
}

/** The loaded detail, only while it is the active selection's (a stale one reads as null). */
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
