import { describe, expect, it } from "vitest"
import {
  categoryShare,
  CLEANUP_COPY,
  cleanupResultMessage,
  extraKey,
  itemCount,
  STORAGE_CATEGORY_LABELS,
} from "./storage-view"

describe("extraKey", () => {
  it("tells Catalog rows apart, each Prompt Tools model and the old one included", () => {
    expect(extraKey({ kind: "upscale", id: "supir" })).toBe("upscale:supir")
    expect(extraKey({ kind: "upscale", id: "supir-v0q" })).not.toBe(
      extraKey({ kind: "upscale", id: "supir" })
    )
    const keys = ["qwen3.5-9b", "qwen3.5-4b", "qwen3-vl-8b-old"].map(
      (provider) => extraKey({ kind: "prompt-tools", provider })
    )
    expect(new Set(keys).size).toBe(3)
    expect(keys[0]).toBe("prompt-tools:qwen3.5-9b")
    expect(extraKey({ kind: "lora", id: "a", arch: "flux" })).toBe(
      "lora:a:flux"
    )
    expect(extraKey({ kind: "custom-node", id: "ipadapter" })).toBe(
      "custom-node:ipadapter"
    )
    expect(extraKey({ kind: "custom-node", id: "ipadapter" })).not.toBe(
      extraKey({ kind: "control-model", id: "ipadapter" })
    )
  })
})

describe("storage view copy", () => {
  it("names every category and clean-up the host reports", () => {
    expect(Object.keys(STORAGE_CATEGORY_LABELS).sort()).toEqual(
      ["downloads", "gallery", "models", "other", "runtime", "uploads"].sort()
    )
    expect(Object.keys(CLEANUP_COPY).sort()).toEqual(
      [
        "comfyArchive",
        "moveLeftovers",
        "orphanedModels",
        "partialDownloads",
        "uploads",
      ].sort()
    )
  })

  it("draws a small but visible bar for tiny categories", () => {
    expect(categoryShare(50, 100)).toBe(50)
    expect(categoryShare(1, 10_000)).toBe(1)
    expect(categoryShare(0, 100)).toBe(0)
    expect(categoryShare(10, 0)).toBe(0)
  })

  it("says what a clean-up freed and what it couldn't delete", () => {
    expect(itemCount(1)).toBe("1 file")
    expect(
      cleanupResultMessage({
        removed: 2,
        freedBytes: 3 * 1024 ** 3,
        failed: [],
      })
    ).toEqual({
      ok: true,
      title: "Freed 3.00 GB",
      description: "Deleted 2 files.",
    })
    expect(
      cleanupResultMessage({ removed: 0, freedBytes: 0, failed: [] })
        .description
    ).toBe("Nothing needed deleting.")

    const partial = cleanupResultMessage({
      removed: 1,
      freedBytes: 1024,
      failed: ["a", "b", "c", "d"],
    })
    expect(partial.ok).toBe(false)
    expect(partial.title).toBe("Freed 1.0 KB, but 4 files couldn't be deleted")
    expect(partial.description).toContain("a, b, c and 1 more")
  })
})
