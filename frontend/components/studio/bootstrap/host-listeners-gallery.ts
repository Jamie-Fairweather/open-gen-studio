import { onGalleryAdded, onGalleryDeleted, onGalleryUpdated } from "@/lib/host"
import type {
  GetStore,
  HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/**
 * Bind the gallery host events. A newly saved image is ingested (shown even under a
 * filter); a rewritten one only patches a listed row, so a thumbnail made for a row the
 * current filter hides never sneaks it back in. A deleted one also reaches the open chat
 * thread, which shows it as deleted.
 */
export function registerGalleryListeners(
  handles: HostListenerHandles,
  getStore: GetStore
) {
  handles.add(onGalleryAdded((item) => getStore().ingestGalleryItem(item)))

  handles.add(onGalleryUpdated((item) => getStore().patchGalleryItem(item)))

  handles.add(
    onGalleryDeleted((id) => {
      getStore().removeGalleryItem(id)
      getStore().handleChatGalleryDeleted(id)
    })
  )
}
