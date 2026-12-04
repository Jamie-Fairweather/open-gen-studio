import { describe, expect, it } from "vitest"
import type { GpuInfo, SystemSpecs } from "@/lib/host"
import { planFirstRunInstall } from "./plan-install"
import { pickFirstRunBlueprintId, resumeFirstRun } from "./resume"
import type { PlanFirstRunInstallInput } from "./types"

function plan(
  partial: Partial<PlanFirstRunInstallInput> = {}
): PlanFirstRunInstallInput {
  return {
    step: "install",
    blueprintId: "krea2-turbo",
    hidden: false,
    runtimeReady: false,
    runtimeError: false,
    runtimeJobPending: false,
    runtimeInstalling: false,
    runtimeStarted: false,
    blueprintFound: true,
    blueprintInstalled: false,
    blueprintJobError: false,
    blueprintJobQueued: false,
    blueprintStarted: false,
    requestFailed: false,
    ...partial,
  }
}

function specs(): SystemSpecs {
  return {
    ramBytes: 32 * 1024 ** 3,
    vramBytes: 12 * 1024 ** 3,
    gpuName: "Test GPU",
  }
}

const gpu: GpuInfo = {
  available: true,
  name: "Test GPU",
  memoryTotal: "12 GiB",
  driverVersion: null,
  vendor: "nvidia",
  nvidiaVariant: null,
  needsVendorChoice: false,
  unsupportedReason: null,
  adapters: [],
  error: null,
}

describe("planFirstRunInstall", () => {
  it("waits until the install step is visible with a Blueprint", () => {
    expect(planFirstRunInstall(plan({ step: "blueprint" }))).toEqual({
      action: "wait",
    })
    expect(planFirstRunInstall(plan({ blueprintId: null }))).toEqual({
      action: "wait",
    })
    expect(planFirstRunInstall(plan({ hidden: true }))).toEqual({
      action: "wait",
    })
  })

  it("finishes when Runtime and the Official Blueprint are Installed", () => {
    expect(
      planFirstRunInstall(
        plan({
          runtimeReady: true,
          blueprintFound: true,
          blueprintInstalled: true,
        })
      )
    ).toEqual({ action: "done" })
  })

  it("starts Runtime, then waits or resets while it is in flight or failed", () => {
    expect(planFirstRunInstall(plan())).toEqual({ action: "start-runtime" })
    expect(planFirstRunInstall(plan({ runtimeStarted: true }))).toEqual({
      action: "wait",
    })
    expect(planFirstRunInstall(plan({ runtimeJobPending: true }))).toEqual({
      action: "wait",
    })
    expect(planFirstRunInstall(plan({ runtimeInstalling: true }))).toEqual({
      action: "wait",
    })
    expect(planFirstRunInstall(plan({ runtimeError: true }))).toEqual({
      action: "reset-runtime-started",
    })
  })

  it("waits for Retry instead of re-kicking a failed request", () => {
    expect(planFirstRunInstall(plan({ requestFailed: true }))).toEqual({
      action: "wait",
    })
    expect(
      planFirstRunInstall(plan({ runtimeReady: true, requestFailed: true }))
    ).toEqual({ action: "wait" })
    // A Blueprint already queued is still adopted while an error shows.
    expect(
      planFirstRunInstall(
        plan({
          runtimeReady: true,
          requestFailed: true,
          blueprintJobQueued: true,
        })
      )
    ).toEqual({ action: "mark-blueprint-queued" })
  })

  it("starts the Blueprint only after Runtime is ready", () => {
    expect(planFirstRunInstall(plan({ runtimeReady: true }))).toEqual({
      action: "start-blueprint",
    })
    expect(
      planFirstRunInstall(plan({ runtimeReady: true, runtimeJobPending: true }))
    ).toEqual({ action: "wait" })
    expect(
      planFirstRunInstall(plan({ runtimeReady: true, blueprintStarted: true }))
    ).toEqual({ action: "wait" })
    expect(
      planFirstRunInstall(plan({ runtimeReady: true, blueprintFound: false }))
    ).toEqual({ action: "wait" })
    expect(
      planFirstRunInstall(
        plan({
          runtimeReady: true,
          blueprintInstalled: true,
          blueprintFound: false,
        })
      )
    ).toEqual({ action: "wait" })
  })

  it("marks a queued Blueprint Job and resets after a Job error", () => {
    expect(
      planFirstRunInstall(
        plan({ runtimeReady: true, blueprintJobQueued: true })
      )
    ).toEqual({ action: "mark-blueprint-queued" })
    expect(
      planFirstRunInstall(plan({ runtimeReady: true, blueprintJobError: true }))
    ).toEqual({ action: "reset-blueprint-started" })
  })
})

