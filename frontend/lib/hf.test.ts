import { describe, expect, it } from "vitest"
import { hfRepoFromModelUrl } from "./hf"

describe("hfRepoFromModelUrl", () => {
  it("extracts org/repo from HF hosts", () => {
    expect(
      hfRepoFromModelUrl(
        "https://huggingface.co/org/repo/resolve/main/x.safetensors"
      )
    ).toEqual({
      id: "org/repo",
      pageUrl: "https://huggingface.co/org/repo",
    })
    expect(
      hfRepoFromModelUrl("https://hf.co/org/repo/blob/main/x.safetensors")
    ).toEqual({
      id: "org/repo",
      pageUrl: "https://huggingface.co/org/repo",
    })
  })

  it("returns null for empty, non-HF, short paths, and invalid URLs", () => {
    expect(hfRepoFromModelUrl("")).toBeNull()
    expect(hfRepoFromModelUrl("   ")).toBeNull()
    expect(hfRepoFromModelUrl("https://example.com/org/repo")).toBeNull()
    expect(hfRepoFromModelUrl("https://huggingface.co/only-org")).toBeNull()
    expect(hfRepoFromModelUrl("not a url")).toBeNull()
    // Hugging Face's name in the URL but not as its host.
    for (const url of [
      "https://huggingface.co.evil.example/org/repo/resolve/main/x",
      "https://hf.co.evil.example/org/repo/resolve/main/x",
      "https://evil.example/org/repo?x=huggingface.co",
      "https://evil.example/huggingface.co/org/repo",
      "https://nothuggingface.co/org/repo",
      "https://nothf.co/org/repo",
      "huggingface.co/org/repo",
    ]) {
      expect(hfRepoFromModelUrl(url), url).toBeNull()
    }
  })

  it("keeps real repo ids with dots, dashes and underscores", () => {
    expect(
      hfRepoFromModelUrl(
        "https://huggingface.co/black-forest-labs/FLUX.1-dev/resolve/main/flux1-dev.safetensors"
      )
    ).toEqual({
      id: "black-forest-labs/FLUX.1-dev",
      pageUrl: "https://huggingface.co/black-forest-labs/FLUX.1-dev",
    })
    expect(
      hfRepoFromModelUrl("https://huggingface.co/Org_1/repo_v2.5/x")?.id
    ).toBe("Org_1/repo_v2.5")
  })

  it("refuses repo paths with characters a repo id never has", () => {
    // `&` used to reach `cmd /C start` through the page link and run `calc`.
    expect(
      hfRepoFromModelUrl("https://huggingface.co/a&calc&/b/resolve/main/x")
    ).toBeNull()
    expect(
      hfRepoFromModelUrl("https://huggingface.co/org/re|po/resolve/main/x")
    ).toBeNull()
    expect(
      hfRepoFromModelUrl("https://huggingface.co/org/a%20b/resolve/main/x")
    ).toBeNull()
    expect(
      hfRepoFromModelUrl("https://huggingface.co/.hidden/repo/x")
    ).toBeNull()
  })
})
