/** @vitest-environment jsdom */
import { beforeEach, describe, expect, it, vi } from "vitest"
import { render, waitFor } from "@testing-library/react"
import { renderToString } from "react-dom/server"
import type { BlueprintDetail } from "@/lib/host"

const {
  state,
  router,
  isTauri,
  getBlueprint,
  applyLoadedBlueprintDetail,
  failBlueprintDetailLoad,
  registerHostListeners,
  cleanupHostListeners,
  runStartupLoadSafe,
  tryMarkStartupHydrated,
  flushPersistImageSession,
  flushPersistToolsSession,
  tabFromPath,
  blueprintSession,
  unlistenClose,
  watchChatSession,
  unwatchChatSession,
} = await vi.hoisted(async () => {
  const { makeBlueprintDetail } = await import("@/test/fixtures")
  const state: Record<string, unknown> = {}
  const blueprintSession = {
    suppressImagePersist: false,
    detailPrefetch: null as null | { id: string; promise: Promise<unknown> },
    pendingSession: null as unknown,
  }
  return {
    state,
    router: { push: vi.fn(), replace: vi.fn() },
    isTauri: vi.fn(() => true),
    getBlueprint: vi.fn(async (id: string) =>
      makeBlueprintDetail({
        id,
        name: "BP",
        arch: "z-image",
        models: [],
        defaults: {},
        capabilities: { negative: false, loras: true },
      })
    ),
    applyLoadedBlueprintDetail: vi.fn(),
    failBlueprintDetailLoad: vi.fn(),
    registerHostListeners: vi.fn((_getStore: () => unknown) => ({})),
    cleanupHostListeners: vi.fn(),
    runStartupLoadSafe: vi.fn(async () => {}),
    tryMarkStartupHydrated: vi.fn(),
    flushPersistImageSession: vi.fn(),
    flushPersistToolsSession: vi.fn(),
    blueprintSession,
    tabFromPath: vi.fn(() => "image"),
    unlistenClose: vi.fn(),
    watchChatSession: vi.fn((_store: unknown) => unwatchChatSession),
    unwatchChatSession: vi.fn(),
  }
})

vi.mock("next/navigation", () => ({
  usePathname: () => "/image",
  useRouter: () => router,
}))
vi.mock("@/lib/host", () => ({
  isTauri: () => isTauri(),
  getBlueprint: (...a: Parameters<typeof getBlueprint>) => getBlueprint(...a),
}))
vi.mock("../store", () => ({
  useStudioStore: Object.assign(
    (sel: (s: Record<string, unknown>) => unknown) => sel(state),
    { getState: () => state }
  ),
  useStudioSelector: () => "bp1",
}))
vi.mock("../studio-tabs", () => ({
  tabFromPath: (...a: Parameters<typeof tabFromPath>) => tabFromPath(...a),
}))
vi.mock("../slices/session-persist", () => ({
  flushPersistImageSession: (
    ...a: Parameters<typeof flushPersistImageSession>
  ) => flushPersistImageSession(...a),
  flushPersistToolsSession: (
    ...a: Parameters<typeof flushPersistToolsSession>
  ) => flushPersistToolsSession(...a),
}))
vi.mock("@/lib/blueprint-session/state", () => ({
  blueprintSession,
}))
vi.mock("./bootstrap-helpers", () => ({
  applyLoadedBlueprintDetail: (
    ...a: Parameters<typeof applyLoadedBlueprintDetail>
  ) => applyLoadedBlueprintDetail(...a),
  failBlueprintDetailLoad: (...a: Parameters<typeof failBlueprintDetailLoad>) =>
    failBlueprintDetailLoad(...a),
}))
vi.mock("./host-listeners", () => ({
  registerHostListeners: (...a: Parameters<typeof registerHostListeners>) =>
    registerHostListeners(...a),
  cleanupHostListeners: (...a: Parameters<typeof cleanupHostListeners>) =>
    cleanupHostListeners(...a),
}))
vi.mock("./startup-hydrate", () => ({
  runStartupLoadSafe: (...a: Parameters<typeof runStartupLoadSafe>) =>
    runStartupLoadSafe(...a),
  tryMarkStartupHydrated: (...a: Parameters<typeof tryMarkStartupHydrated>) =>
    tryMarkStartupHydrated(...a),
}))
vi.mock("./close-flush", () => ({
  registerCloseFlush: () => unlistenClose,
}))
vi.mock("../slices/chat-session-persist", () => ({
  watchChatSession: (...a: Parameters<typeof watchChatSession>) =>
    watchChatSession(...a),
}))

import { StudioBootstrap } from "./studio-bootstrap"
import { bindStudioRouter, pushStudioPath } from "../studio-router"
import { makeBlueprintDetail } from "@/test/fixtures"

