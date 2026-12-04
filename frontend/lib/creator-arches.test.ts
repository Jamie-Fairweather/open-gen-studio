import { readdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"
import { ARCHES, ARCH_ITEMS, isArchId } from "./creator-arches"
import { RECIPE_ARCH_DEFAULTS, RECIPE_ARCHES } from "./arch"
import { draftDefaultsError } from "@/components/creator/recipe-form-helpers"

/** `path/filename` → download URL for every file a shipped Blueprint downloads. */
function officialDownloads(): Map<string, string> {
  const root = join(process.cwd(), "content/blueprints")
  const out = new Map<string, string>()
  for (const id of readdirSync(root)) {
    if (id.startsWith("_")) continue
    const file = join(root, id, "manifest.json")
    let raw: string
    try {
      raw = readFileSync(file, "utf8")
    } catch {
      continue
    }
    const manifest = JSON.parse(raw) as {
      models?: { path: string; filename: string; url?: string }[]
    }
    for (const m of manifest.models ?? []) {
      if (m.url) out.set(`${m.path.replace(/\/+$/, "")}/${m.filename}`, m.url)
    }
  }
  return out
}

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

  it("stock Steps, CFG and Guidance fit the ranges the Creator form allows", () => {
    for (const arch of ARCHES) {
      const draft = {
        steps: arch.defaults.steps,
        cfg: arch.defaults.cfg,
        guidance: arch.defaults.guidance ?? null,
      }
      expect(draftDefaultsError(arch, draft), arch.id).toBeNull()
    }
  })

  it("says Illustrious is v-pred only and points eps checkpoints at SDXL", () => {
    // The backend always adds ModelSamplingDiscrete v_prediction for `illustrious`.
    const illustrious = ARCHES.find((a) => a.id === "illustrious")!
    expect(illustrious.label).toBe("Illustrious (v-pred)")
    expect(illustrious.hint).toMatch(/eps/)
    expect(illustrious.hint).toMatch(/SDXL/)
  })

  it("tells SD 3.5 users its default downloads need a Hugging Face token", () => {
    const sd35 = ARCHES.find((a) => a.id === "sd3.5")!
    expect(
      sd35.slots.some((s) =>
        s.defaultUrl?.startsWith("https://huggingface.co/stabilityai/")
      )
    ).toBe(true)
    expect(sd35.modelsHint).toMatch(/Hugging Face token/)
  })

  it("prefills shared files from the same URL the Official Blueprints use", () => {
    // One file on disk (e.g. vae/ae.safetensors) must come from one source.
    const official = officialDownloads()
    let shared = 0
    for (const arch of ARCHES) {
      for (const slot of arch.slots) {
        if (!slot.defaultUrl) continue
        const filename = slot.defaultUrl.split("/").pop()
        const officialUrl = official.get(`${slot.path}/${filename}`)
        if (officialUrl === undefined) continue
        shared++
        expect(slot.defaultUrl, `${arch.id} ${slot.role}`).toBe(officialUrl)
      }
    }
    expect(shared).toBeGreaterThan(5)
  })

  it("prefills Hugging Face links that name a commit, not a branch", () => {
    // A branch link (`resolve/main`) serves whatever was uploaded last; the Official
    // Blueprints pin commits, and the defaults must match them (see the test above).
    let checked = 0
    for (const arch of ARCHES) {
      for (const slot of arch.slots) {
        if (!slot.defaultUrl?.startsWith("https://huggingface.co/")) continue
        checked++
        expect(slot.defaultUrl, `${arch.id} ${slot.role}`).toMatch(
          /^https:\/\/huggingface\.co\/[^/]+\/[^/]+\/resolve\/[0-9a-f]{40}\/./
        )
      }
    }
    expect(checked).toBeGreaterThan(5)
  })
})
