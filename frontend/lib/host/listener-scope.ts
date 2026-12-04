import type { UnlistenFn } from "@tauri-apps/api/event"

/** A set of host event listeners that are torn down together. */
export type ListenerScope = {
  /** Track a listener that is still being registered. */
  add: (listening: Promise<UnlistenFn>) => void
  /** Stop every listener, including ones whose registration has not finished yet. */
  dispose: () => void
}

/**
 * Collect host listeners for one effect. Registering is async but React cleanup is sync:
 * under StrictMode or hot reload the cleanup can run before `listen` resolves, so a plain
 * `unlisten?.()` misses it and the handler fires twice. Here a listener that resolves
 * after `dispose` is stopped as soon as it arrives.
 */
export function createListenerScope(): ListenerScope {
  let disposed = false
  const unlisteners: UnlistenFn[] = []
  return {
    add(listening) {
      void listening
        .then((unlisten) => {
          if (disposed) unlisten()
          else unlisteners.push(unlisten)
        })
        // No host (browser preview) or a failed registration: nothing to tear down.
        .catch(() => {})
    },
    dispose() {
      disposed = true
      for (const unlisten of unlisteners.splice(0)) unlisten()
    },
  }
}
