"use client"

import {
  useEffect,
  useLayoutEffect,
  useSyncExternalStore,
  type ReactNode,
} from "react"
import { usePathname, useRouter } from "next/navigation"
import { getBlueprint, isTauri } from "@/lib/host"
import {
  flushPersistImageSession,
  flushPersistToolsSession,
} from "@/components/studio/slices/session-persist"
import { blueprintSession } from "@/lib/blueprint-session/state"
import { selectActiveSelectedId } from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { bindStudioRouter } from "@/components/studio/studio-router"
import { tabFromPath } from "@/components/studio/studio-tabs"
import {
  applyLoadedBlueprintDetail,
  failBlueprintDetailLoad,
} from "@/components/studio/bootstrap/bootstrap-helpers"
import { registerCloseFlush } from "@/components/studio/bootstrap/close-flush"
import { watchChatSession } from "@/components/studio/slices/chat-session-persist"
import {
  cleanupHostListeners,
  registerHostListeners,
} from "@/components/studio/bootstrap/host-listeners"
import { runStartupLoadSafe } from "@/components/studio/bootstrap/startup-hydrate"
import { scheduleLaunchUpdateCheck } from "@/lib/updater"

const subscribeNoop = () => () => {}

/**
 * Mounts once under the studio layout: hands store actions the Next router,
 * hydrates host data, and keeps store in sync with Tauri events.
 */
export function StudioBootstrap({ children }: { children: ReactNode }) {
  const desktop = useSyncExternalStore(subscribeNoop, isTauri, () => true)
  const pathname = usePathname()
  const router = useRouter()
  const studioTab = tabFromPath(pathname)

  useEffect(() => {
    useStudioStore.getState().setDesktop(desktop)
  }, [desktop])

  // Sync before paint so tab-scoped selectors (and the titlebar's mode) don't lag a
  // frame behind the route.
  useLayoutEffect(() => {
    useStudioStore.getState().followRoute(studioTab, pathname)
  }, [studioTab, pathname])

  // Persist toolsPath as current route when entering/leaving /tools. A no-op
  // until the saved session is loaded, so mount cannot overwrite it.
  useEffect(() => {
    flushPersistToolsSession()
  }, [pathname])

  useEffect(() => {
    bindStudioRouter(router)
    return () => bindStudioRouter(null)
  }, [router])

  // Drop selection only when the item is gone entirely. Keep it across
  // image/video/audio (and tools/settings) so returning to a tab restores it;
  // tab-scoped UI already ignores off-tab ids.
  const selectedGalleryId = useStudioStore((s) => s.selectedGalleryId)
  const gallery = useStudioStore((s) => s.gallery)
  const galleryLoaded = useStudioStore((s) => s.galleryLoaded)
  useEffect(() => {
    if (!galleryLoaded || selectedGalleryId == null) return
    if (!gallery.some((item) => item.id === selectedGalleryId)) {
      useStudioStore.getState().setSelectedGalleryId(null)
      flushPersistImageSession()
    }
  }, [selectedGalleryId, gallery, galleryLoaded])

  // Load blueprint detail when selection changes (or picker re-selects).
  // Waits for the saved session: a detail applied before it is read would
  // never merge the session's controls. `detailLoad` holds Generate until
  // the detail lands; a failure goes back to the loaded Blueprint.
  const activeSelectedId = useStudioSelector(selectActiveSelectedId)
  const detailReloadToken = useStudioStore((s) => s.detailReloadToken)
  const sessionLoaded = useStudioStore((s) => s.sessionLoaded)

  useEffect(() => {
    if (!sessionLoaded || !activeSelectedId || !isTauri()) return
    let cancelled = false
    useStudioStore
      .getState()
      .setDetailLoad({ id: activeSelectedId, status: "loading" })
    const prefetch = blueprintSession.detailPrefetch
    const detailPromise =
      prefetch?.id === activeSelectedId
        ? prefetch.promise
        : getBlueprint(activeSelectedId)
    if (prefetch?.id === activeSelectedId) {
      blueprintSession.detailPrefetch = null
    }
    void detailPromise
      .then((d) => {
        if (cancelled) return
        applyLoadedBlueprintDetail(d)
      })
      .catch((e: unknown) => {
        if (!cancelled) failBlueprintDetailLoad(activeSelectedId, e)
      })
    return () => {
      cancelled = true
    }
  }, [activeSelectedId, desktop, detailReloadToken, sessionLoaded])

  // Settings page: refresh token status when opened (secrets never leave Rust).
  useEffect(() => {
    if (studioTab !== "settings" || !isTauri()) return
    let cancelled = false
    useStudioStore
      .getState()
      .refreshProviderTokenStatus()
      .then(() => {
        if (cancelled) return
        const store = useStudioStore.getState()
        store.setHfToken("")
        store.setHfTokenDirty(false)
        store.setCivitaiToken("")
        store.setCivitaiTokenDirty(false)
      })
      // refreshProviderTokenStatus shows its own failure.
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [studioTab])

  // Tauri event listeners + initial load.
  useEffect(() => {
    // `desktop` is true during SSR/hydrate (getServerSnapshot); only talk to
    // the host once Tauri IPC is actually present.
    if (!isTauri()) {
      useStudioStore.getState().setStartupHydrated(true)
      return
    }

    const getStore = () => useStudioStore.getState()
    const handles = registerHostListeners(getStore)
    const unlistenClose = registerCloseFlush()
    // Saves nothing until startup has read the saved Chat session.
    const unwatchChatSession = watchChatSession(useStudioStore)
    let disposed = false
    let stopUpdateCheck = () => {}
    const startUpdateCheck = () => {
      if (!disposed) stopUpdateCheck = scheduleLaunchUpdateCheck()
    }
    // runStartupLoadSafe shows its own failure and still lets the app start.
    // Either way, the launch update check waits until startup has settled.
    runStartupLoadSafe(router, getStore).then(
      startUpdateCheck,
      startUpdateCheck
    )

    return () => {
      disposed = true
      stopUpdateCheck()
      cleanupHostListeners(handles)
      unlistenClose()
      unwatchChatSession()
    }
  }, [desktop, router])

  return children
}
