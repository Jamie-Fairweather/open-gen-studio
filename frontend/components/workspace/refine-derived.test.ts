import { describe, expect, it } from "vitest"
import type { UpscaleModelInfo } from "@/lib/host"
import {
  defaultUpscaleModelId,
  resolveUpscaleModelId,
  restorerName,
} from "@/lib/blueprint-helpers"
import { deriveRefineState, restoreNote } from "./refine-derived"
import { makeLicense } from "@/test/fixtures"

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
    isDefault: false,
    license: makeLicense(),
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
    isDefault: false,
    license: makeLicense(),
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
    expect(supir.restorer).toBe("SUPIR")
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

    // FLUX 3 Image Klein is distilled too: a strong refine redraws it hard.
    const flux3 = deriveRefineState({
      models,
      modelId: "sr4",
      usduEnabled: true,
      usduScale: 2,
      arch: "flux3",
      installingId: null,
      queuedIds: [],
      pendingIds: [],
    })
    expect(flux3.turboArch).toBe(true)

    // Ideogram 4.6 samples in 12 turbo steps.
    const ideogram46 = deriveRefineState({
      models,
      modelId: "sr4",
      usduEnabled: true,
      usduScale: 2,
      arch: "ideogram4.6",
      installingId: null,
      queuedIds: [],
      pendingIds: [],
    })
    expect(ideogram46.turboArch).toBe(true)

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

  it("falls back to the model the host marks as this machine's default", () => {
    const seedvr2: UpscaleModelInfo = {
      ...models[0],
      id: "seedvr2-3b",
      name: "SeedVR2 3B",
      kind: "seedvr2",
      scale: 2,
      isDefault: true,
    }
    const nomos: UpscaleModelInfo = { ...models[0], id: "4x-nomos2-hq-dat2" }
    // NVIDIA RTX 20+: SeedVR2 3B is the default, ahead of the plain upscaler.
    expect(defaultUpscaleModelId([nomos, seedvr2])).toBe("seedvr2-3b")
    expect(resolveUpscaleModelId([nomos, seedvr2], "")).toBe("seedvr2-3b")
    expect(resolveUpscaleModelId([nomos, seedvr2], "removed")).toBe(
      "seedvr2-3b"
    )
    // A stored pick still wins.
    expect(resolveUpscaleModelId([nomos, seedvr2], nomos.id)).toBe(nomos.id)
    // AMD, Intel, CPU: the host marks the plain upscaler instead.
    const plain = [
      { ...nomos, isDefault: true },
      { ...seedvr2, isDefault: false },
    ]
    expect(defaultUpscaleModelId(plain)).toBe("4x-nomos2-hq-dat2")
    expect(resolveUpscaleModelId(plain, "")).toBe("4x-nomos2-hq-dat2")
    expect(defaultUpscaleModelId([])).toBe("4x-nomos2-hq-dat2")
  })

  it("treats SeedVR2 as a 2× restore model with no Ultimate SD Upscale", () => {
    const seedvr2: UpscaleModelInfo = {
      ...models[0],
      id: "seedvr2-7b",
      name: "SeedVR2 7B",
      kind: "seedvr2",
      scale: 2,
    }
    const derived = deriveRefineState({
      models: [...models, seedvr2],
      modelId: "seedvr2-7b",
      usduEnabled: true,
      usduScale: 4,
      width: 1024,
      height: 1024,
      installingId: null,
      queuedIds: [],
      pendingIds: [],
    })
    expect(derived.restorer).toBe("SeedVR2")
    expect(derived.effectiveScale).toBe(2)
    expect(derived.outW).toBe(2048)
    expect(restorerName(models[0])).toBeNull()
    expect(restoreNote("SeedVR2")).toMatch(/NVIDIA RTX 20-series or newer/)
    expect(restoreNote("SUPIR")).toMatch(/doesn't allow commercial use/)
  })
})
