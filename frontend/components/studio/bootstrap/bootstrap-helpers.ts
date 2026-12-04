import type { BlueprintDetail } from "@/lib/host"
import {
  applyLoadedBlueprintDetail as applyBlueprintDetail,
  failBlueprintDetailLoad as failBlueprintDetail,
} from "@/lib/blueprint-session"
import { tryMarkStartupHydrated } from "@/components/studio/bootstrap/startup-hydrate"

export {
  applySyncedSizeFromValues,
  defaultsFromBlueprintDetail,
} from "@/lib/blueprint-session"

/** Apply a loaded blueprint detail, then release the startup splash if catalogs are ready. */
export function applyLoadedBlueprintDetail(detail: BlueprintDetail): void {
  applyBlueprintDetail(detail)
  tryMarkStartupHydrated()
}

/** Handle a failed blueprint detail load, then release the startup splash if catalogs are ready. */
export function failBlueprintDetailLoad(id: string, error: unknown): void {
  failBlueprintDetail(id, error)
  tryMarkStartupHydrated()
}
