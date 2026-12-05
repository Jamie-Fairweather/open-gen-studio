import { describe, expect, it, vi } from "vitest"
import {
  COMMIT_RE,
  downloadEntries,
  hfResolveUrl,
  parseSource,
  pinManifest,
  revisionPinned,
  SHA256_RE,
  sharedFileConflicts,
} from "./pin-hashes.mjs"

const A = "a".repeat(64)
const B = "b".repeat(64)
const COMMIT = "9630c1b4b6e690497ae0c19bb6b1b35d4ebedcb7"

describe("parseSource", () => {
  it("reads the repo, revision and path of a Hugging Face resolve link", () => {
    expect(
      parseSource(
        "https://huggingface.co/Comfy-Org/flux2-dev/resolve/main/split_files/vae/flux2-vae.safetensors"
      )
    ).toEqual({
      kind: "hf",
      repo: "Comfy-Org/flux2-dev",
      revision: "main",
      path: "split_files/vae/flux2-vae.safetensors",
    })
  })

  it("reads the version id of a Civitai download link", () => {
    expect(
      parseSource("https://civitai.com/api/download/models/3067659")
    ).toEqual({ kind: "civitai", versionId: "3067659" })
    expect(
      parseSource("https://civitai.red/api/download/models/12?type=Model")
    ).toEqual({ kind: "civitai", versionId: "12" })
  })

  it("reads the tag and asset of a GitHub release download", () => {
    expect(
      parseSource(
        "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.1.0/RealESRGAN_x4plus.pth"
      )
    ).toEqual({
      kind: "github",
      repo: "xinntao/Real-ESRGAN",
      tag: "v0.1.0",
      asset: "RealESRGAN_x4plus.pth",
    })
  })

  it("falls back to downloading anything else", () => {
    expect(parseSource("https://example.com/model.safetensors")).toEqual({
      kind: "direct",
    })
    expect(parseSource("not a url")).toEqual({ kind: "direct" })
    // A model page is not a file link.
    expect(parseSource("https://huggingface.co/org/repo")).toEqual({
      kind: "direct",
    })
  })
})

