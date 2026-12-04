import { listLoras, onLorasUpdated, onUpscalersUpdated } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import {
  refreshUpscaleCatalog,
  type GetStore,
  type HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/**
 * Bind the LoRA and upscale catalog-updated host events; writes catalog state into the
 * store. How an install ended is on `catalog://progress` (`registerCatalogListeners`).
 */
export function registerModelListeners(
  handles: HostListenerHandles,
  getStore: GetStore
) {
  handles.add(
    onLorasUpdated(() => {
      void listLoras()
        .then((packs) => getStore().setLoraPacks(packs))
        .catch((e) => notifyHostError(e, "Couldn't load LoRAs"))
    })
  )

  handles.add(
    onUpscalersUpdated(() => {
      refreshUpscaleCatalog(getStore)
    })
  )
}
