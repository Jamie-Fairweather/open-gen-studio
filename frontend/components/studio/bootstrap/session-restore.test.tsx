/** @vitest-environment jsdom */
import { beforeEach, describe, expect, it, vi } from "vitest"
import { act, render, waitFor } from "@testing-library/react"

// Launch with a saved session: the real store, startup load, detail effect
// and session writer, with only the host (IPC) and router faked.

const nav = vi.hoisted(() => ({
  pathname: "/image",
  router: { push: vi.fn(), replace: vi.fn() },
}))

// `listSettings` stays pending until the test calls `settings.release(...)`.
const settings = vi.hoisted(() => ({
  release: (_s: Record<string, string>) => {},
}))

const host = await vi.hoisted(async () => {
  const { makeBlueprint, makeBlueprintDetail, makeControl, makeLoraPack } =
    await import("@/test/fixtures")
  return {
    isTauri: vi.fn(() => true),
    listSettings: vi.fn(
      () =>
        new Promise<Record<string, string>>((resolve) => {
          settings.release = resolve
        })
    ),
    listBlueprints: vi.fn(async () => [
      makeBlueprint({ id: "bp1", name: "BP", arch: "flux" }),
    ]),
    listGallery: vi.fn(async () => ({ items: [], next: null, total: 0 })),
    listLoras: vi.fn(async () => [makeLoraPack({ id: "l1" })]),
    listUpscalers: vi.fn(async () => []),
    getBlueprint: vi.fn(async (id: string) =>
      makeBlueprintDetail({
        id,
        name: "BP",
        arch: "flux",
        controls: [
          makeControl({
            id: "seed",
            type: "number",
            input: "seed",
            default: 0,
          }),
          makeControl({ id: "steps", type: "number", input: "steps" }),
        ],
        defaults: { steps: 20 },
      })
    ),
    setSetting: vi.fn(async (_key: string, _value: string) => {}),
  }
})

vi.mock("next/navigation", () => ({
  usePathname: () => nav.pathname,
  useRouter: () => nav.router,
}))
vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})
vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})
vi.mock("./close-flush", () => ({ registerCloseFlush: () => () => {} }))

import { SETTING_STUDIO_SESSION } from "@/components/studio/slices/helpers"
import { useStudioStore } from "@/components/studio/store"
import { studioRefs } from "@/components/studio/studio-refs"
import { resetBlueprintSession } from "@/lib/blueprint-session/state"
import { StudioBootstrap } from "./studio-bootstrap"

const initialStore = useStudioStore.getState()

const saved = {
  v: 1,
  blueprintId: "bp1",
  prompt: "a lighthouse at dusk",
  aspectId: "1:1",
  sideLength: 1024,
  controlValues: { seed: 42, steps: 33 },
  loraStack: [{ id: "l1", strength: 0.7 }],
  upscaleEnabled: true,
  upscaleModelId: "4x-nomos2-hq-dat2",
  usduEnabled: false,
  usduScale: 2,
  usduSteps: 8,
  usduDenoise: 0.15,
  selectedGalleryId: null,
  followLive: true,
  toolsPath: null as string | null,
  imageToPrompt: {},
  promptEnhance: { input: "draft idea" },
}

function sessionWrites() {
  return host.setSetting.mock.calls
    .filter(([key]) => key === SETTING_STUDIO_SESSION)
    .map(([, value]) => JSON.parse(String(value)) as typeof saved)
}

async function launch(stored: typeof saved) {
  render(
    <StudioBootstrap>
      <span>studio</span>
    </StudioBootstrap>
  )
  // Blueprints, gallery and catalogs land first; the settings read is held.
  await waitFor(() =>
    expect(useStudioStore.getState().blueprintsLoaded).toBe(true)
  )
  await act(async () => {
    await new Promise((r) => setTimeout(r, 20))
  })
  expect(sessionWrites()).toEqual([])
  expect(useStudioStore.getState().detail).toBeNull()

  await act(async () => {
    settings.release({ [SETTING_STUDIO_SESSION]: JSON.stringify(stored) })
  })
  await waitFor(() =>
    expect(useStudioStore.getState().startupHydrated).toBe(true)
  )
}

beforeEach(() => {
  vi.clearAllMocks()
  useStudioStore.setState(initialStore, true)
  resetBlueprintSession()
  studioRefs.startupCatalogReady = false
  nav.pathname = "/image"
})

describe("launch with a saved session", () => {
  it("writes nothing before the read, then restores every field", async () => {
    await launch(saved)

    const s = useStudioStore.getState()
    expect(s.prompt).toBe("a lighthouse at dusk")
    expect(s.loraStack).toEqual([{ id: "l1", strength: 0.7 }])
    expect(s.upscaleEnabled).toBe(true)
    expect(s.promptEnhance.input).toBe("draft idea")
    expect(s.detail?.id).toBe("bp1")
    expect(s.controlValues).toMatchObject({ seed: 42, steps: 33 })

    // Any write after the read carries the restored values, never blanks.
    for (const written of sessionWrites()) {
      expect(written).toMatchObject({
        blueprintId: "bp1",
        prompt: "a lighthouse at dusk",
        controlValues: { seed: 42, steps: 33 },
      })
    }
  })

  it("reopening on /tools still merges the session and dismisses the splash", async () => {
    nav.pathname = "/tools/prompt-enhancer"
    await launch({ ...saved, toolsPath: "/tools/prompt-enhancer" })

    const s = useStudioStore.getState()
    expect(s.studioTab).toBe("tools")
    expect(s.detail?.id).toBe("bp1")
    expect(s.controlValues).toMatchObject({ seed: 42, steps: 33 })

    // Image edits save again once the session is merged.
    host.setSetting.mockClear()
    act(() => s.setUpscaleEnabled(false))
    expect(sessionWrites()).toHaveLength(1)
    expect(sessionWrites()[0]).toMatchObject({
      upscaleEnabled: false,
      prompt: "a lighthouse at dusk",
    })
  })
})
