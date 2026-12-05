import { describe, expect, it } from "vitest"
import type { Blueprint } from "@/lib/generated/bindings"
import {
  fallbackForMissingBlueprint,
  RETIRED_BLUEPRINTS,
} from "@/lib/retired-blueprints"
import { readdirSync } from "node:fs"
import { join } from "node:path"

/** Official Blueprint ids shipped in this checkout (content/blueprints/<id>). */
const shippedIds = readdirSync(join(process.cwd(), "content", "blueprints"), {
  withFileTypes: true,
})
  .filter((e) => e.isDirectory() && !e.name.startsWith("_"))
  .map((e) => e.name)

function bp(id: string, installed: boolean, category = "image"): Blueprint {
  return {
    id,
    name: id.toUpperCase(),
    category,
    modelCount: 1,
    modelsReady: installed ? 1 : 0,
  } as unknown as Blueprint
}

describe("fallbackForMissingBlueprint", () => {
  it("does nothing when the saved Blueprint is unset or still listed", () => {
    const list = [bp("flux2-klein-4b", true)]
    expect(fallbackForMissingBlueprint(list, null)).toBeNull()
    expect(fallbackForMissingBlueprint(list, "flux2-klein-4b")).toBeNull()
  })

  it("moves a retired Blueprint to its installed successor", () => {
    const list = [bp("z-image-turbo", true), bp("flux2-klein-4b", true)]
    expect(fallbackForMissingBlueprint(list, "flux-schnell")).toEqual({
      id: "flux2-klein-4b",
      missingName: "Flux.1 Schnell",
    })
  })

  it("uses the usual default when the successor isn't installed", () => {
    const list = [bp("flux2-klein-4b", false), bp("z-image-turbo", true)]
    expect(fallbackForMissingBlueprint(list, "flux-schnell")).toEqual({
      id: "z-image-turbo",
      missingName: "Flux.1 Schnell",
    })
  })

  it("names an unknown missing Blueprint (e.g. a deleted Mine pack) by its id", () => {
    const list = [bp("z-image-turbo", true)]
    expect(fallbackForMissingBlueprint(list, "my-pack")).toEqual({
      id: "z-image-turbo",
      missingName: "my-pack",
    })
  })

  it("returns no pick when the Catalog is empty", () => {
    expect(fallbackForMissingBlueprint([], "sd15")).toEqual({
      id: null,
      missingName: "Stable Diffusion 1.5",
    })
  })
})

describe("RETIRED_BLUEPRINTS", () => {
  it("only lists Blueprints that are no longer shipped, with successors that are", () => {
    for (const [id, retired] of Object.entries(RETIRED_BLUEPRINTS)) {
      expect(shippedIds, `${id} is still shipped`).not.toContain(id)
      expect(shippedIds, `${id}'s successor`).toContain(retired.successor)
    }
  })
})