describe("pinManifest", () => {
  const manifest = () => ({
    id: "pack",
    models: [
      { filename: "a.safetensors", path: "vae", url: "https://x/a" },
      { filename: "local.safetensors", path: "loras", url: "" },
      {
        filename: "b.safetensors",
        path: "unet",
        url: "https://x/b",
        sha256: B,
        gated: true,
      },
    ],
  })

  /** A host that serves `hash` for every link and leaves non-HF links alone. */
  const serving = (hash) => async (url) => ({ url, sha256: hash })

  it("fills in missing hashes right after the url and leaves pinned ones alone", async () => {
    const lookup = vi.fn(serving(A))
    const { manifest: out, changed } = await pinManifest(manifest(), lookup)

    expect(lookup).toHaveBeenCalledTimes(1)
    expect(lookup).toHaveBeenCalledWith("https://x/a", { latest: false })
    expect(changed).toEqual(["https://x/a"])
    expect(Object.keys(out.models[0])).toEqual([
      "filename",
      "path",
      "url",
      "sha256",
    ])
    expect(out.models[0].sha256).toBe(A)
    // A user-placed file has nothing to download, so nothing to pin.
    expect(out.models[1]).not.toHaveProperty("sha256")
    expect(out.models[2]).toMatchObject({ sha256: B, gated: true })
  })

  it("looks every hash up again with refresh, reporting only the ones that changed", async () => {
    const lookup = vi.fn(async (url, options) => ({
      url,
      sha256: url.endsWith("/a") ? A : B,
      options,
    }))
    const first = await pinManifest(manifest(), lookup, { refresh: true })
    expect(lookup).toHaveBeenCalledTimes(2)
    expect(lookup).toHaveBeenCalledWith("https://x/b", { latest: true })
    expect(first.changed).toEqual(["https://x/a"])

    const again = await pinManifest(first.manifest, serving(A), {
      refresh: true,
    })
    expect(again.changed).toEqual(["https://x/b"])
    expect(again.manifest.models[2].sha256).toBe(A)
  })

  it("pins LoRA variants the same way", async () => {
    const lora = {
      id: "l",
      variants: [
        { arch: "flux", filename: "f.safetensors", url: "https://x/f" },
      ],
    }
    const { manifest: out } = await pinManifest(lora, serving(A))
    expect(out.variants[0].sha256).toBe(A)
    expect(downloadEntries(out)).toHaveLength(1)
  })

  it("pins a model's smaller alternatives, in the model's folder", async () => {
    const blueprint = {
      id: "z",
      models: [
        {
          filename: "z_bf16.safetensors",
          path: "diffusion_models",
          url: "https://x/bf16",
          sha256: B,
          alternatives: [
            {
              filename: "z_int8.safetensors",
              url: "https://x/int8",
              needs: "nvidiaRtx20",
            },
          ],
        },
      ],
    }
    const lookup = vi.fn(serving(A))
    const { manifest: out, changed } = await pinManifest(blueprint, lookup)
    expect(changed).toEqual(["https://x/int8"])
    expect(out.models[0].sha256).toBe(B)
    expect(out.models[0].alternatives[0]).toEqual({
      filename: "z_int8.safetensors",
      url: "https://x/int8",
      sha256: A,
      needs: "nvidiaRtx20",
    })
    expect(downloadEntries(out).map((e) => `${e.path}/${e.filename}`)).toEqual([
      "diffusion_models/z_bf16.safetensors",
      "diffusion_models/z_int8.safetensors",
    ])
  })

  describe("Hugging Face links", () => {
    const branch =
      "https://huggingface.co/Comfy-Org/flux2-dev/resolve/main/split_files/vae/flux2-vae.safetensors"
    const atCommit = `https://huggingface.co/Comfy-Org/Flux-2-Dev/resolve/${COMMIT}/split_files/vae/flux2-vae.safetensors`
    const hf = (url, sha256) => ({
      id: "flux2-dev",
      models: [
        sha256 === undefined
          ? { filename: "flux2-vae.safetensors", path: "vae", url }
          : { filename: "flux2-vae.safetensors", path: "vae", url, sha256 },
      ],
    })
    /** Hugging Face as the lookup sees it: `main` is at COMMIT and the repo was renamed. */
    const hub = (hash) =>
      vi.fn(async (url) => ({
        url: parseSource(url).kind === "hf" ? atCommit : url,
        sha256: hash,
      }))

    it("moves a branch link to its commit and keeps the hash it already pins", async () => {
      const lookup = hub(A)
      const { manifest: out, changed } = await pinManifest(
        hf(branch, A),
        lookup
      )
      expect(lookup).toHaveBeenCalledWith(branch, { latest: false })
      expect(changed).toEqual([branch])
      expect(out.models[0]).toEqual({
        filename: "flux2-vae.safetensors",
        path: "vae",
        url: atCommit,
        sha256: A,
      })
    })

    it("refuses to pin a commit whose file no longer has the pinned hash", async () => {
      await expect(pinManifest(hf(branch, A), hub(B))).rejects.toThrow(
        /serves SHA-256 b+, but the manifest pins a+.*changed upstream.*--refresh/
      )
      // Refresh is how a changed file gets pinned once it has been checked.
      const { manifest: out } = await pinManifest(hf(branch, A), hub(B), {
        refresh: true,
      })
      expect(out.models[0]).toMatchObject({ url: atCommit, sha256: B })
    })

    it("leaves a commit link with a hash alone unless asked to verify it", async () => {
      const lookup = hub(A)
      const pinned = hf(atCommit, A)
      expect(await pinManifest(pinned, lookup)).toEqual({
        manifest: pinned,
        changed: [],
      })
      expect(lookup).not.toHaveBeenCalled()

      expect(
        (await pinManifest(pinned, lookup, { verify: true })).changed
      ).toEqual([])
      expect(lookup).toHaveBeenCalledWith(atCommit, { latest: false })
      await expect(
        pinManifest(pinned, hub(B), { verify: true })
      ).rejects.toThrow(/changed upstream/)
    })

    it("reports a branch link as needing a pin when verifying", async () => {
      const { changed } = await pinManifest(hf(branch, A), hub(A), {
        verify: true,
      })
      expect(changed).toEqual([branch])
    })
  })
})

