import { describe, expect, it } from "vitest"
import type { SystemSpecs } from "@/lib/host"
import { makeGpuInfo } from "@/test/fixtures"
import type { FirstRunState, FirstRunStep } from "./helpers"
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
    ...partial,
  }
}

function state(
  step: FirstRunStep,
  partial: Partial<FirstRunState> = {}
): FirstRunState {
  return {
    step,
    blueprintId: "krea2-turbo",
    specsBypassed: false,
    chatModelId: null,
    startMode: null,
    ...partial,
  }
}

const CONTINUE: FirstRunWizardEvent = { type: "continue" }
const BACK: FirstRunWizardEvent = { type: "back" }
const mixedGpu = makeGpuInfo({ needsVendorChoice: true })

function next(
  from: FirstRunState,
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

    it("goes Blueprint straight to Install, never asking for a Hugging Face token", () => {
      expect(next(state("blueprint"), CONTINUE).step).toBe("install")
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

    it("returns GPU → Storage, Blueprint → GPU or Storage, Install → Blueprint", () => {
      expect(next(state("gpu"), BACK).step).toBe("storage")
      expect(next(state("blueprint"), BACK).step).toBe("storage")
      expect(next(state("blueprint"), BACK, ctx({ gpu: mixedGpu })).step).toBe(
        "gpu"
      )
      // "Change Blueprint" on Install.
      expect(next(state("install"), BACK).step).toBe("blueprint")
    })

    it("keeps the Blueprint pick when going back", () => {
      expect(
        next(state("install", { blueprintId: "flux2-dev" }), BACK).blueprintId
      ).toBe("flux2-dev")
    })

    it("has no Back on Specs", () => {
      const from = state("specs")
      expect(next(from, BACK, ctx({ specs: weakPc }))).toBe(from)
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

describe("firstRunWizardTransition: the start-mode step (Chat mode on)", () => {
  const chat = ctx({ chatEnabled: true })

  it("comes right after Specs, before Storage", () => {
    expect(next(state("specs"), CONTINUE, chat)).toEqual(
      state("mode", { specsBypassed: true })
    )
    const picked = state("mode", { startMode: "chat" })
    expect(
      next(picked, CONTINUE, ctx({ chatEnabled: true, storageChosen: false }))
        .step
    ).toBe("storage")
    // A folder saved before: on to GPU or Blueprint, as from Storage.
    expect(next(picked, CONTINUE, chat).step).toBe("blueprint")
    expect(
      next(picked, CONTINUE, ctx({ chatEnabled: true, gpu: mixedGpu })).step
    ).toBe("gpu")
  })

  it("needs a pick to go on, and a pick alone doesn't move", () => {
    const noPick = state("mode")
    expect(next(noPick, CONTINUE, chat)).toBe(noPick)
    const picked = next(
      noPick,
      { type: "select-start-mode", startMode: "studio" },
      chat
    )
    expect(picked).toEqual(state("mode", { startMode: "studio" }))
    expect(
      next(picked, { type: "select-start-mode", startMode: "studio" }, chat)
    ).toBe(picked)
  })

  it("goes back from Storage to the start mode, and from there to Specs only on an under-powered PC", () => {
    expect(next(state("storage"), BACK, chat).step).toBe("mode")
    const mode = state("mode", { startMode: "chat" })
    expect(next(mode, BACK, chat)).toBe(mode)
    expect(
      next(
        state("mode", { specsBypassed: true }),
        BACK,
        ctx({ chatEnabled: true, specs: weakPc })
      )
    ).toEqual(state("specs", { specsBypassed: false }))
  })

  it("isn't a step while Chat is off", () => {
    expect(next(state("specs"), CONTINUE).step).toBe("blueprint")
    expect(next(state("storage"), BACK).step).toBe("storage")
  })
})

describe("firstRunWizardTransition: the Chat model step", () => {
  const chat = ctx({ chatEnabled: true })
  const inChat = (step: FirstRunStep, partial: Partial<FirstRunState> = {}) =>
    state(step, { startMode: "chat", ...partial })

  it("starting in Chat goes Blueprint → Chat model → Install", () => {
    expect(next(inChat("blueprint"), CONTINUE, chat).step).toBe("chat-model")
    expect(
      next(inChat("chat-model", { chatModelId: "qwen3.5-9b" }), CONTINUE, chat)
    ).toEqual(inChat("install", { chatModelId: "qwen3.5-9b" }))
  })

  it("starting in Studio skips it both ways", () => {
    const inStudio = (step: FirstRunStep) =>
      state(step, { startMode: "studio" })
    expect(next(inStudio("blueprint"), CONTINUE, chat).step).toBe("install")
    expect(next(inStudio("install"), BACK, chat).step).toBe("blueprint")
  })

  it("can't skip the Chat model step: Continue needs a pick, and nothing else moves on", () => {
    const noPick = inChat("chat-model")
    expect(next(noPick, CONTINUE, chat)).toBe(noPick)
    // Blueprint never jumps past it to Install when starting in Chat.
    expect(next(inChat("blueprint"), CONTINUE, chat).step).not.toBe("install")
    // Picking a model alone doesn't move either.
    const picked = next(
      noPick,
      { type: "select-chat-model", chatModelId: "qwen3.5-4b" },
      chat
    )
    expect(picked).toEqual(inChat("chat-model", { chatModelId: "qwen3.5-4b" }))
  })

  it("ignores re-selecting the same chat model", () => {
    const from = inChat("chat-model", { chatModelId: "qwen3.5-9b" })
    expect(
      next(from, { type: "select-chat-model", chatModelId: "qwen3.5-9b" }, chat)
    ).toBe(from)
  })

  it("goes back Install → Chat model → Blueprint, keeping both picks", () => {
    const install = inChat("install", { chatModelId: "qwen3.5-4b" })
    const chatModel = next(install, BACK, chat)
    expect(chatModel).toEqual(
      inChat("chat-model", { chatModelId: "qwen3.5-4b" })
    )
    expect(next(chatModel, BACK, chat)).toEqual(
      inChat("blueprint", { chatModelId: "qwen3.5-4b" })
    )
  })

  it("skips the Chat model step while Chat is off, whatever the start mode says", () => {
    expect(next(inChat("blueprint"), CONTINUE).step).toBe("install")
    expect(next(inChat("install"), BACK).step).toBe("blueprint")
  })
})

describe("firstRunBackStep", () => {
  it("matches what Back does", () => {
    const steps: FirstRunStep[] = [
      "specs",
      "mode",
      "storage",
      "gpu",
      "blueprint",
      "chat-model",
      "install",
    ]
    for (const context of [
      ctx(),
      ctx({ specs: weakPc, gpu: mixedGpu }),
      ctx({ chatEnabled: true }),
      ctx({ chatEnabled: true, specs: weakPc }),
    ]) {
      for (const startMode of [null, "chat", "studio"] as const) {
        for (const step of steps) {
          const from = state(step, { startMode })
          const back = firstRunBackStep(from, context)
          expect(next(from, BACK, context).step).toBe(back ?? step)
        }
      }
    }
  })

  it("treats unknown specs as no way back to Specs", () => {
    expect(firstRunBackStep(state("storage"), ctx({ specs: null }))).toBeNull()
  })

  it("goes back to Specs from Storage when the GPU can't run its build", () => {
    const uhd = makeGpuInfo({ unsupportedReason: "UHD can't run it." })
    expect(firstRunBackStep(state("storage"), ctx({ gpu: uhd }))).toBe("specs")
    expect(firstRunBackStep(state("storage"), ctx())).toBeNull()
  })
})