describe("StudioBootstrap", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    isTauri.mockReturnValue(true)
    tabFromPath.mockReturnValue("image")
    Object.assign(state, {
      selectedGalleryId: "gone",
      gallery: [{ id: "kept", path: "/a.png" }],
      galleryLoaded: true,
      detailReloadToken: 0,
      sessionLoaded: true,
      setDetailLoad: vi.fn(),
      setDesktop: vi.fn(),
      followRoute: vi.fn(),
      setSelectedGalleryId: vi.fn(),
      setStartupHydrated: vi.fn(),
      refreshProviderTokenStatus: vi.fn(async () => {}),
      setHfToken: vi.fn(),
      setHfTokenDirty: vi.fn(),
      setCivitaiToken: vi.fn(),
      setCivitaiTokenDirty: vi.fn(),
    })
    blueprintSession.suppressImagePersist = false
    blueprintSession.detailPrefetch = null
    bindStudioRouter(null)
  })

  it("hydrates, syncs tab, loads blueprint, settings refresh", async () => {
    const { unmount } = render(
      <StudioBootstrap>
        <span>ok</span>
      </StudioBootstrap>
    )
    await waitFor(() => expect(registerHostListeners).toHaveBeenCalled())
    const getStore = registerHostListeners.mock.calls[0]?.[0] as
      (() => typeof state) | undefined
    expect(getStore?.()).toBe(state)
    expect(runStartupLoadSafe).toHaveBeenCalled()
    // The route sets the tab, and with it the titlebar's mode.
    expect(state.followRoute).toHaveBeenCalledWith("image", "/image")
    expect(applyLoadedBlueprintDetail).toHaveBeenCalled()
    expect(state.setSelectedGalleryId).toHaveBeenCalledWith(null)

    // Store actions change page through the router the bootstrap handed them.
    pushStudioPath("/tools")
    expect(router.push).toHaveBeenCalledWith("/tools")

    tabFromPath.mockReturnValue("settings")
    unmount()
    // Unmounted, it lets go of the router.
    router.push.mockClear()
    pushStudioPath("/video")
    expect(router.push).not.toHaveBeenCalled()
    render(
      <StudioBootstrap>
        <span>ok</span>
      </StudioBootstrap>
    )
    await waitFor(() =>
      expect(state.refreshProviderTokenStatus).toHaveBeenCalled()
    )

    blueprintSession.detailPrefetch = {
      id: "bp1",
      promise: Promise.resolve({ id: "bp1", name: "P" }),
    }
    unmount()
    render(
      <StudioBootstrap>
        <span>pref</span>
      </StudioBootstrap>
    )
    await waitFor(() => expect(applyLoadedBlueprintDetail).toHaveBeenCalled())

    getBlueprint.mockRejectedValueOnce(new Error("detail fail"))
    unmount()
    // force non-prefetch path
    blueprintSession.detailPrefetch = null
    render(
      <StudioBootstrap>
        <span>err</span>
      </StudioBootstrap>
    )
    expect(state.setDetailLoad).toHaveBeenCalledWith({
      id: "bp1",
      status: "loading",
    })
    await waitFor(() =>
      expect(failBlueprintDetailLoad).toHaveBeenCalledWith(
        "bp1",
        new Error("detail fail")
      )
    )

    isTauri.mockReturnValue(false)
    unmount()
    render(
      <StudioBootstrap>
        <span>web</span>
      </StudioBootstrap>
    )
    await waitFor(() =>
      expect(state.setStartupHydrated).toHaveBeenCalledWith(true)
    )
    expect(cleanupHostListeners).toHaveBeenCalled()
    expect(unlistenClose).toHaveBeenCalled()
    // The Chat session was watched while the desktop app ran, and no longer is.
    expect(watchChatSession).toHaveBeenCalled()
    expect(unwatchChatSession).toHaveBeenCalled()
  })

  it("loads no Blueprint detail until the saved session is loaded", async () => {
    state.sessionLoaded = false
    const { rerender } = render(
      <StudioBootstrap>
        <span>wait</span>
      </StudioBootstrap>
    )
    await waitFor(() => expect(runStartupLoadSafe).toHaveBeenCalled())
    expect(getBlueprint).not.toHaveBeenCalled()
    expect(applyLoadedBlueprintDetail).not.toHaveBeenCalled()

    state.sessionLoaded = true
    rerender(
      <StudioBootstrap>
        <span>go</span>
      </StudioBootstrap>
    )
    await waitFor(() => expect(applyLoadedBlueprintDetail).toHaveBeenCalled())
  })

  it("saves the Tools route when it mounts", () => {
    render(
      <StudioBootstrap>
        <span>tools</span>
      </StudioBootstrap>
    )
    expect(flushPersistToolsSession).toHaveBeenCalledTimes(1)
  })

  it("drops a selected image only once the gallery has loaded without it", () => {
    Object.assign(state, {
      selectedGalleryId: "gone",
      galleryLoaded: false,
      gallery: [],
    })
    const { rerender } = render(
      <StudioBootstrap>
        <span>loading</span>
      </StudioBootstrap>
    )
    expect(state.setSelectedGalleryId).not.toHaveBeenCalled()

    // Loaded, and the selected image is still there: kept.
    Object.assign(state, {
      selectedGalleryId: "keep",
      galleryLoaded: true,
      gallery: [{ id: "keep", path: "/k.png" }],
    })
    rerender(
      <StudioBootstrap>
        <span>kept</span>
      </StudioBootstrap>
    )
    expect(state.setSelectedGalleryId).not.toHaveBeenCalled()
    expect(flushPersistImageSession).not.toHaveBeenCalled()

    // Deleted: the selection goes, and the session saves at once.
    Object.assign(state, { gallery: [{ id: "other", path: "/o.png" }] })
    rerender(
      <StudioBootstrap>
        <span>gone</span>
      </StudioBootstrap>
    )
    expect(state.setSelectedGalleryId).toHaveBeenCalledWith(null)
    expect(flushPersistImageSession).toHaveBeenCalledTimes(1)
  })

  it("ignores a Blueprint detail that arrives after it unmounts", async () => {
    let resolveDetail: (v: BlueprintDetail) => void = () => {}
    getBlueprint.mockReturnValueOnce(
      new Promise((r) => {
        resolveDetail = r
      })
    )
    const { unmount } = render(
      <StudioBootstrap>
        <span>cancel-detail</span>
      </StudioBootstrap>
    )
    expect(getBlueprint).toHaveBeenCalledWith("bp1")
    unmount()
    resolveDetail(makeBlueprintDetail({ id: "bp1" }))
    await new Promise((r) => setTimeout(r, 0))
    expect(applyLoadedBlueprintDetail).not.toHaveBeenCalled()
  })

  it("ignores a Blueprint detail failure that arrives after it unmounts", async () => {
    let rejectDetail: (e: unknown) => void = () => {}
    getBlueprint.mockReturnValueOnce(
      new Promise((_, reject) => {
        rejectDetail = reject
      })
    )
    const { unmount } = render(
      <StudioBootstrap>
        <span>cancel-error</span>
      </StudioBootstrap>
    )
    unmount()
    rejectDetail(new Error("late"))
    await new Promise((r) => setTimeout(r, 0))
    expect(failBlueprintDetailLoad).not.toHaveBeenCalled()
  })

  it("hands a detail failure that isn't an Error on as it is", async () => {
    getBlueprint.mockRejectedValueOnce("plain-fail")
    render(
      <StudioBootstrap>
        <span>err-str</span>
      </StudioBootstrap>
    )
    await waitFor(() =>
      expect(failBlueprintDetailLoad).toHaveBeenCalledWith("bp1", "plain-fail")
    )
  })

  it("opening Settings checks the tokens again and clears what was typed", async () => {
    tabFromPath.mockReturnValue("settings")
    render(
      <StudioBootstrap>
        <span>settings</span>
      </StudioBootstrap>
    )
    await waitFor(() => expect(state.setHfToken).toHaveBeenCalledWith(""))
    expect(state.refreshProviderTokenStatus).toHaveBeenCalledTimes(1)
    expect(state.setHfTokenDirty).toHaveBeenCalledWith(false)
    expect(state.setCivitaiToken).toHaveBeenCalledWith("")
    expect(state.setCivitaiTokenDirty).toHaveBeenCalledWith(false)
  })

  it("leaves the token fields alone when Settings closes before the check answers", async () => {
    tabFromPath.mockReturnValue("settings")
    let answer: () => void = () => {}
    state.refreshProviderTokenStatus = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          answer = resolve
        })
    )
    const { unmount } = render(
      <StudioBootstrap>
        <span>cancel-settings</span>
      </StudioBootstrap>
    )
    unmount()
    answer()
    await new Promise((r) => setTimeout(r, 0))
    expect(state.setHfToken).not.toHaveBeenCalled()
    expect(state.setCivitaiToken).not.toHaveBeenCalled()
  })

  it("renders server snapshot for desktop gate", () => {
    isTauri.mockReturnValue(false)
    expect(
      renderToString(
        <StudioBootstrap>
          <span>ssr</span>
        </StudioBootstrap>
      )
    ).toContain("ssr")
  })
})
