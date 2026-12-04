import { describe, expect, it } from "vitest"
import { FALLBACK_ARCH_DEFAULTS } from "@/lib/generated/bindings"
import {
  archDefaults,
  isRecipeArch,
  RECIPE_ARCH_DEFAULTS,
  RECIPE_ARCHES,
} from "./arch"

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