describe("hfResolveUrl / revisionPinned", () => {
  it("builds a commit link that parses back to the same file", () => {
    const url = hfResolveUrl(
      {
        repo: "org/repo",
        revision: COMMIT,
        path: "split files/vae/ae.safetensors",
      },
      "?download=true"
    )
    expect(url).toBe(
      `https://huggingface.co/org/repo/resolve/${COMMIT}/split%20files/vae/ae.safetensors?download=true`
    )
    expect(parseSource(url)).toEqual({
      kind: "hf",
      repo: "org/repo",
      revision: COMMIT,
      path: "split files/vae/ae.safetensors",
    })
  })

  it("counts only full commit ids as pinned on Hugging Face", () => {
    const at = (rev) =>
      `https://huggingface.co/o/r/resolve/${rev}/m.safetensors`
    expect(revisionPinned(at(COMMIT))).toBe(true)
    expect(revisionPinned(at("main"))).toBe(false)
    expect(revisionPinned(at(COMMIT.slice(0, 7)))).toBe(false)
    expect(revisionPinned(at(COMMIT.toUpperCase()))).toBe(false)
    // Other hosts have no revision; their sha256 is the pin.
    expect(revisionPinned("https://civitai.com/api/download/models/1")).toBe(
      true
    )
  })
})

describe("sharedFileConflicts", () => {
  const entry = (source, url, sha256 = A, path = "vae") => ({
    source,
    path,
    filename: "ae.safetensors",
    url,
    sha256,
  })

  it("accepts a shared file with one URL and one hash", () => {
    expect(
      sharedFileConflicts([
        entry("flux-dev", "https://x/ae"),
        entry("chroma", "https://x/ae"),
        // A trailing slash on the folder is the same place.
        entry("z-image", "https://x/ae", A, "vae/"),
      ])
    ).toEqual([])
  })

  it("names every manifest when a shared file comes from two sources", () => {
    const out = sharedFileConflicts([
      entry("flux-dev", "https://x/ae"),
      entry("chroma", "https://y/ae"),
    ])
    expect(out).toHaveLength(1)
    expect(out[0]).toContain(
      "vae/ae.safetensors comes from more than one source"
    )
    expect(out[0]).toContain("chroma -> https://y/ae")
  })

  it("flags the same URL pinned to two hashes", () => {
    expect(
      sharedFileConflicts([
        entry("flux-dev", "https://x/ae", A),
        entry("chroma", "https://x/ae", B),
      ])
    ).toHaveLength(1)
  })
})

describe("SHA256_RE", () => {
  it("matches only lowercase 64-digit hex", () => {
    expect(SHA256_RE.test(A)).toBe(true)
    expect(SHA256_RE.test(A.toUpperCase())).toBe(false)
    expect(SHA256_RE.test("a".repeat(63))).toBe(false)
  })
})

describe("COMMIT_RE", () => {
  it("matches only lowercase 40-digit hex", () => {
    expect(COMMIT_RE.test(COMMIT)).toBe(true)
    expect(COMMIT_RE.test("main")).toBe(false)
    expect(COMMIT_RE.test(COMMIT.toUpperCase())).toBe(false)
    expect(COMMIT_RE.test(A)).toBe(false)
  })
})
