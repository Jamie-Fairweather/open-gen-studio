import { describe, expect, it, vi } from "vitest"
import type { GalleryItem } from "./types"

const convertFileSrc = vi.fn((p: string) => `asset://${p}`)
type Commands = typeof import("@/lib/generated/bindings").commands

const listGalleryCmd = vi.fn<Commands["listGallery"]>(async () => ({
  items: [],
  next: null,
  total: 0,
}))
const rescanGalleryFolderCmd = vi.fn<Commands["rescanGalleryFolder"]>(
  async () => ({ added: 2, withMetadata: 1 })
)
const deleteGalleryItemsCmd = vi.fn<Commands["deleteGalleryItems"]>(
  async () => null
)
const setGalleryFavoriteCmd = vi.fn<Commands["setGalleryFavorite"]>(
  async () => null
)
const listGalleryBlueprintsCmd = vi.fn<Commands["listGalleryBlueprints"]>(
  async () => []
)
const exportGalleryItemsCmd = vi.fn<Commands["exportGalleryItems"]>(
  async () => null
)
const saveGalleryItemAsCmd = vi.fn<Commands["saveGalleryItemAs"]>(
  async () => "C:/Pictures/fox.png"
)
const startGalleryDragCmd = vi.fn<Commands["startGalleryDrag"]>(
  async () => null
)
const revealGalleryItemCmd = vi.fn<Commands["revealGalleryItem"]>(
  async () => "/gallery"
)
const copyGalleryImageToClipboardCmd = vi.fn<
  Commands["copyGalleryImageToClipboard"]
>(async () => null)

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => convertFileSrc(p),
}))

vi.mock("@/lib/generated/bindings", () => ({
  commands: {
    listGallery: (...args: Parameters<Commands["listGallery"]>) =>
      listGalleryCmd(...args),
    deleteGalleryItems: (ids: string[]) => deleteGalleryItemsCmd(ids),
    setGalleryFavorite: (ids: string[], favorite: boolean) =>
      setGalleryFavoriteCmd(ids, favorite),
    listGalleryBlueprints: () => listGalleryBlueprintsCmd(),
    rescanGalleryFolder: () => rescanGalleryFolderCmd(),
    exportGalleryItems: (ids: string[]) => exportGalleryItemsCmd(ids),
    saveGalleryItemAs: (id: string) => saveGalleryItemAsCmd(id),
    startGalleryDrag: (ids: string[]) => startGalleryDragCmd(ids),
    revealGalleryItem: (id: string | null) => revealGalleryItemCmd(id),
    copyGalleryImageToClipboard: (id: string) =>
      copyGalleryImageToClipboardCmd(id),
  },
}))

import {
  copyGalleryImageToClipboard,
  deleteGalleryItems,
  exportGalleryItems,
  bumpPackThumbnails,
  gallerySrc,
  listGallery,
  listGalleryBlueprints,
  packThumbnailSrc,
  parseGalleryRecipe,
  rescanGalleryFolder,
  revealGalleryItem,
  saveGalleryItemAs,
  startGalleryDrag,
  setGalleryFavorite,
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

describe("gallery host wrappers", () => {
  it("delegates to convertFileSrc and commands", async () => {
    expect(gallerySrc("/a.png")).toBe("asset:///a.png")
    await listGallery()
    expect(listGalleryCmd).toHaveBeenCalledWith(null, 200, null)
    await listGallery({ at: 5, seq: 9 }, 50)
    expect(listGalleryCmd).toHaveBeenCalledWith({ at: 5, seq: 9 }, 50, null)
    await listGallery(null, 50, {
      category: "video",
      query: "cat",
      favoritesOnly: true,
    })
    expect(listGalleryCmd).toHaveBeenCalledWith(null, 50, {
      category: "video",
      query: "cat",
      favoritesOnly: true,
    })
    await expect(rescanGalleryFolder()).resolves.toEqual({
      added: 2,
      withMetadata: 1,
    })
    expect(rescanGalleryFolderCmd).toHaveBeenCalledTimes(1)
    await deleteGalleryItems(["a", "b"])
    expect(deleteGalleryItemsCmd).toHaveBeenCalledWith(["a", "b"])
    await setGalleryFavorite(["a"], true)
    expect(setGalleryFavoriteCmd).toHaveBeenCalledWith(["a"], true)
    await listGalleryBlueprints()
    expect(listGalleryBlueprintsCmd).toHaveBeenCalled()
    await expect(exportGalleryItems(["a"])).resolves.toBeNull()
    expect(exportGalleryItemsCmd).toHaveBeenCalledWith(["a"])
    await expect(saveGalleryItemAs("a")).resolves.toBe("C:/Pictures/fox.png")
    expect(saveGalleryItemAsCmd).toHaveBeenCalledWith("a")
    await expect(startGalleryDrag(["a", "b"])).resolves.toBeUndefined()
    expect(startGalleryDragCmd).toHaveBeenCalledWith(["a", "b"])
    await revealGalleryItem()
    expect(revealGalleryItemCmd).toHaveBeenCalledWith(null)
    await revealGalleryItem("x")
    expect(revealGalleryItemCmd).toHaveBeenCalledWith("x")
    await copyGalleryImageToClipboard("id")
    expect(copyGalleryImageToClipboardCmd).toHaveBeenCalledWith("id")
  })
})
