import { describe, expect, it } from "vitest"
import { existsSync, readdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import {
  dropGoneLoras,
  goneLoraName,
  goneLorasNote,
  RETIRED_LORAS,
} from "@/lib/retired-loras"
import { makeLoraPack } from "@/test/fixtures"

const lorasDir = join(process.cwd(), "content", "loras")

describe("RETIRED_LORAS", () => {
  it("only lists packs that are no longer shipped", () => {
    for (const id of Object.keys(RETIRED_LORAS)) {
      expect(existsSync(join(lorasDir, id)), `${id} still ships`).toBe(false)
    }
  })

  it("covers the Official packs #299 removed; every pack left is a Blueprint's helper", () => {
    expect(Object.keys(RETIRED_LORAS).sort()).toEqual([
      "age-slider",
      "cinematic-shot",
      "lenovo-ultrareal",
    ])
    const shipped = readdirSync(lorasDir, { withFileTypes: true }).filter(
      (e) => e.isDirectory() && !e.name.startsWith("_")
    )
    expect(shipped.length).toBeGreaterThan(0)
    for (const dir of shipped) {
      const manifest = JSON.parse(
        readFileSync(join(lorasDir, dir.name, "manifest.json"), "utf8")
      ) as { helperFor?: string[] }
      expect(manifest.helperFor?.length, dir.name).toBeGreaterThan(0)
    }
  })
})

describe("goneLoraName", () => {
  it("names a retired pack, plain or as its Official copy, and anything else by its id", () => {
    expect(goneLoraName("cinematic-shot")).toBe("Cinematic Shot")
    expect(goneLoraName("official@age-slider")).toBe("THE age slider")
    expect(goneLoraName("my-deleted-pack")).toBe("my-deleted-pack")
  })
})

describe("dropGoneLoras", () => {
  it("keeps entries whose pack is listed and names the rest in stack order", () => {
    const packs = [makeLoraPack({ id: "mine" })]
    expect(
      dropGoneLoras(
        [
          { id: "lenovo-ultrareal", strength: 0.85 },
          { id: "mine", strength: 1 },
          { id: "deleted", strength: 1 },
        ],
        packs
      )
    ).toEqual({
      kept: [{ id: "mine", strength: 1 }],
      gone: ["Lenovo UltraReal", "deleted"],
    })
    expect(dropGoneLoras([], packs)).toEqual({ kept: [], gone: [] })
  })
})

describe("goneLorasNote", () => {
  it("says plainly what was left out", () => {
    expect(goneLorasNote([])).toBe("")
    expect(goneLorasNote(["Cinematic Shot"])).toBe(
      "The LoRA Cinematic Shot isn't available any more, so it was left out."
    )
    expect(goneLorasNote(["A", "B", "C"])).toBe(
      "The LoRAs A, B and C aren't available any more, so they were left out."
    )
  })
})
