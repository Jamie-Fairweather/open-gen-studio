import { describe, expect, it } from "vitest"
import type { GpuInfo, SystemSpecs } from "@/lib/host"
import { parseFirstRunState } from "./helpers"
import { comfyInstallCanStart, planFirstRunInstall } from "./plan-install"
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
    runtimeRestart: false,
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

describe("comfyInstallCanStart", () => {
  it("allows the ComfyUI download once storage and the GPU are chosen", () => {
    expect(comfyInstallCanStart("specs")).toBe(false)
    expect(comfyInstallCanStart("storage")).toBe(false)
    expect(comfyInstallCanStart("gpu")).toBe(false)
    expect(comfyInstallCanStart("blueprint")).toBe(true)
    expect(comfyInstallCanStart("install")).toBe(true)
  })
})

describe("planFirstRunInstall", () => {
  it("does nothing before storage and the GPU are chosen, or while hidden", () => {
    for (const step of ["specs", "storage", "gpu"] as const) {
      expect(planFirstRunInstall(plan({ step }))).toEqual({ action: "wait" })
    }
    expect(planFirstRunInstall(plan({ hidden: true }))).toEqual({
      action: "wait",
    })
  })

  it("starts ComfyUI on the Blueprint step, before a Blueprint is picked", () => {
    expect(planFirstRunInstall(plan({ step: "blueprint" }))).toEqual({
      action: "start-runtime",
    })
    expect(
      planFirstRunInstall(plan({ step: "blueprint", blueprintId: null }))
    ).toEqual({ action: "start-runtime" })
    expect(planFirstRunInstall(plan({ blueprintId: null }))).toEqual({
      action: "start-runtime",
    })
  })

  it("starts the Blueprint download and finishes only on Install", () => {
    const ready = { runtimeReady: true }
    expect(planFirstRunInstall(plan({ ...ready, step: "blueprint" }))).toEqual({
      action: "wait",
    })
    expect(
      planFirstRunInstall(
        plan({ ...ready, step: "blueprint", blueprintInstalled: true })
      )
    ).toEqual({ action: "wait" })
    expect(planFirstRunInstall(plan({ ...ready, blueprintId: null }))).toEqual({
      action: "wait",
    })
  })

  it("installs ComfyUI again after a restart, ignoring the old install and its error", () => {
    const restart = { runtimeRestart: true }
    expect(
      planFirstRunInstall(
        plan({ ...restart, runtimeReady: true, blueprintInstalled: true })
      )
    ).toEqual({ action: "start-runtime" })
    expect(
      planFirstRunInstall(plan({ ...restart, runtimeError: true }))
    ).toEqual({ action: "start-runtime" })
    // The cancelled job is still stopping: wait for it first.
    expect(
      planFirstRunInstall(plan({ ...restart, runtimeJobPending: true }))
    ).toEqual({ action: "wait" })
    expect(
      planFirstRunInstall(plan({ ...restart, runtimeInstalling: true }))
    ).toEqual({ action: "wait" })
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
        catalog: [],
      }).blueprintId
    ).toBeNull()
  })

  it("carries a save from the old Hugging Face step on to Install", () => {
    const persisted = parseFirstRunState(
      JSON.stringify({ step: "hf", blueprintId: "krea2-turbo" })
    )
    expect(
      resumeFirstRun({
        persisted,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        catalog: [{ id: "krea2-turbo" }],
      }).step
    ).toBe("install")
    // Install needs a pick: with an empty Catalog it goes back to Blueprint.
    expect(
      resumeFirstRun({
        persisted,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        catalog: [],
      }).step
    ).toBe("blueprint")
  })
})

describe("pickFirstRunBlueprintId", () => {
  const catalog = [
    { id: "flux2-dev", minimumVramGb: 16 },
    { id: "krea2-turbo", minimumVramGb: 12 },
    { id: "sdxl-base", minimumVramGb: 8 },
  ]

  it("picks the best recommendation that fits the detected VRAM", () => {
    expect(pickFirstRunBlueprintId(catalog, null, 24)).toBe("krea2-turbo")
    // Krea needs 12 GB here, Flux 16 GB: neither fits 8 GB, so the first row that does.
    expect(pickFirstRunBlueprintId(catalog, null, 8)).toBe("sdxl-base")
    // Nothing fits: still pick something rather than nothing.
    expect(pickFirstRunBlueprintId(catalog, null, 2)).toBe("flux2-dev")
    // Unknown VRAM keeps the usual top pick.
    expect(pickFirstRunBlueprintId(catalog, null)).toBe("krea2-turbo")
  })

  it("preselects FLUX 3 Image Klein when it fits, else the next pick that does", () => {
    const picks = [
      { id: "z-image-turbo", minimumVramGb: 8 },
      { id: "krea2-turbo", minimumVramGb: 12 },
      { id: "flux3-image-klein", minimumVramGb: 16 },
    ]
    expect(pickFirstRunBlueprintId(picks, null, 24)).toBe("flux3-image-klein")
    expect(pickFirstRunBlueprintId(picks, null)).toBe("flux3-image-klein")
    expect(pickFirstRunBlueprintId(picks, null, 12)).toBe("krea2-turbo")
    expect(pickFirstRunBlueprintId(picks, null, 8)).toBe("z-image-turbo")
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
        catalog,
      }).blueprintId
    ).toBe("sdxl-base")
  })

  it("sends a saved pick an update retired back to the Blueprint step", () => {
    // SD 1.5 was picked, then an update stopped shipping it: never install another
    // Blueprint the user didn't choose.
    expect(pickFirstRunBlueprintId(catalog, "sd15", 24)).toBe("krea2-turbo")
    const resume = (blueprintId: string) =>
      resumeFirstRun({
        persisted: { step: "install", blueprintId, specsBypassed: false },
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        catalog,
      })
    expect(resume("sd15")).toMatchObject({
      step: "blueprint",
      blueprintId: "krea2-turbo",
    })
    // A pick the Catalog still lists carries on installing.
    expect(resume("sdxl-base")).toMatchObject({
      step: "install",
      blueprintId: "sdxl-base",
    })
  })
})
