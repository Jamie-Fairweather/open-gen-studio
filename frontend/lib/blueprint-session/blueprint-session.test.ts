import { beforeEach, describe, expect, it, vi } from "vitest"

const host = vi.hoisted(() => ({
  setSetting: vi.fn(async () => {}),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

import { SETTING_SELECTED_BLUEPRINT } from "@/lib/setting-keys"
import {
  defaultsFromBlueprintDetail,
  filterSessionLoras,
  overlayControlValues,
  overlaySessionControls,
  parseImageSessionFields,
  persistPreferredBlueprint,
  pickBlueprint,
  resetBlueprintSession,
  resolveSessionUpscaleModelId,
  serializeImageSession,
  sessionFitsBlueprint,
  blueprintSession,
} from "./index"
import type { ImageSessionSource } from "./types"

function imageSource(
  partial: Partial<ImageSessionSource> = {}
): ImageSessionSource {
  return {
    detail: null,
    prompt: "p",
    aspectId: "1:1",
    sideLength: 1024,
    controlValues: { seed: 1 },
    loraStack: [{ id: "l", strength: 0.5 }],
    upscaleEnabled: false,
    upscaleModelId: "4x-UltraSharp",
    usduEnabled: false,
    usduScale: 2,
    usduSteps: 8,
    usduDenoise: 0.15,
    selectedGalleryId: null,
    followLive: true,
    batchCount: 1,
    startImage: null,
    varyStrength: 0.6,
    editMode: false,
    layoutBoxes: [],
    ...partial,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  resetBlueprintSession()
})

describe("pickBlueprint", () => {
  it("clears stash and pending session, forces pack defaults", () => {
    blueprintSession.controlValuesByBlueprintId.bp1 = { steps: 40 }
    blueprintSession.pendingSession = {
      v: 1,
      ...serializeImageSession(imageSource()),
    }
    pickBlueprint("bp1")
    expect(blueprintSession.forceDefaultsId).toBe("bp1")
    expect(blueprintSession.pendingSession).toBeNull()
    expect(blueprintSession.preferredBlueprintId).toBe("bp1")
    expect(blueprintSession.controlValuesByBlueprintId.bp1).toBeUndefined()

    persistPreferredBlueprint("bp1")
    expect(host.setSetting).toHaveBeenCalledWith(
      SETTING_SELECTED_BLUEPRINT,
      "bp1"
    )
    host.setSetting.mockRejectedValueOnce(new Error("x"))
    persistPreferredBlueprint("bp2")
  })
})

describe("image session parse/serialize", () => {
  it("round-trips image fields and overlays", () => {
    const ser = serializeImageSession(imageSource({ usduScale: 4 }))
    expect(ser.usduScale).toBe(4)
    expect(serializeImageSession(imageSource({ usduScale: 2 })).usduScale).toBe(
      2
    )

    const parsed = parseImageSessionFields({
      usduScale: 4,
      selectedGalleryId: "gal-1",
      loraStack: [
        { id: "a", strength: 1 },
        null,
        { id: "", strength: 1 },
        { id: "b", strength: "x" },
      ],
      controlValues: null,
      upscaleModelId: "",
      aspectId: "",
    })
    expect(parsed).toMatchObject({
      blueprintId: null,
      usduScale: 4,
      aspectId: "1:1",
      selectedGalleryId: "gal-1",
      loraStack: [{ id: "a", strength: 1 }],
    })

    expect(overlayControlValues({ a: 1 }, { a: 2, b: 3 }, ["a"])).toEqual({
      a: 2,
    })
    expect(
      overlaySessionControls({ a: 1 }, { controlValues: { a: 9 } }, ["a"])
    ).toEqual({ a: 9 })
    expect(
      filterSessionLoras([{ id: "a", strength: 1 }], new Set(["a"]))
    ).toEqual([{ id: "a", strength: 1 }])
    expect(resolveSessionUpscaleModelId("x", new Set(["x"]))).toBe("x")
    expect(
      resolveSessionUpscaleModelId("missing", new Set(["4x-nomos2-hq-dat2"]))
    ).toBe("4x-nomos2-hq-dat2")
    expect(resolveSessionUpscaleModelId("", new Set())).toBe(
      "4x-nomos2-hq-dat2"
    )
    expect(resolveSessionUpscaleModelId("keep", new Set())).toBe("keep")
  })

  it("keeps the batch count, and reads a missing or bad one as 1", () => {
    expect(
      serializeImageSession(imageSource({ batchCount: 4 })).batchCount
    ).toBe(4)
    expect(parseImageSessionFields({ batchCount: 4 }).batchCount).toBe(4)
    // Sessions saved before batches, and junk, fall back to one image.
    expect(parseImageSessionFields({}).batchCount).toBe(1)
    expect(parseImageSessionFields({ batchCount: "4" }).batchCount).toBe(1)
    expect(parseImageSessionFields({ batchCount: 0 }).batchCount).toBe(1)
    expect(parseImageSessionFields({ batchCount: 50 }).batchCount).toBe(8)
  })

  it("keeps the Vary start image, its mask and outpaint, and the strength", () => {
    const ser = serializeImageSession(
      imageSource({
        startImage: {
          path: "C:/lib/prompt-tools/upload_a.png",
          sourceId: null,
          fitted: false,
          maskPath: "C:/lib/prompt-tools/upload_m.png",
          outpaint: { left: 64, edgeFill: "plain" },
          inpaintArea: "whole",
        },
        varyStrength: 0.8,
      })
    )
    expect(ser.startImage).toEqual({
      path: "C:/lib/prompt-tools/upload_a.png",
      sourceId: null,
      maskPath: "C:/lib/prompt-tools/upload_m.png",
      outpaint: {
        left: 64,
        top: 0,
        right: 0,
        bottom: 0,
        feathering: 40,
        edgeFill: "plain",
      },
      inpaintArea: "whole",
    })
    expect(ser.varyStrength).toBe(0.8)
    // Back through JSON, as the host stores it.
    const parsed = parseImageSessionFields(JSON.parse(JSON.stringify(ser)))
    expect(parsed.startImage).toEqual(ser.startImage)
    expect(parsed.varyStrength).toBe(0.8)

    // A plain Vary saves no mask or outpaint; none at all saves null.
    expect(
      serializeImageSession(
        imageSource({
          startImage: { path: "C:/g/a.png", sourceId: "g1", fitted: true },
        })
      ).startImage
    ).toEqual({
      path: "C:/g/a.png",
      sourceId: "g1",
      maskPath: null,
      outpaint: null,
      inpaintArea: "mask",
    })
    expect(serializeImageSession(imageSource()).startImage).toBeNull()
  })

  it("reads a missing or junk start image as none, and a bad strength as the default", () => {
    // Sessions saved before the field existed.
    expect(parseImageSessionFields({}).startImage).toBeNull()
    expect(parseImageSessionFields({}).varyStrength).toBe(0.6)
    for (const startImage of [null, "a.png", [], { path: "" }, { path: 7 }]) {
      expect(parseImageSessionFields({ startImage }).startImage).toBeNull()
    }
    expect(
      parseImageSessionFields({
        startImage: {
          path: "a.png",
          sourceId: 3,
          maskPath: "",
          outpaint: [],
          inpaintArea: "everything",
        },
      }).startImage
    ).toEqual({
      path: "a.png",
      sourceId: null,
      maskPath: null,
      outpaint: null,
      inpaintArea: "mask",
    })
    expect(parseImageSessionFields({ varyStrength: 9 }).varyStrength).toBe(1)
    expect(parseImageSessionFields({ varyStrength: "x" }).varyStrength).toBe(
      0.6
    )
  })

  it("keeps Edit mode, off for sessions saved before it existed", () => {
    const ser = serializeImageSession(imageSource({ editMode: true }))
    expect(ser.editMode).toBe(true)
    const parsed = parseImageSessionFields(JSON.parse(JSON.stringify(ser)))
    expect(parsed.editMode).toBe(true)
    expect(parseImageSessionFields({}).editMode).toBe(false)
    expect(parseImageSessionFields({ editMode: "yes" }).editMode).toBe(false)
  })

  it("keeps the layout boxes, none for sessions saved before them or junk", () => {
    const boxes = [
      { x: 0.1, y: 0.2, width: 0.3, height: 0.4, label: "a red car" },
      { x: 0.5, y: 0.5, width: 0.25, height: 0.25, label: "" },
    ]
    const ser = serializeImageSession(imageSource({ layoutBoxes: boxes }))
    expect(ser.layoutBoxes).toEqual(boxes)
    const parsed = parseImageSessionFields(JSON.parse(JSON.stringify(ser)))
    expect(parsed.layoutBoxes).toEqual(boxes)
    expect(parseImageSessionFields({}).layoutBoxes).toEqual([])
    expect(
      parseImageSessionFields({ layoutBoxes: [{ x: 1 }, "car"] }).layoutBoxes
    ).toEqual([])
  })

  it("records the loaded Blueprint and only fits that one", () => {
    const ser = serializeImageSession(imageSource({ detail: { id: "bp1" } }))
    expect(ser.blueprintId).toBe("bp1")
    expect(serializeImageSession(imageSource()).blueprintId).toBeNull()

    const parsed = parseImageSessionFields({ blueprintId: " bp1 " })
    expect(parsed.blueprintId).toBe("bp1")
    expect(parseImageSessionFields({ blueprintId: 7 }).blueprintId).toBeNull()

    expect(sessionFitsBlueprint({ blueprintId: "bp1" }, "bp1")).toBe(true)
    expect(sessionFitsBlueprint({ blueprintId: "bp1" }, "bp2")).toBe(false)
    // Sessions saved before the field existed fit any Blueprint.
    expect(sessionFitsBlueprint({ blueprintId: null }, "bp2")).toBe(true)
  })
})

describe("defaultsFromBlueprintDetail", () => {
  it("merges pack defaults over per-control fallbacks", () => {
    expect(
      defaultsFromBlueprintDetail({
        id: "krea",
        name: "K",
        category: "image",
        description: "",
        source: "official",
        runtime: "comfy",
        minimumVramGb: null,
        modelCount: 1,
        modelsReady: 1,
        arch: "flux",
        defaults: { steps: 8, cfg: 1, extra: 9 },
        controls: [
          {
            id: "steps",
            type: "number",
            nodeId: "1",
            input: "steps",
            default: 26,
          },
          { id: "cfg", type: "number", nodeId: "1", input: "cfg", default: 4 },
          {
            id: "seed",
            type: "number",
            nodeId: "1",
            input: "seed",
            default: 0,
          },
        ],
      })
    ).toEqual({ steps: 8, cfg: 1, seed: 0 })
  })
})
