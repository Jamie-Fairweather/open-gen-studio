import { readdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"

/** Packs whose license must be accepted on Hugging Face (so they stay off first-run). */
const KNOWN_GATED_IDS = [
  "sd35-large",
  "sd35-large-turbo",
  "flux-dev",
  "flux-schnell",
  "flux2-dev",
  "krea2-raw",
  "krea2-turbo",
  "ideogram4",
] as const

type ManifestModel = {
  gated?: boolean
  url?: string
  acceptance?: { checkRepo?: string }
}

function readManifest(id: string): { models?: ManifestModel[] } {
  const root = join(process.cwd(), "content/blueprints")
  return JSON.parse(readFileSync(join(root, id, "manifest.json"), "utf8")) as {
    models?: ManifestModel[]
  }
}

describe("official gated manifests", () => {
  it("sets model.acceptance so list_blueprints marks requiresHfToken without probing", () => {
    for (const id of KNOWN_GATED_IDS) {
      expect(
        (readManifest(id).models ?? []).some((m) => m.acceptance?.checkRepo),
        `${id} should name a license to accept on at least one model`
      ).toBe(true)
    }
  })

  it("does not ship ungated Stability SD 3.5 packs", () => {
    const root = join(process.cwd(), "content/blueprints")
    for (const id of readdirSync(root)) {
      if (!id.startsWith("sd35")) continue
      const stability = (readManifest(id).models ?? []).filter((m) =>
        (m.url ?? "").includes("stabilityai/stable-diffusion-3.5")
      )
      expect(stability.length).toBeGreaterThan(0)
      expect(stability.every((m) => m.acceptance?.checkRepo)).toBe(true)
    }
  })
})
