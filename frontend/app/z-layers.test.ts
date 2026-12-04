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

  it("shows the crash screen over every overlay but under toasts", () => {
    const z = zLayers()
    for (const overlay of ["onboarding", "startup", "data-move"]) {
      expect(z.crash, overlay).toBeGreaterThan(z[overlay]!)
    }
    expect(z.toast).toBeGreaterThan(z.crash!)
  })

  it("opens the right-click menu above overlays and toasts", () => {
    const z = zLayers()
    for (const layer of ["onboarding", "startup", "data-move", "toast"]) {
      expect(z["context-menu"], layer).toBeGreaterThan(z[layer]!)
    }
  })
})

describe("titlebar clearance", () => {
  const read = (file: string) => readFileSync(join(process.cwd(), file), "utf8")

  it("defines the titlebar height once and the titlebar uses it", () => {
    expect(read("frontend/app/globals.css")).toMatch(
      /--titlebar-height:\s*[\d.]+rem;/
    )
    expect(read("frontend/components/shell/titlebar.tsx")).toContain(
      "h-(--titlebar-height)"
    )
  })

  it("starts modal backdrops below the titlebar so the window stays movable and closable", () => {
    for (const file of [
      "frontend/components/ui/dialog.tsx",
      "frontend/components/ui/alert-dialog.tsx",
      "frontend/components/ui/sheet.tsx",
      "frontend/components/workspace/image-lightbox.tsx",
    ]) {
      const src = read(file)
      // Every full-window layer (backdrop, viewport) clears the titlebar.
      expect(src, file).not.toMatch(/"fixed inset-0 z-50/)
      expect(src, file).toContain("top-(--titlebar-height)")
    }
  })
})
