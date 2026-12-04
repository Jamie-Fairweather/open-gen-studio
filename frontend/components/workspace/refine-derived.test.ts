import { describe, expect, it } from "vitest"
import type { UpscaleModelInfo } from "@/lib/host"
import { resolveUpscaleModelId } from "@/lib/blueprint-helpers"
import { deriveRefineState } from "./refine-derived"

const models: UpscaleModelInfo[] = [
  {
    id: "sr4",
    name: "SR",
    description: "",
    filename: "a.pth",
    url: "",
    scale: 4,
    kind: "sr",
    ready: true,
  },
  {
    id: "supir1",
    name: "SUPIR",
    description: "",
    filename: "b.pth",
    url: "",
    scale: 4,
    kind: "supir",
    ready: true,
  },
]

describe("deriveRefineState", () => {
  it("derives scale, dims, arch flags, and install busy states", () => {
    const base = deriveRefineState({
      models,
      modelId: "sr4",
      usduEnabled: true,
      usduScale: 2,
      width: 512,
      height: 256,
      arch: "flux",
      installingId: null,
      queuedIds: [],
      pendingIds: [],
    })
    expect(base).toMatchObject({
      effectiveScale: 2,
      outW: 1024,
      outH: 512,
      turboArch: true,
      modelBusy: false,
      usduBusy: false,
    })

    const supir = deriveRefineState({
      models,
      modelId: "supir1",
      usduEnabled: false,
      usduScale: 4,
      arch: "flux2",
      installingId: "supir1",
      queuedIds: [],
      pendingIds: [],
    })
    expect(supir.isSupir).toBe(true)
    expect(supir.effectiveScale).toBe(2)
    expect(supir.modelInstalling).toBe(true)

    const queued = deriveRefineState({
      models,
      modelId: "sr4",
      usduEnabled: false,
      usduScale: 4,
      installingId: null,
      queuedIds: ["sr4", "usdu"],
      pendingIds: ["sr4", "usdu"],
    })
    expect(queued.modelQueued).toBe(true)
    expect(queued.usduQueued).toBe(true)

    const pending = deriveRefineState({
      models,
      modelId: "missing",
      usduEnabled: false,
      usduScale: 4,
      installingId: null,
      queuedIds: [],
      pendingIds: ["sr4", "usdu"],
    })
    expect(pending.selected?.id).toBe("sr4")
    expect(pending.modelInstalling).toBe(true)
    expect(pending.usduInstalling).toBe(true)
    expect(pending.outW).toBeNull()

    const ideogram = deriveRefineState({
      models,
      modelId: "sr4",
      usduEnabled: true,
      usduScale: 4,
      width: 512,
      height: 512,
      arch: "ideogram4",
      installingId: null,
      queuedIds: [],
      pendingIds: [],
    })
    expect(ideogram.turboArch).toBe(true)
    expect(ideogram.effectiveScale).toBe(4)

    const missing = deriveRefineState({
      models: [],
      modelId: "missing",
      usduEnabled: false,
      usduScale: 4,
      installingId: null,
      queuedIds: [],
      pendingIds: [],
    })
    expect(missing.selected).toBeUndefined()
    expect(missing.effectiveScale).toBe(4)
  })

  it("shows the same model for a stale id that Generate sends", () => {
    const withDefault: UpscaleModelInfo[] = [
      ...models,
      { ...models[0], id: "4x-nomos2-hq-dat2", name: "Nomos2" },
    ]
    for (const list of [models, withDefault]) {
      const derived = deriveRefineState({
        models: list,
        modelId: "removed",
        usduEnabled: false,
        usduScale: 2,
        installingId: null,
        queuedIds: [],
        pendingIds: [],
      })
      expect(derived.selected?.id).toBe(resolveUpscaleModelId(list, "removed"))
    }
    expect(resolveUpscaleModelId(withDefault, "removed")).toBe(
      "4x-nomos2-hq-dat2"
    )
    expect(resolveUpscaleModelId(models, "removed")).toBe("sr4")
    expect(resolveUpscaleModelId(models, "supir1")).toBe("supir1")
    // No list yet: keep the stored id.
    expect(resolveUpscaleModelId([], "kept")).toBe("kept")
    expect(resolveUpscaleModelId([], "")).toBe("4x-nomos2-hq-dat2")
  })
})
