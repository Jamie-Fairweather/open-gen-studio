import { describe, expect, it } from "vitest"
import { catalogRowFromJob } from "./job-keys"

describe("catalogRowFromJob", () => {
  it("maps each kind of job back to the Catalog row its card installs", () => {
    expect(
      catalogRowFromJob({ kind: "blueprint", jobKey: "blueprint:krea2" })
    ).toEqual({ kind: "blueprint", id: "krea2" })
    expect(
      catalogRowFromJob({ kind: "lora", jobKey: "lora:film-grain:flux" })
    ).toEqual({ kind: "lora", id: "film-grain", arch: "flux" })
    // A pack id may itself hold colons; the arch is the last part.
    expect(
      catalogRowFromJob({ kind: "lora", jobKey: "lora:a:b:flux" })
    ).toEqual({ kind: "lora", id: "a:b", arch: "flux" })
    expect(
      catalogRowFromJob({ kind: "upscale", jobKey: "upscale:usdu" })
    ).toEqual({ kind: "upscale", id: "usdu" })
    expect(
      catalogRowFromJob({
        kind: "promptTools",
        jobKey: "prompt-tools:qwen3-vl-8b",
      })
    ).toEqual({ kind: "promptTools", provider: "qwenvl" })
    expect(
      catalogRowFromJob({ kind: "runtime", jobKey: "runtime:comfyui" })
    ).toEqual({ kind: "runtime", engine: "comfyui" })
  })

  it("gives null for a key that doesn't match its kind", () => {
    expect(
      catalogRowFromJob({ kind: "blueprint", jobKey: "lora:x:flux" })
    ).toBe(null)
    expect(
      catalogRowFromJob({ kind: "lora", jobKey: "lora:x:not-an-arch" })
    ).toBe(null)
    expect(catalogRowFromJob({ kind: "lora", jobKey: "lora:flux" })).toBe(null)
    expect(catalogRowFromJob({ kind: "runtime", jobKey: "runtime:" })).toBe(
      null
    )
  })
})
