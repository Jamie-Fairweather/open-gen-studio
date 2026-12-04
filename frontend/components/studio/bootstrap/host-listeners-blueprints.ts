import {
  listBlueprints,
  onBlueprintProbe,
  onBlueprintSizes,
  onBlueprintsUpdated,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { pickDefaultBlueprintId } from "@/lib/blueprint-helpers"
import { blueprintSession } from "@/lib/blueprint-session/state"
import type {
  GetStore,
  HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/**
 * Bind blueprint probe, sizes and catalog-updated host events; writes into the store. How
 * an install ended is on `catalog://progress` (`registerCatalogListeners`).
 */
export function registerBlueprintListeners(
  handles: HostListenerHandles,
  getStore: GetStore
) {
  handles.add(
    onBlueprintProbe((p) => {
      getStore().setSizesProbing(p.stage === "start")
    })
  )

  handles.add(
    onBlueprintSizes((bps) => {
      getStore().setBlueprints(bps)
      getStore().setSizesProbing(false)
      getStore().setSelectedId((prev) =>
        pickDefaultBlueprintId(
          bps,
          prev ?? blueprintSession.preferredBlueprintId
        )
      )
    })
  )

  handles.add(
    onBlueprintsUpdated(() => {
      void listBlueprints()
        .then((bps) => getStore().setBlueprints(bps))
        .catch((e) => notifyHostError(e, "Couldn't reload Blueprints"))
    })
  )
}
