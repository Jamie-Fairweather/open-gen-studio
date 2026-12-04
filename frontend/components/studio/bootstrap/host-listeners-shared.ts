import { listUpscalers, usduNodeReady } from "@/lib/host"
import type { ListenerScope } from "@/lib/host/listener-scope"
import { finishGenerateJob } from "@/lib/generate-lane"
import { useStudioStore } from "@/components/studio/store"

export { finishGenerateJob }

/** Live studio store snapshot (getState), used by host listeners. */
export type Store = ReturnType<typeof useStudioStore.getState>
/** Lazy store read so listeners stay valid across Zustand replacements. */
export type GetStore = () => Store

/**
 * Every host listener `registerHostListeners` bound. Disposing it also stops listeners
 * still registering, so a StrictMode or hot-reload remount never leaves a second copy.
 */
export type HostListenerHandles = ListenerScope

/** Hydrate the upscaler list and USDU readiness; swallows host errors so a missing node never blocks the studio. */
export function refreshUpscaleCatalog(getStore: GetStore) {
  void listUpscalers()
    .then((models) => getStore().setUpscaleModels(models))
    .catch(() => {})
  void usduNodeReady()
    .then((ready) => getStore().setUsduReady(ready))
    .catch(() => {})
}
