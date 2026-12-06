import { describe, expect, it, vi } from "vitest"
import type { GalleryItem } from "./types"

const convertFileSrc = vi.fn((p: string) => `asset://${p}`)
type Commands = typeof import("@/lib/generated/bindings").commands

const listGalleryCmd = vi.fn<Commands["listGallery"]>(async () => ({
  items: [],
  next: null,
  total: 0,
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
  galleryImageSrc,
  gallerySrc,
  galleryThumbSrc,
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
    thumbnailRev: 0,
    metadataJson: "{}",
    createdAt: 0,
    favorite: false,
    category: "image",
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
          category: "video",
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
      sourceId: null,
      backgroundRemoved: false,
      chat: null,
      keepUntouchedApplied: false,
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

  it("reads the gallery image an image was made from", () => {
    const sourceOf = (sourceId: unknown) =>
      parseGalleryRecipe(
        item({
          path: "a.png",
          metadataJson: JSON.stringify({ prompt: "cat", sourceId }),
        })
      )?.sourceId
    expect(sourceOf("g1")).toBe("g1")
    // Made from scratch, by an older build, or junk: none.
    expect(sourceOf(null)).toBeNull()
    expect(sourceOf(undefined)).toBeNull()
    expect(sourceOf("  ")).toBeNull()
    expect(sourceOf(7)).toBeNull()
  })

  it("reads whether Remove background made the image", () => {
    const removed = (backgroundRemoved: unknown) =>
      parseGalleryRecipe(
        item({
          path: "a.png",
          metadataJson: JSON.stringify({
            prompt: "cat",
            sourceId: "g1",
            backgroundRemoved,
          }),
        })
      )?.backgroundRemoved
    expect(removed(true)).toBe(true)
    // Any other image, an older build's, or junk: not a cut-out.
    expect(removed(false)).toBe(false)
    expect(removed(undefined)).toBe(false)
    expect(removed("yes")).toBe(false)
  })

  it("reads the chat message a picture came from", () => {
    const chatOf = (chat: unknown) =>
      parseGalleryRecipe(
        item({
          path: "a.png",
          metadataJson: JSON.stringify({ prompt: "cat", chat }),
        })
      )?.chat
    expect(chatOf({ threadId: "t", messageId: "m" })).toEqual({
      threadId: "t",
      messageId: "m",
    })
    // A blank thread is no chat, as the host's "From chat" filter reads it.
    expect(chatOf({ threadId: "", messageId: "m" })).toBeNull()
    // Not made in a chat, an older build's, or junk: none.
    expect(chatOf(undefined)).toBeNull()
    expect(chatOf(null)).toBeNull()
    expect(chatOf("t")).toBeNull()
    expect(chatOf([{ threadId: "t" }])).toBeNull()
    expect(chatOf({ threadId: 7, messageId: "m" })).toBeNull()
  })

  it("reads whether keep untouched areas blended a chat Edit", () => {
    const applied = (keepUntouched: unknown) =>
      parseGalleryRecipe(
        item({
          path: "a.png",
          metadataJson: JSON.stringify({ prompt: "cat", keepUntouched }),
        })
      )?.keepUntouchedApplied
    expect(applied({ applied: true, changedFraction: 0.1 })).toBe(true)
    // Skipped, never run, or junk: not blended.
    expect(
      applied({ applied: false, skippedReason: "the picture moved" })
    ).toBe(false)
    expect(applied(undefined)).toBe(false)
    expect(applied({ applied: "yes" })).toBe(false)
    expect(applied([true])).toBe(false)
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

describe("recipe category", () => {
  it("is the row's own tab, never worked out again from the metadata", () => {
    const meta = JSON.stringify({ prompt: "x" })
    // The metadata names no tab: the host worked it out from the file type.
    expect(
      parseGalleryRecipe(
        item({ path: "clip.mp4", category: "video", metadataJson: meta })
      )?.category
    ).toBe("video")
    expect(
      parseGalleryRecipe(
        item({ path: "t.wav", category: "audio", metadataJson: meta })
      )?.category
    ).toBe("audio")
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

describe("gallery image URLs", () => {
  const path = "C:/lib/gallery/2026-12-04/krea2-turbo_00032_.png"
  const thumb = "C:/lib/previews/2026-12-04/krea2-turbo_00032_.thumb.jpg"

  it("gives two rows at the same path different URLs, so a new image never shows a deleted one", () => {
    const deleted = item({ id: "old", path, thumbnailPath: thumb })
    const fresh = item({ id: "new", path, thumbnailPath: thumb })
    expect(galleryImageSrc(fresh)).not.toBe(galleryImageSrc(deleted))
    expect(galleryThumbSrc(fresh)).not.toBe(galleryThumbSrc(deleted))
    // Still the same file: the asset protocol ignores the query.
    expect(galleryImageSrc(fresh)).toBe(`asset://${path}?v=new`)
  })

  it("changes a thumbnail's URL when the host writes the thumbnail again", () => {
    const before = item({ id: "g1", path, thumbnailPath: thumb })
    const after = { ...before, thumbnailRev: before.thumbnailRev + 1 }
    expect(galleryThumbSrc(after)).not.toBe(galleryThumbSrc(before))
    expect(galleryThumbSrc(after).startsWith(`asset://${thumb}?v=`)).toBe(true)
    // The full image is the same file: its URL stays, and stays cached.
    expect(galleryImageSrc(after)).toBe(galleryImageSrc(before))
  })

  it("shows the full image, versioned by its row, when there is no thumbnail", () => {
    expect(galleryThumbSrc(item({ id: "g1", path }))).toBe(
      `asset://${path}?v=g1`
    )
  })

  it("leaves a path with no version as it is, and escapes a version", () => {
    expect(gallerySrc("/a.png")).toBe("asset:///a.png")
    expect(gallerySrc("/a.png", null)).toBe("asset:///a.png")
    expect(gallerySrc("/a.png", "")).toBe("asset:///a.png")
    expect(gallerySrc("/a.png", "a&b")).toBe("asset:///a.png?v=a%26b")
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
    await listGallery(null, 50, {
      category: "video",
      query: "cat",
      favoritesOnly: true,
    })
    expect(listGalleryCmd).toHaveBeenLastCalledWith(null, 50, {
      category: "video",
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
