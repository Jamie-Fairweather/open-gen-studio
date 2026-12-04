import { describe, expect, it } from "vitest"
import { ARCHES, type ArchDef } from "@/lib/creator-arches"
import {
  defaultsForSave,
  draftsForArch,
  filenameFromUrl,
  needsProviderResolve,
  splitSavedModels,
} from "./recipe-form-helpers"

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
})