describe("resumeFirstRun", () => {
  it("prefers the persisted Blueprint, else krea2-turbo, else the first Catalog row", () => {
    const persisted = {
      step: "install" as const,
      blueprintId: "other-official",
      specsBypassed: true,
    }
    expect(
      resumeFirstRun({
        persisted,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        hasHfToken: false,
        catalog: [{ id: "other-official" }, { id: "krea2-turbo" }],
      })
    ).toEqual({
      step: "install",
      blueprintId: "other-official",
      specsBypassed: true,
    })
    expect(
      resumeFirstRun({
        persisted: { ...persisted, blueprintId: "gone" },
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        hasHfToken: false,
        catalog: [{ id: "flux2-dev" }, { id: "krea2-turbo" }],
      }).blueprintId
    ).toBe("krea2-turbo")
    expect(
      resumeFirstRun({
        persisted: null,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        hasHfToken: false,
        catalog: [{ id: "only-pack" }],
      }).blueprintId
    ).toBe("only-pack")
    expect(
      resumeFirstRun({
        persisted: null,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        hasHfToken: false,
        catalog: [],
      }).blueprintId
    ).toBeNull()
  })

  it("skips Hugging Face when a token already exists", () => {
    const persisted = {
      step: "hf" as const,
      blueprintId: "krea2-turbo",
      specsBypassed: false,
    }
    expect(
      resumeFirstRun({
        persisted,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        hasHfToken: true,
        catalog: [{ id: "krea2-turbo" }],
      }).step
    ).toBe("install")
    expect(
      resumeFirstRun({
        persisted,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        hasHfToken: true,
        catalog: [],
      }).step
    ).toBe("blueprint")
    // Same without a token: HF needs a pick to continue to Install.
    expect(
      resumeFirstRun({
        persisted,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        hasHfToken: false,
        catalog: [],
      }).step
    ).toBe("blueprint")
    expect(
      resumeFirstRun({
        persisted,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        hasHfToken: false,
        catalog: [{ id: "krea2-turbo" }],
      }).step
    ).toBe("hf")
  })
})

describe("pickFirstRunBlueprintId", () => {
  const catalog = [
    { id: "flux2-dev", minimumVramGb: 16 },
    { id: "krea2-turbo", minimumVramGb: 12 },
    { id: "sd15", minimumVramGb: 4 },
  ]

  it("picks the best recommendation that fits the detected VRAM", () => {
    expect(pickFirstRunBlueprintId(catalog, null, 24)).toBe("krea2-turbo")
    // Krea needs 12 GB here, Flux 16 GB: neither fits 8 GB, so the first row that does.
    expect(pickFirstRunBlueprintId(catalog, null, 8)).toBe("sd15")
    // Nothing fits: still pick something rather than nothing.
    expect(pickFirstRunBlueprintId(catalog, null, 2)).toBe("flux2-dev")
    // Unknown VRAM keeps the usual top pick.
    expect(pickFirstRunBlueprintId(catalog, null)).toBe("krea2-turbo")
  })

  it("keeps the user's own pick even when it needs more VRAM", () => {
    expect(pickFirstRunBlueprintId(catalog, "flux2-dev", 8)).toBe("flux2-dev")
  })

  it("uses the detected VRAM when resuming", () => {
    expect(
      resumeFirstRun({
        persisted: null,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: { ...specs(), vramBytes: 8 * 1024 ** 3 },
        hasHfToken: false,
        catalog,
      }).blueprintId
    ).toBe("sd15")
  })
})
