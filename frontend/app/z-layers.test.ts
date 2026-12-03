import { readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"

/** The named `--z-*` stacking layers from globals.css. */
function zLayers(): Record<string, number> {
  const css = readFileSync(
    join(process.cwd(), "frontend/app/globals.css"),
    "utf8"
  )
  const layers: Record<string, number> = {}
  for (const [, name, value] of css.matchAll(/--z-([a-z-]+):\s*(\d+)\s*;/g)) {
    layers[name!] = Number(value)
  }
  return layers
}

describe("z-index layers", () => {
  it("puts toasts above every full-screen overlay", () => {
    const z = zLayers()
    for (const overlay of ["onboarding", "startup", "data-move"]) {
      expect(z[overlay], overlay).toBeTypeOf("number")
      expect(z.toast, `toast above ${overlay}`).toBeGreaterThan(z[overlay]!)
    }
  })

  it("keeps the splash above setup so it can hand off without a flash", () => {
    const z = zLayers()
    expect(z.startup).toBeGreaterThan(z.onboarding!)
  })
})
