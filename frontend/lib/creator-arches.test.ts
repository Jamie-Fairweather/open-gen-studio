import { readdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"
import {
  ARCHES,
  ARCH_ITEMS,
  archDefFor,
  isArchId,
  keepsModels,
  type ArchDef,
} from "./creator-arches"
import {
  RECIPE_ARCH_DEFAULTS,
  RECIPE_ARCH_PROFILES,
  RECIPE_ARCHES,
} from "./arch"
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
      ARCHES.map((a) => ({ label: a.label, value: a.key }))
    )
    for (const arch of ARCHES) {
      expect(isArchId(arch.id)).toBe(true)
      expect(arch.slots.length).toBeGreaterThan(0)
      expect(arch.defaults.width).toBeGreaterThan(0)
    }
    expect(isArchId("not-an-arch")).toBe(false)
    expect(ARCHES.every((a) => RECIPE_ARCHES.includes(a.id))).toBe(true)
    expect(new Set(ARCHES.map((a) => a.key)).size).toBe(ARCHES.length)
  })

  it("has one row per Rust arch, plus one per variant, and nothing else", () => {
    const expected = RECIPE_ARCHES.flatMap((id) => [
      id,
      ...RECIPE_ARCH_PROFILES[id].variants.map((v) => `${id}:${v.value}`),
    ])
    expect(ARCHES.map((a) => a.key)).toEqual(expected)
    for (const arch of ARCHES) {
      const profile = RECIPE_ARCH_PROFILES[arch.id]
      const variant = profile.variants.find(
        (v) => v.key === arch.variant?.key && v.value === arch.variant?.value
      )
      expect(
        arch.slots.map((s) => s.role),
        arch.key
      ).toEqual(profile.slots.map((s) => s.role))
      expect(arch.capabilities, arch.key).toEqual(
        variant?.capabilities ?? profile.capabilities
      )
      expect(
        arch.slots.map((s) => s.defaultUrl ?? null),
        arch.key
      ).toEqual(
        (variant?.slots ?? profile.slots).map((s) => s.defaultUrl ?? null)
      )
    }
  })

  it("takes sampler, scheduler and generate defaults from the Rust table", () => {
    for (const arch of ARCHES.filter((a) => a.variant == null)) {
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

  it("offers Flux.1 Schnell with its own steps and no guidance", () => {
    const schnell = ARCHES.find((a) => a.key === "flux:schnell")!
    expect(schnell).toMatchObject({
      id: "flux",
      label: "Flux.1 Schnell",
      usesGuidance: false,
      cfgFixed: true,
      variant: { key: "fluxVariant", value: "schnell" },
    })
    expect(schnell.defaults.steps).toBe(4)
    expect(schnell.defaults.guidance).toBeUndefined()
    expect(archDefFor("flux", { fluxVariant: "schnell" })?.key).toBe(
      "flux:schnell"
    )
    expect(archDefFor("flux", { steps: 20 })?.key).toBe("flux")
    expect(archDefFor("flux2", { fluxVariant: "schnell" })?.key).toBe("flux2")
    expect(archDefFor("future-arch", {})).toBeNull()
  })

  it("offers Flux.2 [klein] with 4 steps, Z-Image's text encoder and no LoRAs", () => {
    const klein = ARCHES.find((a) => a.key === "flux2:klein")!
    const flux2 = ARCHES.find((a) => a.key === "flux2")!
    const zImage = ARCHES.find((a) => a.key === "z-image")!
    expect(klein).toMatchObject({
      id: "flux2",
      label: "Flux.2 [klein]",
      usesGuidance: false,
      cfgFixed: true,
      capabilities: { negative: false, loras: false },
      variant: { key: "flux2Variant", value: "klein" },
    })
    expect(klein.hint).toMatch(/commercial/)
    expect(klein.hint).toMatch(/LoRAs don't work/)
    expect(klein.defaults.steps).toBe(4)
    expect(klein.defaults.guidance).toBeUndefined()
    // Same roles as Flux.2, so the compiler finds them; other stock downloads.
    expect(klein.slots.map((s) => s.role)).toEqual(
      flux2.slots.map((s) => s.role)
    )
    const url = (arch: ArchDef, role: string) =>
      arch.slots.find((s) => s.role === role)?.defaultUrl
    expect(url(klein, "clip")).toBe(url(zImage, "text_encoder"))
    expect(url(klein, "clip")).not.toBe(url(flux2, "clip"))
    // The full Flux.2 VAE Ideogram 4 shares; Flux.2 Dev decodes with the small decoder.
    const ideogram = ARCHES.find((a) => a.key === "ideogram4")!
    expect(url(klein, "vae")).toBe(url(ideogram, "vae"))
    expect(url(flux2, "vae")).toMatch(
      /full_encoder_small_decoder\.safetensors$/
    )
    expect(flux2.capabilities.loras).toBe(true)
    expect(archDefFor("flux2", { flux2Variant: "klein" })?.key).toBe(
      "flux2:klein"
    )
    expect(archDefFor("flux", { flux2Variant: "klein" })?.key).toBe("flux")
  })

  it("keeps the entered models only between rows with the same slots", () => {
    const row = (key: string) => ARCHES.find((a) => a.key === key)!
    expect(keepsModels(row("flux"), row("flux:schnell"))).toBe(true)
    expect(keepsModels(row("flux:schnell"), row("flux"))).toBe(true)
    expect(keepsModels(row("flux2"), row("flux2:klein"))).toBe(false)
    expect(keepsModels(row("flux2:klein"), row("flux2"))).toBe(false)
    // Same slot shapes, but another model family.
    expect(keepsModels(row("sdxl"), row("sd15"))).toBe(false)
  })

  it("gives every new Blueprint the arch settings its compiler reads", () => {
    const zImage = ARCHES.find((a) => a.key === "z-image")!
    expect(zImage.tuning).toEqual({
      clipType: "lumina2",
      weightDtype: "default",
      auraShift: 3,
    })
    expect(ARCHES.find((a) => a.key === "sd3.5")!.tuning).toEqual({
      sd3Shift: 3,
    })
    expect(ARCHES.find((a) => a.key === "sdxl")!.tuning).toEqual({})
  })

  it("keeps a zero arch setting instead of dropping it (Ideogram 4 mu)", () => {
    expect(RECIPE_ARCH_PROFILES.ideogram4.tuning.mu).toBe(0)
    expect(ARCHES.find((a) => a.key === "ideogram4")!.tuning).toEqual({
      weightDtype: "default",
      mu: 0,
      std: 1.75,
      cfgOverride: 3,
      cfgOverrideStart: 0.7,
      cfgOverrideEnd: 1,
    })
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
        const filename =
          slot.defaultFilename ?? slot.defaultUrl.split("/").pop()
        const officialUrl = official.get(`${slot.path}/${filename}`)
        if (officialUrl === undefined) continue
        shared++
        expect(slot.defaultUrl, `${arch.id} ${slot.role}`).toBe(officialUrl)
      }
    }
    expect(shared).toBeGreaterThan(5)
  })

  it("offers FLUX 3 with its own VAE name, 16 steps at CFG 1 and Edit", () => {
    const flux3 = ARCHES.find((a) => a.key === "flux3")!
    expect(flux3).toMatchObject({
      id: "flux3",
      label: "FLUX 3",
      usesGuidance: false,
      cfgFixed: false,
      sampler: "euler",
      scheduler: "simple",
      capabilities: { negative: false, loras: true },
      tuning: { clipType: "flux3", weightDtype: "default" },
      variant: null,
    })
    expect(flux3.defaults).toMatchObject({ steps: 16, cfg: 1 })
    expect(flux3.modelsHint).toMatch(/Hugging Face token/)
    expect(RECIPE_ARCH_PROFILES.flux3.edit).toBe("referenceMultiLatent")
    // Upstream names FLUX 3's VAE `flux2-vae.safetensors`; saved under that name it would
    // overwrite the Flux.2 VAE Flux.2 [klein] and Ideogram 4 use.
    const vae = flux3.slots.find((s) => s.role === "vae")!
    expect(vae.defaultUrl).toMatch(/\/vae\/flux2-vae\.safetensors$/)
    expect(vae.defaultFilename).toBe("flux3-vae.safetensors")
    const klein = ARCHES.find((a) => a.key === "flux2:klein")!
    expect(klein.slots.find((s) => s.role === "vae")!.defaultFilename).toBe(
      undefined
    )
  })

  it("offers MOSS-Image, ERNIE-Image and Qwen Image 2.1 with their template settings", () => {
    const arch = (key: string) => ARCHES.find((a) => a.key === key)!
    expect(arch("moss-image")).toMatchObject({
      label: "MOSS-Image",
      sampler: "er_sde",
      scheduler: "simple",
      capabilities: { negative: true, loras: true },
      tuning: { clipType: "moss_image", skipLayers: "22" },
    })
    expect(arch("moss-image").defaults).toMatchObject({ steps: 25, cfg: 2.5 })
    expect(arch("ernie-image")).toMatchObject({
      label: "ERNIE-Image",
      tuning: { clipType: "flux2", weightDtype: "default" },
    })
    expect(arch("ernie-image").defaults).toMatchObject({ steps: 8, cfg: 1 })
    // ERNIE-Image reads the Flux.2 VAE file Flux.2 [klein] and Ideogram 4 download.
    const vae = (key: string) =>
      arch(key).slots.find((s) => s.role === "vae")!.defaultUrl
    expect(vae("ernie-image")).toBe(vae("flux2:klein"))
    expect(vae("ernie-image")).toBe(vae("ideogram4"))
  })

  it("offers Ideogram 4.6 with the template's 12 steps, its schedule and no CFG", () => {
    const ideogram46 = ARCHES.find((a) => a.key === "ideogram4.6")!
    expect(ideogram46).toMatchObject({
      id: "ideogram4.6",
      label: "Ideogram 4.6",
      usesGuidance: false,
      // One pass per step through a BasicGuider: there is no CFG to edit.
      cfgFixed: true,
      sampler: "euler",
      capabilities: { negative: false, loras: true },
      tuning: {
        clipType: "ideogram4",
        weightDtype: "default",
        mu: 1.25,
        std: 2.25,
        alpha: 0.25,
      },
      variant: null,
    })
    expect(ideogram46.defaults).toMatchObject({
      width: 1440,
      height: 1440,
      steps: 12,
    })
    expect(ideogram46.modelsHint).toMatch(/Hugging Face token/)
    expect(ideogram46.slots.map((s) => s.role)).toEqual([
      "unet",
      "text_encoder",
      "vae",
    ])
    // Ideogram 4's VAE file; Ideogram 4 itself keeps its CFG.
    const vae = (key: string) =>
      ARCHES.find((a) => a.key === key)!.slots.find((s) => s.role === "vae")!
        .defaultUrl
    expect(vae("ideogram4.6")).toBe(vae("ideogram4"))
    expect(ARCHES.find((a) => a.key === "ideogram4")!.cfgFixed).toBe(false)
    expect(
      ARCHES.filter((a) => !RECIPE_ARCH_PROFILES[a.id].hasCfg).map((a) => a.key)
    ).toEqual(["ideogram4.6"])
  })

  it("labels Qwen Image 2.1 research only wherever the arch is picked", () => {
    // Qwen Research License: non-commercial.
    const qwen21 = ARCHES.find((a) => a.key === "qwen-image-2.1")!
    expect(qwen21.label).toBe("Qwen Image 2.1 (research only)")
    expect(qwen21.hint).toMatch(/non-commercial use only/)
    expect(qwen21.modelsHint).toMatch(/Qwen Research License/)
    expect(ARCH_ITEMS.find((i) => i.value === "qwen-image-2.1")?.label).toBe(
      "Qwen Image 2.1 (research only)"
    )
    expect(qwen21.defaults).toMatchObject({ steps: 25, cfg: 1 })
    expect(qwen21.tuning).toMatchObject({
      clipType: "qwen_image",
      cacheDevice: "auto",
      cacheDtype: "default",
    })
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
