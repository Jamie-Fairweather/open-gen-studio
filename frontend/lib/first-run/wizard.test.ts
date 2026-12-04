import { describe, expect, it } from "vitest"
import type { SystemSpecs } from "@/lib/host"
import { makeGpuInfo } from "@/test/fixtures"
import type { OnboardingState, OnboardingStep } from "./helpers"
import {
  firstRunBackStep,
  firstRunWizardTransition,
  type FirstRunWizardContext,
  type FirstRunWizardEvent,
} from "./wizard"

const GB = 1024 ** 3
const strongPc: SystemSpecs = {
  ramBytes: 32 * GB,
  vramBytes: 12 * GB,
  gpuName: "RTX",
}
const weakPc: SystemSpecs = {
  ramBytes: 8 * GB,
  vramBytes: 2 * GB,
  gpuName: "Iris Xe",
}

function ctx(partial: Partial<FirstRunWizardContext> = {}) {
  return {
    gpu: makeGpuInfo({ needsVendorChoice: false }),
    specs: strongPc,
    storageChosen: true,
    hasHfToken: false,
    ...partial,
  }
}

function state(
  step: OnboardingStep,
  partial: Partial<OnboardingState> = {}
): OnboardingState {
  return { step, blueprintId: "krea2-turbo", specsBypassed: false, ...partial }
}

const CONTINUE: FirstRunWizardEvent = { type: "continue" }
const BACK: FirstRunWizardEvent = { type: "back" }
const mixedGpu = makeGpuInfo({ needsVendorChoice: true })

function next(
  from: OnboardingState,
  event: FirstRunWizardEvent,
  context = ctx()
) {
  return firstRunWizardTransition(from, event, context)
}

describe("firstRunWizardTransition", () => {
  describe("continue", () => {
    it("leaves Specs for Storage when no folder was chosen, and records the bypass", () => {
      expect(
        next(state("specs"), CONTINUE, ctx({ storageChosen: false }))
      ).toEqual(state("storage", { specsBypassed: true }))
    })

    it("leaves Specs past a chosen folder to GPU or Blueprint", () => {
      expect(next(state("specs"), CONTINUE).step).toBe("blueprint")
      expect(next(state("specs"), CONTINUE, ctx({ gpu: mixedGpu })).step).toBe(
        "gpu"
      )
    })

    it("goes Storage → GPU only when the PC needs a vendor pick", () => {
      expect(next(state("storage"), CONTINUE).step).toBe("blueprint")
      expect(
        next(state("storage"), CONTINUE, ctx({ gpu: mixedGpu })).step
      ).toBe("gpu")
      expect(next(state("gpu"), CONTINUE, ctx({ gpu: mixedGpu })).step).toBe(
        "blueprint"
      )
    })

    it("goes Blueprint → HF, or straight to Install with a saved token", () => {
      expect(next(state("blueprint"), CONTINUE).step).toBe("hf")
      expect(
        next(state("blueprint"), CONTINUE, ctx({ hasHfToken: true })).step
      ).toBe("install")
      expect(next(state("hf"), CONTINUE).step).toBe("install")
    })

    it("needs a Blueprint pick to leave Blueprint", () => {
      const noPick = state("blueprint", { blueprintId: null })
      expect(next(noPick, CONTINUE)).toBe(noPick)
    })

    it("has nowhere to go from Install", () => {
      const install = state("install")
      expect(next(install, CONTINUE)).toBe(install)
    })

    it("keeps the Specs bypass on later steps", () => {
      expect(
        next(state("storage", { specsBypassed: true }), CONTINUE).specsBypassed
      ).toBe(true)
    })
  })

  describe("back", () => {
    it("returns from Storage to Specs only on an under-powered PC, clearing the bypass", () => {
      const storage = state("storage", { specsBypassed: true })
      expect(next(storage, BACK)).toBe(storage)
      expect(next(storage, BACK, ctx({ specs: weakPc }))).toEqual(
        state("specs", { specsBypassed: false })
      )
    })

    it("returns GPU → Storage, Blueprint → GPU or Storage, HF → Blueprint", () => {
      expect(next(state("gpu"), BACK).step).toBe("storage")
      expect(next(state("blueprint"), BACK).step).toBe("storage")
      expect(next(state("blueprint"), BACK, ctx({ gpu: mixedGpu })).step).toBe(
        "gpu"
      )
      expect(next(state("hf"), BACK).step).toBe("blueprint")
    })

    it("keeps the Blueprint pick when going back", () => {
      expect(
        next(state("hf", { blueprintId: "flux2-dev" }), BACK).blueprintId
      ).toBe("flux2-dev")
    })

    it("has no Back on Specs or Install", () => {
      for (const step of ["specs", "install"] as const) {
        const from = state(step)
        expect(next(from, BACK, ctx({ specs: weakPc }))).toBe(from)
      }
    })
  })

  it("selects a Blueprint without moving, and ignores re-selecting the same one", () => {
    const from = state("blueprint")
    expect(
      next(from, { type: "select-blueprint", blueprintId: "flux2-dev" })
    ).toEqual(state("blueprint", { blueprintId: "flux2-dev" }))
    expect(
      next(from, { type: "select-blueprint", blueprintId: "krea2-turbo" })
    ).toBe(from)
  })
})

describe("firstRunBackStep", () => {
  it("matches what Back does", () => {
    const steps: OnboardingStep[] = [
      "specs",
      "storage",
      "gpu",
      "blueprint",
      "hf",
      "install",
    ]
    for (const context of [ctx(), ctx({ specs: weakPc, gpu: mixedGpu })]) {
      for (const step of steps) {
        const back = firstRunBackStep(step, context)
        const moved = next(state(step), BACK, context)
        expect(moved.step).toBe(back ?? step)
      }
    }
  })

  it("treats unknown specs as no way back to Specs", () => {
    expect(firstRunBackStep("storage", ctx({ specs: null }))).toBeNull()
  })

  it("goes back to Specs from Storage when the GPU can't run its build", () => {
    const uhd = makeGpuInfo({ unsupportedReason: "UHD can't run it." })
    expect(firstRunBackStep("storage", ctx({ gpu: uhd }))).toBe("specs")
    expect(firstRunBackStep("storage", ctx())).toBeNull()
  })
})
