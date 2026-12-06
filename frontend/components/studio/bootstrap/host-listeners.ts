import { createListenerScope } from "@/lib/host/listener-scope"
import { useStudioStore } from "@/components/studio/store"
import { registerBlueprintListeners } from "@/components/studio/bootstrap/host-listeners-blueprints"
import { registerCatalogListeners } from "@/components/studio/bootstrap/host-listeners-catalog"
import { registerChatListeners } from "@/components/studio/bootstrap/host-listeners-chat"
import { registerDownloadListeners } from "@/components/studio/bootstrap/host-listeners-download"
import { registerGalleryListeners } from "@/components/studio/bootstrap/host-listeners-gallery"
import { registerJobListeners } from "@/components/studio/bootstrap/host-listeners-jobs"
import { registerModelListeners } from "@/components/studio/bootstrap/host-listeners-models"
import { registerRuntimeListeners } from "@/components/studio/bootstrap/host-listeners-runtime"
import type {
  GetStore,
  HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

export type { HostListenerHandles } from "@/components/studio/bootstrap/host-listeners-shared"

/** Registers Tauri host event subscriptions; pass the result to `cleanupHostListeners`. */
export function registerHostListeners(
  getStore: GetStore = () => useStudioStore.getState()
): HostListenerHandles {
  const handles = createListenerScope()

  registerBlueprintListeners(handles, getStore)
  registerCatalogListeners(handles, getStore)
  registerDownloadListeners(handles, getStore)
  registerRuntimeListeners(handles, getStore)
  registerJobListeners(handles, getStore)
  registerGalleryListeners(handles, getStore)
  registerModelListeners(handles, getStore)
  registerChatListeners(handles, getStore)

  return handles
}

/**
 * Tear down every host listener, including ones whose async registration has not finished
 * yet (React runs this cleanup synchronously, often before `listen` resolves).
 */
export function cleanupHostListeners(handles: HostListenerHandles) {
  handles.dispose()
}
