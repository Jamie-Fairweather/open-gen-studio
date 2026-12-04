import {
  listBlueprints,
  onBlueprintProbe,
  onBlueprintProgress,
  onBlueprintSizes,
  onBlueprintsUpdated,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifySuccess } from "@/lib/notify"
import { pickDefaultBlueprintId } from "@/lib/blueprint-helpers"
import { blueprintSession } from "@/lib/blueprint-session/state"
import type {
  GetStore,
  HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/** Bind blueprint probe, sizes, progress, and catalog-updated host events; writes into the store. */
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
    // One per Blueprint job, when it ends (`message` is its name when done). A cancel
    // needs no toast; Downloads shows it.
    onBlueprintProgress((p) => {
      if (p.stage === "done") {
        notifySuccess("Blueprint ready", p.message)
      } else if (p.stage === "error") {
        notifyHostError(p.message, "Blueprint install failed")
      }
    })
  )

  handles.add(
    onBlueprintsUpdated(() => {
      void listBlueprints()
        .then((bps) => getStore().setBlueprints(bps))
        .catch((e) => notifyError(e instanceof Error ? e.message : String(e)))
    })
  )
}
