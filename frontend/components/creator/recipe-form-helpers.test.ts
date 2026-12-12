import { describe, expect, it } from "vitest"
import { ARCHES, type ArchDef } from "@/lib/creator-arches"
import { SAVED_DEFAULT_RANGES } from "@/lib/generated/bindings"
import {
  DEFAULT_RANGES,
  defaultFieldError,
  defaultsForSave,
  draftDefaultsError,
  draftsForArch,
  editedDefaultKeys,
  filenameFromUrl,
  hasEnteredModelUrls,
  loadedDefault,
  needsProviderResolve,
  slotFilename,
  splitSavedModels,
} from "./recipe-form-helpers"

describe("DEFAULT_RANGES", () => {
  it("are the saved-default ranges Rust defines next to the Generate controls", () => {
    expect(DEFAULT_RANGES).toBe(SAVED_DEFAULT_RANGES)
    expect(Object.keys(DEFAULT_RANGES).sort()).toEqual([
      "cfg",
      "guidance",
      "steps",
    ])
  })

  it("take every arch's own default, so a fresh pack can always be saved", () => {
    for (const arch of ARCHES) {
      expect(
        draftDefaultsError(arch, {
          steps: arch.defaults.steps,
          cfg: arch.defaults.cfg,
          guidance: arch.defaults.guidance ?? null,
        }),
        arch.key
      ).toBeNull()
    }
  })
})

describe("defaultFieldError", () => {
  it("refuses empty, zero, negative, fractional steps and out-of-range values", () => {
    const { steps, cfg } = DEFAULT_RANGES
    expect(defaultFieldError(steps, null)).toBe(
      "Steps needs a value from 1 to 150"
    )
    expect(defaultFieldError(steps, Number.NaN)).toBe(
      "Steps needs a value from 1 to 150"
    )
    expect(defaultFieldError(steps, 0)).toBe("Steps must be from 1 to 150")
    expect(defaultFieldError(steps, -4)).toBe("Steps must be from 1 to 150")
    expect(defaultFieldError(steps, 151)).toBe("Steps must be from 1 to 150")
    expect(defaultFieldError(steps, 2.5)).toBe(
      "Steps must be a whole number from 1 to 150"
    )
    expect(defaultFieldError(steps, 1)).toBeNull()
    expect(defaultFieldError(cfg, 0.5)).toBe("CFG must be from 1 to 30")
    expect(defaultFieldError(cfg, 4.5)).toBeNull()
  })
})

describe("draftDefaultsError", () => {
  const sdxl = ARCHES.find((a) => a.id === "sdxl")!
  const flux = ARCHES.find((a) => a.id === "flux")!

  it("checks only the fields the arch shows", () => {
    // CFG arch: guidance is hidden and never saved.
    expect(
      draftDefaultsError(sdxl, { steps: 20, cfg: 7, guidance: null })
    ).toBe(null)
    expect(draftDefaultsError(sdxl, { steps: 20, cfg: 0, guidance: 3 })).toBe(
      "CFG must be from 1 to 30"
    )
    // Guidance arch: CFG is hidden (saved as 1).
    expect(
      draftDefaultsError(flux, { steps: 20, cfg: null, guidance: 3.5 })
    ).toBeNull()
    expect(draftDefaultsError(flux, { steps: 20, cfg: 7, guidance: -1 })).toBe(
      "Guidance must be from 1 to 30"
    )
    // Steps first.
    expect(
      draftDefaultsError(flux, { steps: null, cfg: 7, guidance: -1 })
    ).toBe("Steps needs a value from 1 to 150")
  })
})

describe("loadedDefault", () => {
  it("keeps a usable saved value and replaces anything else with the fallback", () => {
    expect(loadedDefault("steps", 30, 20)).toBe(30)
    expect(loadedDefault("steps", "12", 20)).toBe(12)
    expect(loadedDefault("steps", 0, 20)).toBe(20)
    expect(loadedDefault("steps", null, 20)).toBe(20)
    expect(loadedDefault("steps", undefined, 20)).toBe(20)
    expect(loadedDefault("steps", "bad", 20)).toBe(20)
    expect(loadedDefault("cfg", -2, 7)).toBe(7)
    expect(loadedDefault("guidance", 3.5, 4)).toBe(3.5)
  })
})

describe("hasEnteredModelUrls", () => {
  const zImage = ARCHES.find((a) => a.id === "z-image")!

  it("is false for the prefilled defaults and empty rows", () => {
    expect(hasEnteredModelUrls(zImage, draftsForArch(zImage))).toBe(false)
    const cleared = draftsForArch(zImage).map((m) => ({ ...m, url: " " }))
    expect(hasEnteredModelUrls(zImage, cleared)).toBe(false)
  })

  it("is true once a row holds a URL that is not its default", () => {
    const drafts = draftsForArch(zImage)
    drafts[0] = { ...drafts[0], url: "https://cdn.example/unet.safetensors" }
    expect(hasEnteredModelUrls(zImage, drafts)).toBe(true)

    // A changed default counts too: it is the user's choice now.
    const vae = draftsForArch(zImage).map((m) =>
      m.role === "vae"
        ? { ...m, url: "https://cdn.example/vae.safetensors" }
        : m
    )
    expect(hasEnteredModelUrls(zImage, vae)).toBe(true)
  })
})

