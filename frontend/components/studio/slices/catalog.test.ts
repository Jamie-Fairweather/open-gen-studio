import { beforeEach, describe, expect, it, vi } from "vitest"
import { blueprintSession } from "@/lib/blueprint-session/state"
import { studioRefs } from "../studio-refs"

const host = await vi.hoisted(async () => {
  const { makeBlueprint } = await import("@/test/fixtures")
  return {
    setSetting: vi.fn(async () => {}),
    listBlueprints: vi.fn(async () => [makeBlueprint({ id: "bp1" })]),
    listLoras: vi.fn(async () => []),
    deleteUserLora: vi.fn(async () => ({
      removed: 0,
      kept: 0,
      skipped: 0,
      failed: [],
    })),
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

import { notifyHostError } from "@/lib/host-error"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeBlueprint } from "@/test/fixtures"

beforeEach(() => {
  vi.clearAllMocks()
  blueprintSession.preferredBlueprintId = null
  blueprintSession.forceDefaultsId = null
  blueprintSession.controlValuesByBlueprintId = {}
  blueprintSession.pendingSession = null
  studioRefs.pushPath = vi.fn()
})

describe("createCatalogSlice", () => {
  it("selects, refreshes, setters, and openCreatorEdit", async () => {
    const store = createTestStudioStore()
    const s = store.getState()

    blueprintSession.controlValuesByBlueprintId.bp1 = { steps: 40 }
    blueprintSession.pendingSession = { v: 1 } as never
    s.selectBlueprint("bp1")
    expect(store.getState().selectedId).toBe("bp1")
    expect(store.getState().detailReloadToken).toBe(1)
    expect(blueprintSession.preferredBlueprintId).toBe("bp1")
    expect(blueprintSession.forceDefaultsId).toBe("bp1")
    expect(blueprintSession.pendingSession).toBeNull()
    expect(blueprintSession.controlValuesByBlueprintId.bp1).toBeUndefined()
    expect(host.setSetting).toHaveBeenCalled()
    host.setSetting.mockRejectedValueOnce(new Error("x"))
    s.selectBlueprint("bp2")
    expect(store.getState().detailReloadToken).toBe(2)

    await s.refreshBlueprints()
    expect(store.getState().blueprints).toEqual([makeBlueprint({ id: "bp1" })])
    host.listBlueprints.mockRejectedValueOnce(new Error("boom"))
    await s.refreshBlueprints()
    await vi.waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        "boom",
        "Couldn't load Blueprints"
      )
    )
    host.listBlueprints.mockRejectedValueOnce("plain")
    await s.refreshBlueprints()
    await vi.waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        "plain",
        "Couldn't load Blueprints"
      )
    )

    s.setBlueprints([{ id: "a" } as never])
    s.setSelectedId("x")
    s.setLoraPacks([{ id: "l1" } as never])
    expect(studioRefs.loraPacks).toEqual([{ id: "l1" }])
    s.setDetail({ id: "d" } as never)
    s.setBlueprintsLoaded(true)
    s.setUpscaleModels([{ id: "u" } as never])
    s.setUsduReady(true)
    s.setSizesProbing(true)
    expect(store.getState()).toMatchObject({
      selectedId: "x",
      blueprintsLoaded: true,
      usduReady: true,
      sizesProbing: true,
    })

    s.openCreatorEdit("edit1")
    expect(store.getState().editBlueprintId).toBe("edit1")
    expect(studioRefs.pushPath).toHaveBeenCalledWith("/creator?edit=edit1")

    expect(s.listLoras).toBe(host.listLoras)
    expect(s.deleteUserLora).toBe(host.deleteUserLora)
    expect(typeof s.isInstalled).toBe("function")
  })
  it("reloadBlueprints keeps the load error for the caller, without a toast", async () => {
    const store = createTestStudioStore()
    const s = store.getState()

    host.listBlueprints.mockRejectedValueOnce(new Error("catalog unreadable"))
    await expect(s.reloadBlueprints()).resolves.toBe(false)
    expect(store.getState().blueprintsError).toBe("catalog unreadable")
    expect(notifyHostError).not.toHaveBeenCalled()

    await expect(s.reloadBlueprints()).resolves.toBe(true)
    expect(store.getState()).toMatchObject({
      blueprints: [{ id: "bp1" }],
      blueprintsLoaded: true,
      blueprintsError: null,
    })

    s.setBlueprintsError("x")
    expect(store.getState().blueprintsError).toBe("x")
  })
})
