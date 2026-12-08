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
    chatModelRequired: false,
    chatModelId: null,
    chatModelInstalled: false,
    chatModelJobError: false,
    chatModelJobQueued: false,
    chatModelStarted: false,
    requestFailed: false,
    ...partial,
  }
}

/** Chat mode on with the 9B picked, and ComfyUI already installed. */
const withChat: Partial<PlanFirstRunInstallInput> = {
  runtimeReady: true,
  chatModelRequired: true,
  chatModelId: "qwen3.5-9b",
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
    expect(comfyInstallCanStart("chat-model")).toBe(true)
    expect(comfyInstallCanStart("install")).toBe(true)
  })
})

describe("planFirstRunInstall with the chat model", () => {
  it("is done only when the Blueprint and the chat model have both finished", () => {
    expect(
      planFirstRunInstall(
        plan({
          ...withChat,
          blueprintInstalled: true,
          chatModelStarted: true,
        })
      )
    ).toEqual({ action: "wait" })
    expect(
      planFirstRunInstall(
        plan({
          ...withChat,
          chatModelInstalled: true,
          blueprintStarted: true,
        })
      )
    ).toEqual({ action: "wait" })
    expect(
      planFirstRunInstall(
        plan({
          ...withChat,
          blueprintInstalled: true,
          chatModelInstalled: true,
        })
      )
    ).toEqual({ action: "done" })
  })

  it("never finishes on Install without a chat model pick", () => {
    expect(
      planFirstRunInstall(
        plan({
          ...withChat,
          chatModelId: null,
          blueprintInstalled: true,
          chatModelInstalled: true,
        })
      )
    ).toEqual({ action: "wait" })
  })

  it("starts the chat model together with the Blueprint, once ComfyUI is ready", () => {
    // The Blueprint goes first…
    expect(planFirstRunInstall(plan(withChat))).toEqual({
      action: "start-blueprint",
    })
    // …and as soon as it has started, the chat model follows.
    expect(
      planFirstRunInstall(plan({ ...withChat, blueprintStarted: true }))
    ).toEqual({ action: "start-chat-model" })
    // A Blueprint already on disk doesn't hold the chat model back.
    expect(
      planFirstRunInstall(plan({ ...withChat, blueprintInstalled: true }))
    ).toEqual({ action: "start-chat-model" })
    // Not before ComfyUI is done, nor before Install.
    expect(
      planFirstRunInstall(plan({ ...withChat, runtimeReady: false }))
    ).toEqual({ action: "start-runtime" })
    expect(
      planFirstRunInstall(
        plan({ ...withChat, step: "chat-model", blueprintStarted: true })
      )
    ).toEqual({ action: "wait" })
  })

  it("adopts a queued chat model job, waits once started, and resets after a job error", () => {
    const blueprintBusy = { ...withChat, blueprintStarted: true }
    expect(
      planFirstRunInstall(plan({ ...blueprintBusy, chatModelJobQueued: true }))
    ).toEqual({ action: "mark-chat-model-queued" })
    expect(
      planFirstRunInstall(plan({ ...blueprintBusy, chatModelStarted: true }))
    ).toEqual({ action: "wait" })
    expect(
      planFirstRunInstall(plan({ ...blueprintBusy, chatModelJobError: true }))
    ).toEqual({ action: "reset-chat-model-started" })
    expect(
      planFirstRunInstall(plan({ ...blueprintBusy, requestFailed: true }))
    ).toEqual({ action: "wait" })
  })

  it("ignores the chat model while Chat mode is off", () => {
    expect(
      planFirstRunInstall(
        plan({
          runtimeReady: true,
          chatModelId: "qwen3.5-9b",
          blueprintInstalled: true,
        })
      )
    ).toEqual({ action: "done" })
    expect(
      planFirstRunInstall(plan({ runtimeReady: true, blueprintStarted: true }))
    ).toEqual({ action: "wait" })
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
      chatModelId: null,
      startMode: null,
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
      chatModelId: null,
      startMode: null,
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

  describe("with Chat mode on", () => {
    const resume = (persisted: ReturnType<typeof parseFirstRunState>) =>
      resumeFirstRun({
        persisted,
        gpu,
        savedVendor: "nvidia",
        storageChosen: true,
        specs: specs(),
        catalog: [{ id: "krea2-turbo" }],
        chatEnabled: true,
      })

    it("asks for the chat model when an older save on Install has none", () => {
      const old = parseFirstRunState(
        JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          specsBypassed: false,
        })
      )
      expect(resume(old)).toEqual({
        step: "chat-model",
        blueprintId: "krea2-turbo",
        specsBypassed: false,
        chatModelId: null,
        startMode: "chat",
      })
      // The retired Hugging Face step resumes the same way.
      expect(
        resume(
          parseFirstRunState(
            JSON.stringify({ step: "hf", blueprintId: "krea2-turbo" })
          )
        ).step
      ).toBe("chat-model")
    })

    it("carries on with a saved chat model pick", () => {
      const saved = parseFirstRunState(
        JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          specsBypassed: false,
          chatModelId: "qwen3.5-4b",
        })
      )
      expect(resume(saved)).toMatchObject({
        step: "install",
        chatModelId: "qwen3.5-4b",
      })
      expect(resume(saved && { ...saved, step: "chat-model" })).toMatchObject({
        step: "chat-model",
        chatModelId: "qwen3.5-4b",
      })
    })

    it("sends a save on the Chat model step back to Blueprint when its pick is gone", () => {
      const saved = parseFirstRunState(
        JSON.stringify({ step: "chat-model", blueprintId: "retired" })
      )
      expect(resume(saved).step).toBe("blueprint")
    })

    it("skips the Chat model step when Chat is off", () => {
      const saved = parseFirstRunState(
        JSON.stringify({ step: "chat-model", blueprintId: "krea2-turbo" })
      )
      expect(
        resumeFirstRun({
          persisted: saved,
          gpu,
          savedVendor: "nvidia",
          storageChosen: true,
          specs: specs(),
          catalog: [{ id: "krea2-turbo" }],
        }).step
      ).toBe("install")
    })

    it("asks how to start first on a fresh setup, and on a save from before the step that hasn't reached Install", () => {
      expect(resume(null)).toMatchObject({ step: "mode", startMode: null })
      const early = parseFirstRunState(
        JSON.stringify({ step: "blueprint", blueprintId: "krea2-turbo" })
      )
      expect(resume(early)).toMatchObject({ step: "mode", startMode: null })
    })

    it("goes on past the start mode once it is picked", () => {
      const picked = parseFirstRunState(
        JSON.stringify({
          step: "blueprint",
          blueprintId: "krea2-turbo",
          startMode: "studio",
        })
      )
      expect(resume(picked)).toMatchObject({
        step: "blueprint",
        startMode: "studio",
      })
    })

    it("installs without a chat model when starting in Studio", () => {
      for (const step of ["install", "chat-model"]) {
        const saved = parseFirstRunState(
          JSON.stringify({
            step,
            blueprintId: "krea2-turbo",
            startMode: "studio",
          })
        )
        expect(resume(saved)).toMatchObject({
          step: "install",
          chatModelId: null,
          startMode: "studio",
        })
      }
    })

    it("never asks how to start while Chat is off", () => {
      expect(
        resumeFirstRun({
          persisted: null,
          gpu,
          savedVendor: "nvidia",
          storageChosen: true,
          specs: specs(),
          catalog: [{ id: "krea2-turbo" }],
        })
      ).toMatchObject({ step: "blueprint", startMode: null })
    })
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
        persisted: {
          step: "install",
          blueprintId,
          specsBypassed: false,
          chatModelId: null,
          startMode: null,
        },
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
