import { beforeEach, describe, expect, it, vi } from "vitest"
import type {
  Blueprint,
  BlueprintDetail,
  LoraPack,
  StudioTab,
} from "@/lib/host"
import { blueprintSession } from "@/lib/blueprint-session/state"
import type { DetailLoad } from "@/components/studio/slices/catalog"
import type { StudioSessionV1 } from "@/components/studio/slices/session-persist"
import { makeBlueprint, makeLoraPack } from "@/test/fixtures"

// The size setters write through, as the store's do: the size fallbacks read it back.
const setAspectId = vi.fn((next: string) => {
  state.aspectId = next
})
const setSideLength = vi.fn((next: number) => {
  state.sideLength = next
})
const setDetail = vi.fn()
const setControlValues = vi.fn()
const setPrompt = vi.fn()
const setLoraStack = vi.fn()
const setUpscaleEnabled = vi.fn()
const setUpscaleModelId = vi.fn()
const setUsduEnabled = vi.fn()
const setUsduScale = vi.fn()
const setUsduSteps = vi.fn()
const setUsduDenoise = vi.fn()
const setStartupHydrated = vi.fn()
const setDetailLoad = vi.fn()
const setSelectedId = vi.fn()

const host = vi.hoisted(() => ({ setSetting: vi.fn(async () => {}) }))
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

const state = {
  detail: null as BlueprintDetail | null,
  detailLoad: null as DetailLoad | null,
  blueprints: [] as Blueprint[],
  studioTab: "image" as StudioTab,
  setDetailLoad,
  setSelectedId,
  controlValues: {} as Record<string, unknown>,
  aspectId: "1:1",
  sideLength: 1024,
  loraPacks: [] as LoraPack[],
  startupHydrated: false,
  blueprintsLoaded: true,
  galleryLoaded: true,
  setAspectId,
  setSideLength,
  setDetail,
  setControlValues,
  setPrompt,
  setLoraStack,
  setUpscaleEnabled,
  setUpscaleModelId,
  setUsduEnabled,
  setUsduScale,
  setUsduSteps,
  setUsduDenoise,
  setStartupHydrated,
}

vi.mock("@/components/studio/store", () => ({
  useStudioStore: {
    getState: () => state,
  },
}))

vi.mock(
  "@/components/studio/slices/session-persist",
  async (importOriginal) => {
    const actual =
      await importOriginal<
        typeof import("@/components/studio/slices/session-persist")
      >()
    return {
      ...actual,
      flushPersistSession: vi.fn(),
      flushPersistImageSession: vi.fn(),
    }
  }
)

import { notifyHostError } from "@/lib/host-error"
import {
  applyLoadedBlueprintDetail,
  applySyncedSizeFromValues,
  defaultsFromBlueprintDetail,
  failBlueprintDetailLoad,
} from "./bootstrap-helpers"
import { setStartupCatalogReady } from "./startup-hydrate"

function detail(partial: Partial<BlueprintDetail> = {}): BlueprintDetail {
  return {
    id: "bp1",
    name: "BP",
    category: "image",
    description: "",
    source: "official",
    runtime: "comfy",
    minimumVramGb: null,
    modelCount: 1,
    modelsReady: 1,
    arch: "flux",
    controls: [
      {
        id: "width",
        type: "number",
        nodeId: "1",
        input: "width",
        default: 1024,
      },
      {
        id: "height",
        type: "number",
        nodeId: "1",
        input: "height",
        default: 1024,
      },
      { id: "seed", type: "number", nodeId: "1", input: "seed", default: 0 },
    ],
    ...partial,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  state.detail = null
  state.detailLoad = null
  state.blueprints = []
  state.studioTab = "image"
  state.controlValues = {}
  state.loraPacks = []
  state.startupHydrated = false
  blueprintSession.preferredBlueprintId = null
  blueprintSession.pendingRecipe = null
  blueprintSession.pendingSession = null
  blueprintSession.controlValuesByBlueprintId = {}
  blueprintSession.forceDefaultsId = null
  state.aspectId = "1:1"
  state.sideLength = 1024
  state.loraPacks = []
  blueprintSession.suppressImagePersist = true
  setStartupCatalogReady(true)
})

