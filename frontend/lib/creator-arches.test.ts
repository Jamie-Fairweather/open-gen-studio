import { describe, expect, it } from "vitest"
import { ARCHES, ARCH_ITEMS, isArchId } from "./creator-arches"
import { RECIPE_ARCH_DEFAULTS, RECIPE_ARCHES } from "./arch"

describe("creator-arches", () => {
  it("exports arch registry, select items, and isArchId", () => {
    expect(ARCHES.length).toBeGreaterThan(0)
    expect(ARCH_ITEMS).toEqual(
      ARCHES.map((a) => ({ label: a.label, value: a.id }))
    )
    for (const arch of ARCHES) {
      expect(isArchId(arch.id)).toBe(true)
      expect(arch.slots.length).toBeGreaterThan(0)
      expect(arch.defaults.width).toBeGreaterThan(0)
    }
    expect(isArchId("not-an-arch")).toBe(false)
    expect(ARCHES.every((a) => RECIPE_ARCHES.includes(a.id))).toBe(true)
  })

  it("takes sampler, scheduler and generate defaults from the Rust table", () => {
    for (const arch of ARCHES) {
      const stock = RECIPE_ARCH_DEFAULTS[arch.id]
      expect(arch.sampler, arch.id).toBe(stock.sampler)
      expect(arch.scheduler, arch.id).toBe(stock.scheduler)
      expect(arch.defaults, arch.id).toMatchObject({
        width: stock.size,
        height: stock.size,
        steps: stock.steps,
        cfg: stock.cfg,
        seed: 0,
      })
      expect(arch.usesGuidance, arch.id).toBe(stock.guidance != null)
      expect(arch.defaults.guidance, arch.id).toBe(stock.guidance ?? undefined)
    }
  })
})
