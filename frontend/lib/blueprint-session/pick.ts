import { setSetting } from "@/lib/host"
import { SETTING_SELECTED_BLUEPRINT } from "@/components/studio/slices/setting-keys"
import { blueprintSession } from "./state"

/**
 * Explicit Catalog pick: the next detail apply for `id` uses pack defaults,
 * not stash. Drops any waiting recipe; "Reuse all settings" sets its own
 * after picking.
 */
export function pickBlueprint(id: string) {
  delete blueprintSession.controlValuesByBlueprintId[id]
  blueprintSession.forceDefaultsId = id
  blueprintSession.pendingSession = null
  blueprintSession.pendingRecipe = null
  blueprintSession.preferredBlueprintId = id
}

/** Persist Catalog pick to settings; fire-and-forget (errors swallowed). */
export function persistPreferredBlueprint(id: string) {
  void setSetting(SETTING_SELECTED_BLUEPRINT, id).catch(() => {})
}
