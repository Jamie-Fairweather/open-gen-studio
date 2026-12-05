import type { BlueprintDetail, GalleryRecipe } from "@/lib/host"
import type { ImageSessionV1 } from "./types"

/**
 * Blueprint session cycle — pick, pending detail merge, persist gate.
 * Not a second store: Catalog still owns the list; this owns the hydrate.
 */
export const blueprintSession = {
  preferredBlueprintId: null as string | null,
  /**
   * "Reuse all settings" recipe waiting for its Blueprint's detail. Only a
   * detail with the recipe's own `blueprintId` takes it; a pick or a failed
   * load clears it.
   */
  pendingRecipe: null as GalleryRecipe | null,
  /** Restored image session waiting for Blueprint detail merge. */
  pendingSession: null as ImageSessionV1 | null,
  /**
   * Per-blueprint control values kept across media-tab switches. When the
   * active blueprint falls back to another tab's model, defaults would
   * otherwise wipe seed/etc; returning restores from here.
   */
  controlValuesByBlueprintId: {} as Record<string, Record<string, unknown>>,
  /**
   * Blueprint whose next detail apply should use its pack defaults (skip
   * stash / same-id keep). Set by explicit pick (picker / first-run) so
   * steps/CFG match the chosen pack. The size stays the user's once they have
   * one (see `sizeChosen`); before that, the pack's own size applies. Only
   * that Blueprint's detail takes it, so another tab's reload in between
   * keeps its own values.
   */
  forceDefaultsId: null as string | null,
  /**
   * Prefetch of Blueprint detail started during bootstrap before selectedId
   * is set — reused by the detail-load effect to avoid a second round-trip.
   */
  detailPrefetch: null as null | {
    id: string
    promise: Promise<BlueprintDetail>
  },
  /**
   * True while a restored session waits for its Blueprint detail merge
   * (`pendingSession`). Image-page writes are skipped, and tools writes keep
   * the pending image fields. Startup sets it as soon as the saved session
   * is read; nothing at all is written before that (store `sessionLoaded`).
   */
  suppressImagePersist: true,
}

/** Clear hydrate flags so the next Catalog load starts from pack defaults. */
export function resetBlueprintSession() {
  blueprintSession.preferredBlueprintId = null
  blueprintSession.pendingRecipe = null
  blueprintSession.pendingSession = null
  blueprintSession.controlValuesByBlueprintId = {}
  blueprintSession.forceDefaultsId = null
  blueprintSession.detailPrefetch = null
  blueprintSession.suppressImagePersist = true
}