describe("splitSavedModels", () => {
  it("fills each slot with the first model of its role and keeps the rest", () => {
    const zImage = ARCHES.find((a) => a.id === "z-image")!
    const model = (role: string, filename: string) => ({
      role,
      filename,
      path: "p",
      ready: false,
    })
    const { bySlot, extras } = splitSavedModels(zImage, [
      model("unet", "first.safetensors"),
      model("unet", "second.safetensors"),
      model("vae", "vae.safetensors"),
      model("upscaler", "4x.pth"),
    ])
    expect(bySlot.get("unet")?.filename).toBe("first.safetensors")
    expect(bySlot.get("vae")?.filename).toBe("vae.safetensors")
    expect(bySlot.has("text_encoder")).toBe(false)
    expect(extras.map((m) => m.filename)).toEqual([
      "second.safetensors",
      "4x.pth",
    ])
  })
})

describe("defaultsForSave", () => {
  const cfgArch = ARCHES.find((a) => !a.usesGuidance)!
  const guidanceArch = ARCHES.find((a) => a.usesGuidance)!
  const edited = { steps: 12, cfg: 4.5, guidance: 2.5 }

  it("uses arch defaults for a new pack", () => {
    expect(defaultsForSave(cfgArch, null, edited)).toMatchObject({
      width: cfgArch.defaults.width,
      height: cfgArch.defaults.height,
      seed: 0,
      steps: 12,
      cfg: 4.5,
    })
    expect(defaultsForSave(guidanceArch, null, edited)).toMatchObject({
      steps: 12,
      guidance: 2.5,
      cfg: 1,
    })
  })

  it("keeps saved values the form does not edit, but form values win", () => {
    const saved = { width: 640, height: 960, seed: 7, steps: 50, extra: true }
    expect(defaultsForSave(cfgArch, saved, edited)).toMatchObject({
      width: 640,
      height: 960,
      seed: 7,
      extra: true,
      steps: 12,
      cfg: 4.5,
    })
  })

  it("writes the arch settings its compiler reads, from the Rust profile", () => {
    const zImage = ARCHES.find((a) => a.key === "z-image")!
    expect(defaultsForSave(zImage, null, edited)).toMatchObject({
      clipType: "lumina2",
      auraShift: 3,
      weightDtype: "default",
    })
    // A hand-set value in the saved pack still wins.
    expect(defaultsForSave(zImage, { auraShift: 6 }, edited).auraShift).toBe(6)
  })

  it("saves a zero arch setting as 0, not missing (Ideogram 4 mu)", () => {
    const ideogram = ARCHES.find((a) => a.key === "ideogram4")!
    expect(defaultsForSave(ideogram, null, edited)).toMatchObject({ mu: 0 })
    expect(defaultsForSave(ideogram, { mu: 0 }, edited).mu).toBe(0)
  })

  it("marks Flux.1 Schnell and clears the marker for Flux.1", () => {
    const flux = ARCHES.find((a) => a.key === "flux")!
    const schnell = ARCHES.find((a) => a.key === "flux:schnell")!
    const fromDev = { guidance: 3.5, fluxVariant: "dev-ish", extra: 1 }
    const saved = defaultsForSave(schnell, fromDev, edited)
    expect(saved).toMatchObject({
      fluxVariant: "schnell",
      steps: 12,
      cfg: 1,
      extra: 1,
    })
    // No guidance input on Schnell: a Dev guidance is not carried over.
    expect(saved).not.toHaveProperty("guidance")

    const dev = defaultsForSave(flux, { fluxVariant: "schnell" }, edited)
    expect(dev).not.toHaveProperty("fluxVariant")
    expect(dev).toMatchObject({ guidance: 2.5, cfg: 1 })
  })
})

describe("editedDefaultKeys", () => {
  it("shows Guidance, CFG, or neither on Flux.1 Schnell", () => {
    const key = (k: string) => ARCHES.find((a) => a.key === k)!
    expect(editedDefaultKeys(key("flux"))).toEqual(["steps", "guidance"])
    expect(editedDefaultKeys(key("sdxl"))).toEqual(["steps", "cfg"])
    expect(editedDefaultKeys(key("flux:schnell"))).toEqual(["steps"])
    // Hidden fields are never checked.
    expect(
      draftDefaultsError(key("flux:schnell"), {
        steps: 4,
        cfg: null,
        guidance: null,
      })
    ).toBeNull()
  })
})

