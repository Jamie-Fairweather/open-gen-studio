import { beforeEach, describe, expect, it, vi } from "vitest"
import type { HostFns } from "@/test/mocks/host"
import { makeGalleryItem } from "@/test/fixtures"
import type { GalleryItem, MediaCategory } from "@/lib/host"

const host = vi.hoisted(() => ({
  listGallery: vi.fn<HostFns["listGallery"]>(),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

import {
  NO_GALLERY_PAGING,
  galleryTabFor,
  listGalleryFirstPages,
  mergeNewestFirst,
  pagingAfter,
} from "./gallery-pages"

const row = (
  id: string,
  createdAt: number,
  category: MediaCategory = "image"
) => makeGalleryItem({ id, createdAt, category })
const ids = (rows: GalleryItem[]) => rows.map((r) => r.id)
const cursor = (seq: number) => ({ at: seq, seq })

beforeEach(() => {
  vi.clearAllMocks()
})

describe("gallery pages", () => {
  it("maps each studio tab to the gallery it shows", () => {
    expect(galleryTabFor("image")).toBe("image")
    expect(galleryTabFor("video")).toBe("video")
    expect(galleryTabFor("audio")).toBe("audio")
    // Image to Prompt picks from the images.
    expect(galleryTabFor("tools")).toBe("image")
    // Chat's rail shows the images.
    expect(galleryTabFor("chat")).toBe("image")
    expect(galleryTabFor("settings")).toBeNull()
    expect(galleryTabFor("creator")).toBeNull()
    expect(galleryTabFor("downloads")).toBeNull()
  })

  it("merges older rows in newest first, keeping listed rows ahead on a tie", () => {
    const listed = [row("a", 9), row("b", 5, "video"), row("c", 3)]
    const older = [row("d", 7, "video"), row("e", 5), row("f", 1)]
    expect(ids(mergeNewestFirst(listed, older))).toEqual([
      "a",
      "d",
      "b",
      "e",
      "c",
      "f",
    ])
    expect(ids(mergeNewestFirst([], older))).toEqual(["d", "e", "f"])
    expect(ids(mergeNewestFirst(listed, []))).toEqual(["a", "b", "c"])
  })

  it("counts what is left from the first page's total, then page by page", () => {
    const first = pagingAfter(
      NO_GALLERY_PAGING.image,
      { items: [row("a", 3), row("b", 2)], next: cursor(2), total: 5 },
      null
    )
    expect(first).toEqual({ next: cursor(2), unloaded: 3 })
    const second = pagingAfter(
      first,
      { items: [row("c", 1), row("d", 1)], next: cursor(1), total: 9 },
      cursor(2)
    )
    // A later page's total counts rows made since too; only the cursor's rows are left.
    expect(second).toEqual({ next: cursor(1), unloaded: 1 })
    expect(
      pagingAfter(
        second,
        { items: [row("e", 0)], next: null, total: 9 },
        cursor(1)
      )
    ).toEqual({ next: null, unloaded: 0 })
  })

  it("loads every tab's first page under the filter and merges them", async () => {
    host.listGallery.mockImplementation(async (_before, _limit, filter) => {
      if (filter?.category === "image") {
        return {
          items: [row("i1", 8), row("i2", 2)],
          next: cursor(2),
          total: 7,
        }
      }
      if (filter?.category === "video") {
        return { items: [row("v1", 5, "video")], next: null, total: 1 }
      }
      return { items: [], next: null, total: 0 }
    })

    const { items, paging } = await listGalleryFirstPages({
      query: "fox",
      range: "week",
      since: 10,
    })
    expect(ids(items)).toEqual(["i1", "v1", "i2"])
    expect(paging).toEqual({
      image: { next: cursor(2), unloaded: 5 },
      video: { next: null, unloaded: 0 },
      audio: { next: null, unloaded: 0 },
    })
    expect(host.listGallery.mock.calls.map(([b, , f]) => [b, f])).toEqual(
      (["image", "video", "audio"] as const).map((category) => [
        null,
        {
          category,
          query: "fox",
          blueprintId: null,
          since: 10,
          until: null,
          favoritesOnly: false,
          chat: null,
        },
      ])
    )
  })

  it("fails as a whole when any tab can't be listed", async () => {
    host.listGallery.mockImplementation(async (_b, _l, filter) => {
      if (filter?.category === "audio") throw new Error("db locked")
      return { items: [], next: null, total: 0 }
    })
    await expect(listGalleryFirstPages({})).rejects.toThrow("db locked")
  })
})
