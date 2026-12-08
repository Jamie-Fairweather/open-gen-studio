import { describe, expect, it, vi } from "vitest"
import type { GalleryItem } from "@/lib/host"
import type { StudioStore } from "../studio-store-types"
import {
  selectAdvancedRailOpen,
  selectGalleryRailOpen,
  selectResolvedSize,
  selectSizeLabel,
  selectStageDims,
  selectStageInsetLeft,
  selectStageInsetRight,
} from "./select-stage"

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => p,
}))

function s(partial: Partial<StudioStore>): StudioStore {
  return {
    aspectId: "1:1",
    sideLength: 1024,
    controlValues: {},
    followLive: false,
    livePreviewSrc: null,
    pendingPreviewSrc: null,
    advancedOpen: false,
    galleryOpen: false,
    narrowWindow: false,
    lastRailOpened: null,
    selectedGalleryId: null,
    gallery: [],
    studioTab: "image",
    blueprints: [],
    selectedId: null,
    detail: null,
    ...partial,
  } as StudioStore
}

describe("select-stage", () => {
  it("resolves size labels, stage dims, and insets", () => {
    expect(selectResolvedSize(s({}))).toEqual({ width: 1024, height: 1024 })
    expect(
      selectSizeLabel(s({ controlValues: { width: 512, height: 768 } }))
    ).toBe("512×768")
    expect(selectSizeLabel(s({}))).toBe("1024×1024")

    expect(
      selectStageDims(
        s({
          followLive: true,
          livePreviewSrc: "x",
          controlValues: { width: 640, height: 480 },
        })
      )
    ).toEqual({ width: 640, height: 480 })
    expect(
      selectStageDims(
        s({
          followLive: true,
          pendingPreviewSrc: "x",
          controlValues: {},
        })
      )
    ).toEqual({ width: 1024, height: 1024 })

    const preview: GalleryItem = {
      id: "g1",
      jobId: null,
      path: "a.png",
      thumbnailPath: null,
      thumbnailRev: 0,
      metadataJson: JSON.stringify({
        values: { width: 800, height: 600, seed: 1 },
      }),
      createdAt: 0,
      favorite: false,
      category: "image",
    }
    expect(
      selectStageDims(
        s({
          selectedGalleryId: "g1",
          gallery: [preview],
        })
      )
    ).toEqual({ width: 800, height: 600 })
    const badPreview: GalleryItem = {
      ...preview,
      metadataJson: JSON.stringify({ values: { width: 0, height: -1 } }),
    }
    expect(
      selectStageDims(
        s({
          selectedGalleryId: "g1",
          gallery: [badPreview],
        })
      )
    ).toEqual({ width: 1024, height: 1024 })
    expect(
      selectStageDims(
        s({
          controlValues: { width: 320, height: 240 },
        })
      )
    ).toEqual({ width: 320, height: 240 })
    expect(selectStageDims(s({}))).toEqual({ width: 1024, height: 1024 })

    expect(
      selectStageInsetLeft(s({ advancedOpen: true, studioTab: "image" }))
    ).toBe("min(20rem, 40vw)")
    expect(selectStageInsetLeft(s({ advancedOpen: false }))).toBeUndefined()
    expect(
      selectStageInsetRight(s({ galleryOpen: true, studioTab: "image" }))
    ).toBe("min(20rem, 40vw)")
    expect(selectStageInsetRight(s({ galleryOpen: false }))).toBeUndefined()
    // Chat has no Gallery rail, so an open rail on Image leaves Chat its full width.
    expect(
      selectStageInsetRight(s({ galleryOpen: true, studioTab: "chat" }))
    ).toBeUndefined()
  })

  describe("rails on a narrow window", () => {
    const RAIL = "min(20rem, 40vw)"
    const both = {
      advancedOpen: true,
      galleryOpen: true,
      studioTab: "image",
    } as const

    it("shows both rails when the window is wide enough", () => {
      const st = s({ ...both, lastRailOpened: "advanced" })
      expect(selectAdvancedRailOpen(st)).toBe(true)
      expect(selectGalleryRailOpen(st)).toBe(true)
      expect(selectStageInsetLeft(st)).toBe(RAIL)
      expect(selectStageInsetRight(st)).toBe(RAIL)
    })

    it("keeps only the rail opened last", () => {
      const advancedLast = s({
        ...both,
        narrowWindow: true,
        lastRailOpened: "advanced",
      })
      expect(selectAdvancedRailOpen(advancedLast)).toBe(true)
      expect(selectGalleryRailOpen(advancedLast)).toBe(false)
      expect(selectStageInsetLeft(advancedLast)).toBe(RAIL)
      expect(selectStageInsetRight(advancedLast)).toBeUndefined()

      for (const lastRailOpened of ["gallery", null] as const) {
        const galleryKept = s({ ...both, narrowWindow: true, lastRailOpened })
        expect(selectAdvancedRailOpen(galleryKept)).toBe(false)
        expect(selectGalleryRailOpen(galleryKept)).toBe(true)
        expect(selectStageInsetLeft(galleryKept)).toBeUndefined()
        expect(selectStageInsetRight(galleryKept)).toBe(RAIL)
      }
    })

    it("leaves a lone open rail alone", () => {
      const onlyAdvanced = s({
        advancedOpen: true,
        galleryOpen: false,
        studioTab: "image",
        narrowWindow: true,
        lastRailOpened: "gallery",
      })
      expect(selectAdvancedRailOpen(onlyAdvanced)).toBe(true)
      expect(selectGalleryRailOpen(onlyAdvanced)).toBe(false)

      // The advanced rail isn't on this page, so the gallery has room.
      const noAdvancedRail = s({
        ...both,
        studioTab: "video",
        narrowWindow: true,
        lastRailOpened: "advanced",
      })
      expect(selectGalleryRailOpen(noAdvancedRail)).toBe(true)
      expect(selectStageInsetLeft(noAdvancedRail)).toBeUndefined()
    })
  })
})