describe("applySyncedSizeFromValues", () => {
  it("syncs aspect/side into the store or returns null", () => {
    expect(applySyncedSizeFromValues(state as never, { width: "x" })).toBeNull()
    expect(setAspectId).not.toHaveBeenCalled()
    const synced = applySyncedSizeFromValues(state as never, {
      width: 1920,
      height: 1080,
    })
    expect(synced).toEqual({ width: 1920, height: 1080 })
    expect(state.aspectId).toBe("16:9")
    expect(setAspectId).toHaveBeenCalledWith("16:9")
  })
})

describe("applyLoadedBlueprintDetail", () => {
  it("clamps reused values to the Blueprint's ranges before storing them", () => {
    blueprintSession.pendingRecipe = {
      batch: null,
      sourceId: null,
      backgroundRemoved: false,
      blueprintId: "bp1",
      blueprintName: "BP",
      category: "image",
      runtime: "comfy",
      prompt: "",
      values: { seed: -4, cfg: 0.8, steps: "", width: 1024, height: 1024 },
    }
    applyLoadedBlueprintDetail(
      detail({
        controls: [
          ...detail().controls.slice(0, 2),
          {
            id: "seed",
            type: "number",
            nodeId: "",
            input: "",
            default: 0,
            min: 0,
            max: Number.MAX_SAFE_INTEGER,
            step: 1,
            integer: true,
          },
          {
            id: "cfg",
            type: "number",
            nodeId: "",
            input: "",
            default: 7,
            min: 1,
            max: 20,
            step: 0.1,
          },
          {
            id: "steps",
            type: "number",
            nodeId: "",
            input: "",
            default: 28,
            min: 1,
            max: 56,
            step: 1,
            integer: true,
          },
        ],
      })
    )
    expect(setControlValues).toHaveBeenLastCalledWith(
      expect.objectContaining({ seed: 0, cfg: 1, steps: 28 })
    )
  })

  it("applies defaults, recipe reuse, session, stash, and same-id reload", () => {
    applyLoadedBlueprintDetail(detail())
    expect(setDetail).toHaveBeenCalled()
    expect(setControlValues).toHaveBeenCalledWith(
      expect.objectContaining({ width: 1024, height: 1024, seed: 0 })
    )

    blueprintSession.pendingRecipe = {
      batch: null,
      sourceId: null,
      backgroundRemoved: false,
      blueprintId: "bp1",
      blueprintName: "BP",
      category: "image",
      runtime: "comfy",
      prompt: "reuse me",
      values: {
        seed: 42,
        width: 768,
        height: 768,
        upscale: { modelId: "m", usdu: false },
        loras: [
          { id: "kept", strength: 0.5 },
          { id: "cinematic-shot", strength: 1 },
        ],
      },
    }
    state.loraPacks = [makeLoraPack({ id: "kept" })]
    applyLoadedBlueprintDetail(detail())
    expect(setPrompt).toHaveBeenCalledWith("reuse me")
    expect(setUpscaleEnabled).toHaveBeenCalledWith(true)
    // A LoRA whose pack is gone (an update retired it) is left out of the stack.
    expect(setLoraStack).toHaveBeenCalledWith([{ id: "kept", strength: 0.5 }])

    const session: StudioSessionV1 = {
      v: 1,
      blueprintId: "bp2",
      prompt: "s",
      aspectId: "16:9",
      sideLength: 1024,
      controlValues: { seed: 9 },
      loraStack: [],
      upscaleEnabled: false,
      upscaleModelId: "x",
      usduEnabled: false,
      usduScale: 2,
      usduSteps: 12,
      usduDenoise: 0.2,
      selectedGalleryId: null,
      followLive: true,
      batchCount: 1,
      startImage: null,
      varyStrength: 0.6,
      editMode: false,
      layoutBoxes: [],
      toolsPath: null,
      imageToPrompt: {
        imagePaths: [],
        imageMode: "common",
        format: "general",
        target: "auto",
        result: "",
        negative: null,
        fields: null,
        galleryOpen: false,
        thinking: false,
        jobId: null,
      },
      promptEnhance: {
        input: "",
        result: "",
        negative: null,
        target: "auto",
        mode: "expand",
        styleLook: "cinematic",
        thinking: false,
        jobId: null,
      },
    }
    blueprintSession.pendingSession = session
    applyLoadedBlueprintDetail(detail({ id: "bp2" }))
    expect(setAspectId).toHaveBeenCalledWith("16:9")
    expect(setControlValues).toHaveBeenCalledWith(
      expect.objectContaining({ seed: 9 })
    )

    state.detail = detail({ id: "bp3" })
    state.controlValues = { seed: 11, width: 512, height: 512 }
    applyLoadedBlueprintDetail(detail({ id: "bp3" }))
    expect(setControlValues).toHaveBeenCalledWith(
      expect.objectContaining({ seed: 11 })
    )

    blueprintSession.controlValuesByBlueprintId.bp4 = { seed: 77 }
    state.detail = detail({ id: "other" })
    applyLoadedBlueprintDetail(detail({ id: "bp4" }))
    expect(blueprintSession.controlValuesByBlueprintId.other).toEqual(
      state.controlValues
    )
    expect(setControlValues).toHaveBeenCalledWith(
      expect.objectContaining({ seed: 77 })
    )

    applyLoadedBlueprintDetail(
      detail({
        id: "nosize",
        controls: [
          {
            id: "seed",
            type: "number",
            nodeId: "1",
            input: "seed",
            default: 1,
          },
        ],
      })
    )
    expect(setControlValues).toHaveBeenCalledWith({ seed: 1 })

    // restoredControls + non-finite size → session aspect path (lines 68-74).
    // Legacy session (no blueprintId) restores onto whichever detail loads.
    blueprintSession.pendingSession = {
      ...session,
      blueprintId: null,
      aspectId: "4:3",
      sideLength: 0,
      controlValues: {},
    }
    applyLoadedBlueprintDetail(
      detail({
        id: "size-session",
        controls: [
          { id: "width", type: "number", nodeId: "1", input: "width" },
          { id: "height", type: "number", nodeId: "1", input: "height" },
        ],
      })
    )
    expect(setControlValues).toHaveBeenCalledWith(
      expect.objectContaining({
        width: expect.any(Number),
        height: expect.any(Number),
      })
    )

    // restoredControls + non-finite size + no session → the store's current size
    blueprintSession.controlValuesByBlueprintId["size-refs"] = {}
    state.aspectId = "1:1"
    state.sideLength = 0
    state.detail = detail({ id: "other2" })
    applyLoadedBlueprintDetail(
      detail({
        id: "size-refs",
        controls: [
          { id: "width", type: "number", nodeId: "1", input: "width" },
          { id: "height", type: "number", nodeId: "1", input: "height" },
        ],
      })
    )
    expect(setControlValues).toHaveBeenCalledWith(
      expect.objectContaining({ width: 1024, height: 1024 })
    )

    // !restoredControls path uses the store's sideLength || SIDE_LENGTH_DEFAULT
    blueprintSession.pendingRecipe = null
    blueprintSession.pendingSession = null
    blueprintSession.controlValuesByBlueprintId = {}
    state.aspectId = "1:1"
    state.sideLength = 0
    state.detail = null
    applyLoadedBlueprintDetail(
      detail({
        id: "fresh-size",
        controls: [
          { id: "width", type: "number", nodeId: "1", input: "width" },
          { id: "height", type: "number", nodeId: "1", input: "height" },
        ],
      })
    )
    expect(setControlValues).toHaveBeenCalledWith(
      expect.objectContaining({ width: 1024, height: 1024 })
    )
  })

  it("merges pack defaults for steps/cfg and honors a forced pick", () => {
    const withSampling = detail({
      id: "krea",
      defaults: { steps: 8, cfg: 1, clipType: "krea2" },
      controls: [
        {
          id: "steps",
          type: "number",
          nodeId: "1",
          input: "steps",
          default: 26,
        },
        { id: "cfg", type: "number", nodeId: "1", input: "cfg", default: 4 },
        { id: "seed", type: "number", nodeId: "1", input: "seed", default: 0 },
      ],
    })
    // Pack defaults override per-control fallbacks (Krea turbo vs Chroma-like).
    expect(defaultsFromBlueprintDetail(withSampling)).toEqual({
      steps: 8,
      cfg: 1,
      seed: 0,
    })

    blueprintSession.controlValuesByBlueprintId.krea = {
      steps: 40,
      cfg: 7,
      seed: 9,
    }
    state.detail = detail({ id: "other" })
    state.controlValues = { seed: 1 }
    blueprintSession.forceDefaultsId = "krea"
    applyLoadedBlueprintDetail(withSampling)
    expect(blueprintSession.forceDefaultsId).toBeNull()
    expect(setControlValues).toHaveBeenCalledWith(
      expect.objectContaining({ steps: 8, cfg: 1, seed: 0 })
    )
  })

  it("a forced pick beats a pending session's stale steps/CFG", () => {
    const withSampling = detail({
      id: "krea2-turbo",
      defaults: { steps: 8, cfg: 1 },
      controls: [
        {
          id: "steps",
          type: "number",
          nodeId: "1",
          input: "steps",
          default: 8,
        },
        { id: "cfg", type: "number", nodeId: "1", input: "cfg", default: 1 },
        { id: "seed", type: "number", nodeId: "1", input: "seed", default: 0 },
      ],
    })
    blueprintSession.pendingSession = {
      v: 1,
      blueprintId: "krea2-turbo",
      prompt: "",
      aspectId: "1:1",
      sideLength: 1024,
      // Bootstrap often loaded another pack first (e.g. Chroma 26/4).
      controlValues: { steps: 26, cfg: 4, seed: 9 },
      loraStack: [],
      upscaleEnabled: false,
      upscaleModelId: "x",
      usduEnabled: false,
      usduScale: 2,
      usduSteps: 12,
      usduDenoise: 0.2,
      selectedGalleryId: null,
      followLive: true,
      batchCount: 1,
      startImage: null,
      varyStrength: 0.6,
      editMode: false,
      layoutBoxes: [],
    }
    blueprintSession.forceDefaultsId = "krea2-turbo"
    applyLoadedBlueprintDetail(withSampling)
    expect(blueprintSession.pendingSession).toBeNull()
    expect(setControlValues).toHaveBeenCalledWith(
      expect.objectContaining({ steps: 8, cfg: 1, seed: 0 })
    )
  })

  it("restores session controls only onto the Blueprint they were saved from", () => {
    const session: StudioSessionV1 = {
      v: 1,
      blueprintId: "saved-bp",
      prompt: "",
      aspectId: "1:1",
      sideLength: 1024,
      controlValues: { seed: 9, width: 1024, height: 1024 },
      loraStack: [],
      upscaleEnabled: false,
      upscaleModelId: "x",
      usduEnabled: false,
      usduScale: 2,
      usduSteps: 12,
      usduDenoise: 0.2,
      selectedGalleryId: null,
      followLive: true,
      batchCount: 1,
      startImage: null,
      varyStrength: 0.6,
      editMode: false,
      layoutBoxes: [],
      toolsPath: null,
      imageToPrompt: {
        imagePaths: [],
        imageMode: "common",
        format: "general",
        target: "auto",
        result: "",
        negative: null,
        fields: null,
        galleryOpen: false,
        thinking: false,
        jobId: null,
      },
      promptEnhance: {
        input: "",
        result: "",
        negative: null,
        target: "auto",
        mode: "expand",
        styleLook: "cinematic",
        thinking: false,
        jobId: null,
      },
    }
    blueprintSession.pendingSession = session

    // Another Blueprint loads first: it gets its defaults, and the session's
    // controls wait in the stash for their own Blueprint.
    applyLoadedBlueprintDetail(detail({ id: "other-bp" }))
    expect(setControlValues).toHaveBeenLastCalledWith(
      expect.objectContaining({ seed: 0 })
    )
    expect(blueprintSession.pendingSession).toBeNull()
    expect(blueprintSession.suppressImagePersist).toBe(false)
    expect(blueprintSession.controlValuesByBlueprintId["saved-bp"]).toEqual(
      session.controlValues
    )

    state.detail = detail({ id: "other-bp" })
    applyLoadedBlueprintDetail(detail({ id: "saved-bp" }))
    expect(setControlValues).toHaveBeenLastCalledWith(
      expect.objectContaining({ seed: 9 })
    )
  })

  it("a fresh pick takes the pack's own size, not the global one", () => {
    // A user-made SD 1.5 Blueprint says its default size is 512x512.
    const sd15 = detail({
      id: "my-sd15",
      defaults: { width: 512, height: 512, steps: 20, cfg: 7 },
    })
    state.aspectId = "16:9"
    state.sideLength = 1024
    state.detail = detail({ id: "sdxl" })
    state.controlValues = { width: 1366, height: 768, seed: 5 }
    blueprintSession.forceDefaultsId = "my-sd15"

    applyLoadedBlueprintDetail(sd15)

    expect(setControlValues).toHaveBeenLastCalledWith(
      expect.objectContaining({ width: 512, height: 512 })
    )
    expect(setAspectId).toHaveBeenLastCalledWith("1:1")
    expect(setSideLength).toHaveBeenLastCalledWith(512)
    expect(state.sideLength).toBe(512)

    // First load with no pick and nothing saved: same pack size.
    state.detail = null
    state.sideLength = 1024
    applyLoadedBlueprintDetail(sd15)
    expect(setControlValues).toHaveBeenLastCalledWith(
      expect.objectContaining({ width: 512, height: 512 })
    )
  })

  it("a forced pick only applies to the Blueprint that was picked", () => {
    state.detail = detail({ id: "img" })
    state.controlValues = { width: 1024, height: 1024, seed: 42 }
    blueprintSession.forceDefaultsId = "vid"

    // The old tab's Blueprint reloads first: it keeps its live values.
    applyLoadedBlueprintDetail(detail({ id: "img" }))
    expect(setControlValues).toHaveBeenLastCalledWith(
      expect.objectContaining({ seed: 42 })
    )
    expect(blueprintSession.forceDefaultsId).toBe("vid")
  })

  it("applies a pending recipe only to its own Blueprint", () => {
    blueprintSession.pendingRecipe = {
      batch: null,
      sourceId: null,
      backgroundRemoved: false,
      blueprintId: "bp2",
      blueprintName: "BP2",
      category: "image",
      runtime: "comfy",
      prompt: "reuse me",
      values: { seed: 42, width: 768, height: 768 },
    }

    applyLoadedBlueprintDetail(detail({ id: "bp1" }))
    expect(setControlValues).toHaveBeenLastCalledWith(
      expect.objectContaining({ seed: 0, width: 1024 })
    )
    expect(setPrompt).not.toHaveBeenCalled()
    expect(blueprintSession.pendingRecipe).not.toBeNull()

    state.detail = detail({ id: "bp1" })
    applyLoadedBlueprintDetail(detail({ id: "bp2" }))
    expect(setControlValues).toHaveBeenLastCalledWith(
      expect.objectContaining({ seed: 42, width: 768, height: 768 })
    )
    expect(setPrompt).toHaveBeenCalledWith("reuse me")
    expect(blueprintSession.pendingRecipe).toBeNull()
  })

  it("clears the load marker once its detail lands", () => {
    state.detailLoad = { id: "bp1", status: "loading" }
    applyLoadedBlueprintDetail(detail({ id: "bp1" }))
    expect(setDetailLoad).toHaveBeenCalledWith(null)
  })
})

