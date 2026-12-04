import { onGalleryDeleted, onGalleryUpdated } from "@/lib/host"
import type {
  GetStore,
  HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/** Bind gallery-updated and gallery-deleted host events; writes items and selection into the store. */
export function registerGalleryListeners(
  handles: HostListenerHandles,
  getStore: GetStore
) {
  handles.add(
    onGalleryUpdated((item) => {
      const s = getStore()
      if (s.gallery.some((x) => x.id === item.id)) {
        s.patchGalleryItem(item)
      } else {
        s.ingestGalleryItem(item)
      }
    })
  )

  handles.add(
    onGalleryDeleted((id) => {
      getStore().removeGalleryItem(id)
    })
  )
}
