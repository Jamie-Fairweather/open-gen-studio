import { describe, expect, it } from "vitest"
import { FALLBACK_ARCH_DEFAULTS } from "@/lib/generated/bindings"
import {
  archDefaults,
  archLabel,
  isRecipeArch,
  loraVariantFor,
  lorasCompatible,
  RECIPE_ARCH_DEFAULTS,
  RECIPE_ARCHES,
} from "./arch"

describe("LoRA families", () => {
  it("shares LoRAs across SDXL, Pony and Illustrious only", () => {
    for (const model of ["sdxl", "pony", "illustrious"]) {
      for (const lora of ["sdxl", "pony", "illustrious"]) {
        expect(lorasCompatible(lora, model), `${lora} on ${model}`).toBe(true)
      }
    }
    expect(lorasCompatible("sd15", "sdxl")).toBe(false)
    expect(lorasCompatible("flux", "flux2")).toBe(false)
    expect(lorasCompatible("flux", "chroma")).toBe(false)
    expect(lorasCompatible("legacy", "legacy")).toBe(true)
    expect(lorasCompatible("legacy", "sdxl")).toBe(false)
  })

  it("picks the arch's own variant first, else its family's", () => {
    const xl = { arch: "sdxl", file: "xl" }
    const pony = { arch: "pony", file: "pony" }
    expect(loraVariantFor([xl, pony], "pony")).toBe(pony)
    expect(loraVariantFor([xl], "pony")).toBe(xl)
    expect(loraVariantFor([pony], "illustrious")).toBe(pony)
    expect(loraVariantFor([xl], "sd15")).toBeNull()
  })

  it("labels arches from the Rust profile", () => {
    expect(archLabel("flux")).toBe("Flux.1")
    expect(archLabel("illustrious")).toBe("Illustrious (v-pred)")
    expect(archLabel("future-arch")).toBe("future-arch")
  })
})

describe("isRecipeArch", () => {
  it("accepts known arches and rejects others", () => {
    expect(isRecipeArch(RECIPE_ARCHES[0])).toBe(true)
    expect(isRecipeArch("not-an-arch")).toBe(false)
  })
})

describe("archDefaults", () => {
  it("has a Rust row for every arch", () => {
    for (const arch of RECIPE_ARCHES) {
      expect(archDefaults(arch)).toBe(RECIPE_ARCH_DEFAULTS[arch])
    }
  })

  it("gives unknown or missing arches the compiler's fallback row", () => {
    expect(archDefaults("nope")).toBe(FALLBACK_ARCH_DEFAULTS)
    expect(archDefaults(null)).toBe(FALLBACK_ARCH_DEFAULTS)
    expect(archDefaults()).toBe(FALLBACK_ARCH_DEFAULTS)
  })

  it("keeps fractional CFG and template values (no integer rounding)", () => {
    expect(archDefaults("qwen-image").cfg).toBe(2.5)
    expect(archDefaults("chroma")).toMatchObject({
      cfg: 3.5,
      scheduler: "beta",
    })
    expect(archDefaults("sd3.5")).toMatchObject({
      cfg: 4,
      steps: 20,
      scheduler: "sgm_uniform",
    })
    expect(archDefaults("flux2").guidance).toBe(4)
  })
})