describe("failBlueprintDetailLoad", () => {
  it("goes back to the loaded Blueprint and drops anything waiting", () => {
    state.blueprints = [
      makeBlueprint({ id: "kept", name: "Kept" }),
      makeBlueprint({ id: "broken", name: "Broken" }),
    ]
    state.detail = detail({ id: "kept", name: "Kept" })
    blueprintSession.forceDefaultsId = "broken"
    blueprintSession.pendingRecipe = {
      batch: null,
      sourceId: null,
      backgroundRemoved: false,
      blueprintId: "broken",
      blueprintName: "Broken",
      category: "image",
      runtime: null,
      prompt: "",
      values: {},
    }

    failBlueprintDetailLoad("broken", new Error("bad manifest"))

    expect(setSelectedId).toHaveBeenCalledWith("kept")
    expect(setDetailLoad).toHaveBeenCalledWith(null)
    expect(blueprintSession.pendingRecipe).toBeNull()
    // The kept Blueprint reloads with its live values, not pack defaults.
    expect(blueprintSession.forceDefaultsId).toBeNull()
    expect(blueprintSession.preferredBlueprintId).toBe("kept")
    expect(host.setSetting).toHaveBeenCalledWith(
      "selected_blueprint_id",
      "kept"
    )
    // Explained like any host error, with what the app did about it as a note.
    expect(notifyHostError).toHaveBeenCalledWith(
      new Error("bad manifest"),
      "Couldn't load Broken",
      { note: "Still using Kept." }
    )
    expect(setStartupHydrated).toHaveBeenCalledWith(true)
  })

  it("marks the load failed when there is nothing to go back to", () => {
    state.blueprints = [makeBlueprint({ id: "broken", name: "Broken" })]
    blueprintSession.forceDefaultsId = "broken"

    failBlueprintDetailLoad("broken", "offline")

    expect(setSelectedId).not.toHaveBeenCalled()
    expect(setDetailLoad).toHaveBeenCalledWith({
      id: "broken",
      status: "failed",
    })
    // A retry still applies the picked pack's defaults.
    expect(blueprintSession.forceDefaultsId).toBe("broken")
    expect(notifyHostError).toHaveBeenCalledWith(
      "offline",
      "Couldn't load Broken",
      { note: "Press Generate to try again." }
    )
  })
})