describe("filenameFromUrl", () => {
  it("takes the last path segment and strips query/hash", () => {
    expect(
      filenameFromUrl("https://cdn.example/models/foo.safetensors?token=1#x")
    ).toBe("foo.safetensors")
    expect(filenameFromUrl("not a url /path/bar.gguf?q=1")).toBe("bar.gguf")
    expect(filenameFromUrl("")).toBe("")
    expect(filenameFromUrl("https://cdn.example/")).toBe("")
  })

  it("returns raw segment when decodeURIComponent throws", () => {
    expect(filenameFromUrl("https://cdn.example/foo%GGbar.safetensors")).toBe(
      "foo%GGbar.safetensors"
    )
    expect(filenameFromUrl("not-a-url/foo%GGbar.gguf")).toBe("foo%GGbar.gguf")
  })

  it("uses catch-path split when URL constructor throws", () => {
    expect(filenameFromUrl("://bad/scheme/file.safetensors?q=1")).toBe(
      "file.safetensors"
    )
    expect(filenameFromUrl("relative/path/no-ext")).toBe("no-ext")
    expect(filenameFromUrl("?only=query")).toBe("")
    expect(filenameFromUrl("relative/path/")).toBe("path")
  })
})

describe("needsProviderResolve", () => {
  it("resolves CivitAI pages and extensionless URLs", () => {
    expect(needsProviderResolve("https://civitai.com/models/123")).toBe(true)
    expect(needsProviderResolve("https://civitai.red/models/1")).toBe(true)
    expect(
      needsProviderResolve("https://huggingface.co/org/repo/resolve/main/x")
    ).toBe(true)
    expect(
      needsProviderResolve(
        "https://huggingface.co/org/repo/resolve/main/x.safetensors"
      )
    ).toBe(false)
    expect(needsProviderResolve("")).toBe(false)
  })

  it("goes by the URL's host, not CivitAI's name elsewhere in it", () => {
    expect(
      needsProviderResolve("https://civitai.com.evil.example/m.safetensors")
    ).toBe(false)
    expect(
      needsProviderResolve("https://evil.example/m.safetensors?x=civitai.com")
    ).toBe(false)
    expect(
      needsProviderResolve("https://image.civitai.com/m.safetensors")
    ).toBe(true)
  })
})

describe("draftsForArch", () => {
  it("maps slots with and without defaultUrl", () => {
    const arch = {
      slots: [
        {
          role: "unet",
          path: "diffusion_models",
          label: "UNet",
          required: true,
          defaultUrl: "https://cdn.example/a.safetensors",
        },
        {
          role: "vae",
          path: "vae",
          label: "VAE",
          required: true,
        },
      ],
    } as ArchDef
    expect(draftsForArch(arch)).toEqual([
      {
        role: "unet",
        path: "diffusion_models",
        filename: "a.safetensors",
        url: "https://cdn.example/a.safetensors",
      },
      { role: "vae", path: "vae", filename: "", url: "" },
    ])
  })

  it("saves FLUX 3's stock VAE under its own name, not Flux.2's", () => {
    const flux3 = ARCHES.find((a) => a.key === "flux3")!
    const vae = draftsForArch(flux3).find((d) => d.role === "vae")!
    expect(vae.url).toMatch(/\/vae\/flux2-vae\.safetensors$/)
    expect(vae.filename).toBe("flux3-vae.safetensors")
    const te = draftsForArch(flux3).find((d) => d.role === "text_encoder")!
    expect(te.filename).toBe("qwen3vl_4b_flux3_bf16.safetensors")
    // Flux.2 [klein]'s own VAE keeps the URL's name.
    const klein = ARCHES.find((a) => a.key === "flux2:klein")!
    expect(draftsForArch(klein).find((d) => d.role === "vae")!.filename).toBe(
      "flux2-vae.safetensors"
    )
  })
})

describe("slotFilename", () => {
  const slot = {
    defaultUrl: "https://hf.example/repo/vae/flux2-vae.safetensors",
    defaultFilename: "flux3-vae.safetensors",
  }

  it("names the slot's stock download as the slot says", () => {
    expect(slotFilename(slot, slot.defaultUrl)).toBe("flux3-vae.safetensors")
    expect(slotFilename(slot, `  ${slot.defaultUrl} `)).toBe(
      "flux3-vae.safetensors"
    )
  })

  it("names any other link after its last path segment", () => {
    expect(
      slotFilename(slot, "https://hf.example/other/vae/flux2-vae.safetensors")
    ).toBe("flux2-vae.safetensors")
    expect(
      slotFilename(
        { defaultUrl: "https://cdn.example/a.safetensors" },
        "https://cdn.example/a.safetensors"
      )
    ).toBe("a.safetensors")
    expect(slotFilename(undefined, "https://cdn.example/b.gguf")).toBe("b.gguf")
  })
})
