import { describe, expect, it, vi } from "vitest"
import type { GalleryItem } from "./types"

const convertFileSrc = vi.fn((p: string) => `asset://${p}`)
type Commands = typeof import("@/lib/generated/bindings").commands

const listGalleryCmd = vi.fn<Commands["listGallery"]>(async () => ({
  items: [],
  next: null,
}))
const revealGalleryItemCmd = vi.fn<Commands["revealGalleryItem"]>(
  async () => "/gallery"
)

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => convertFileSrc(p),
}))

vi.mock("@/lib/generated/bindings", () => ({
  commands: {
    listGallery: (...args: Parameters<Commands["listGallery"]>) =>
      listGalleryCmd(...args),
    revealGalleryItem: (id: string | null) => revealGalleryItemCmd(id),
  },
}))

import {
  bumpPackThumbnails,
  galleryItemCategory,
  gallerySrc,
  listGallery,
  packThumbnailSrc,
  parseGalleryRecipe,
  revealGalleryItem,
} from "./gallery"

function item(
  partial: Partial<GalleryItem> & Pick<GalleryItem, "path">
): GalleryItem {
  return {
    id: "g1",
    jobId: null,
    thumbnailPath: null,
    metadataJson: "{}",
    createdAt: 0,
    favorite: false,
    ...partial,
  }
}

describe("parseGalleryRecipe", () => {
  it("parses recipe metadata and returns null for empty/invalid", () => {
    expect(
      parseGalleryRecipe(item({ path: "a.png", metadataJson: "{" }))
    ).toBeNull()
    expect(
      parseGalleryRecipe(item({ path: "a.png", metadataJson: "{}" }))
    ).toBeNull()
    expect(
      parseGalleryRecipe(
        item({
          path: "a.png",
          metadataJson: JSON.stringify({
            blueprintId: "bp",
            blueprintName: "BP",
            category: "VIDEO",
            runtime: "comfy",
            prompt: "hi",
            values: { seed: 1, prompt: "from-values" },
          }),
        })
      )
    ).toEqual({
      blueprintId: "bp",
      blueprintName: "BP",
      category: "video",
      runtime: "comfy",
      prompt: "hi",
      values: { seed: 1, prompt: "from-values" },
      batch: null,
    })
    expect(
      parseGalleryRecipe(
        item({
          path: "a.png",
          metadataJson: JSON.stringify({
            values: { prompt: "only-values" },
          }),
        })
      )
    ).toMatchObject({
      blueprintId: null,
      prompt: "only-values",
      category: "image",
    })
    expect(
      parseGalleryRecipe(
        item({
          path: "a.png",
          metadataJson: JSON.stringify({ values: [1, 2] }),
        })
      )
    ).toBeNull()
    expect(
      parseGalleryRecipe(
        item({
          path: "a.png",
          metadataJson: JSON.stringify({ values: { seed: 1 } }),
        })
      )
    ).toMatchObject({ prompt: "", values: { seed: 1 } })
  })

  it("reads the batch an image belongs to, and drops a malformed one", () => {
    const batchOf = (batch: unknown) =>
      parseGalleryRecipe(
        item({
          path: "a.png",
          metadataJson: JSON.stringify({ prompt: "cat", batch }),
        })
      )?.batch
    expect(batchOf({ id: "b1", index: 1, count: 4 })).toEqual({
      id: "b1",
      index: 1,
      count: 4,
    })
    // Rows from builds without batches, and junk, have none.
    expect(batchOf(undefined)).toBeNull()
    expect(batchOf(null)).toBeNull()
    expect(batchOf({ id: "", index: 0, count: 2 })).toBeNull()
    expect(batchOf({ id: "b1", index: 4, count: 4 })).toBeNull()
    expect(batchOf({ id: "b1", index: 0.5, count: 4 })).toBeNull()
    expect(batchOf({ id: "b1", index: "0", count: 4 })).toBeNull()
    expect(batchOf([1, 2])).toBeNull()
  })

  it("parses each row's metadata once, however often it is read", () => {
    const parse = vi.spyOn(JSON, "parse")
    try {
      const row = item({
        path: "a.png",
        metadataJson: JSON.stringify({ prompt: "cat", values: { seed: 3 } }),
      })
      const first = parseGalleryRecipe(row)
      for (let i = 0; i < 50; i++) {
        expect(parseGalleryRecipe(row)).toBe(first)
        expect(galleryItemCategory(row)).toBe("image")
      }
      expect(parse).toHaveBeenCalledTimes(1)

      // A patch swaps in a new row object, which is read afresh.
      const patched = {
        ...row,
        metadataJson: JSON.stringify({ prompt: "dog" }),
      }
      expect(parseGalleryRecipe(patched)?.prompt).toBe("dog")
      expect(parse).toHaveBeenCalledTimes(2)
    } finally {
      parse.mockRestore()
    }
  })

  it("freezes the shared recipe so no caller can change it for the others", () => {
    const recipe = parseGalleryRecipe(
      item({ path: "a.png", metadataJson: JSON.stringify({ prompt: "x" }) })
    )!
    expect(Object.isFrozen(recipe)).toBe(true)
    expect(Object.isFrozen(recipe.values)).toBe(true)
  })
})

describe("galleryItemCategory", () => {
  it("prefers recipe category then extension heuristics", () => {
    expect(
      galleryItemCategory(
        item({
          path: "x.png",
          metadataJson: JSON.stringify({
            category: "audio",
            values: { seed: 1 },
          }),
        })
      )
    ).toBe("audio")
    expect(
      galleryItemCategory(item({ path: "clip.mp4", metadataJson: "{}" }))
    ).toBe("video")
    expect(
      galleryItemCategory(item({ path: "t.wav", metadataJson: "{}" }))
    ).toBe("audio")
    expect(
      galleryItemCategory(item({ path: "p.png", metadataJson: "{}" }))
    ).toBe("image")
  })
})

describe("packThumbnailSrc", () => {
  it("adds a cache-buster that changes after every thumbnail write", () => {
    const before = packThumbnailSrc("/pack/thumbnail.png")
    expect(before).toMatch(/^asset:\/\/\/pack\/thumbnail\.png\?v=.+$/)
    expect(packThumbnailSrc("/pack/thumbnail.png")).toBe(before)

    bumpPackThumbnails()
    const after = packThumbnailSrc("/pack/thumbnail.png")
    expect(after).not.toBe(before)
    expect(after.startsWith("asset:///pack/thumbnail.png?v=")).toBe(true)
  })
})

describe("gallery host calls", () => {
  it("shows a gallery file through the asset protocol", () => {
    expect(gallerySrc("/a.png")).toBe("asset:///a.png")
  })

  it("lists from the newest, 200 at a time, with no filter unless given", async () => {
    await listGallery()
    expect(listGalleryCmd).toHaveBeenLastCalledWith(null, 200, null)
    await listGallery({ at: 5, seq: 9 }, 50)
    expect(listGalleryCmd).toHaveBeenLastCalledWith({ at: 5, seq: 9 }, 50, null)
    await listGallery(null, 50, { query: "cat", favoritesOnly: true })
    expect(listGalleryCmd).toHaveBeenLastCalledWith(null, 50, {
      query: "cat",
      favoritesOnly: true,
    })
  })

  it("Reveal with no image opens the gallery folder itself", async () => {
    await revealGalleryItem()
    expect(revealGalleryItemCmd).toHaveBeenLastCalledWith(null)
    await revealGalleryItem("x")
    expect(revealGalleryItemCmd).toHaveBeenLastCalledWith("x")
  })
})
