import { describe, expect, it, vi } from "vitest"
import type {
  Blueprint,
  BlueprintDetail,
  GalleryItem,
  MediaCategory,
  StudioTab,
} from "@/lib/host"
import type { StudioStore } from "../studio-store-types"
import {
  selectActiveArch,
  selectActiveDetail,
  selectActiveLoraStack,
  selectActiveSelectedId,
  selectAdvancedControls,
  selectCanEdit,
  selectCfgValue,
  selectEditing,
  selectHasNegativePrompt,
  selectHasSizeControls,
  selectGallerySeed,
  selectPreviewItem,
  selectPromptToolsArch,
  selectRailGalleryTab,
  selectSelected,
  selectSupportsLoras,
  selectTabBlueprints,
  selectTabGallery,
  selectTabGalleryPaging,
} from "./select-catalog"

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => p,
}))

function bp(partial: Partial<Blueprint> & Pick<Blueprint, "id">): Blueprint {
  return {
    name: partial.id,
    category: "image",
    description: "",
    arch: "flux",
    runtime: "comfy",
    source: "official",
    minimumVramGb: null,
    modelCount: 1,
    modelsReady: 1,
    totalSizeBytes: null,
    localSizeBytes: 0,
    dir: "",
    thumbnailPath: null,
    ...partial,
  }
}

function s(partial: Partial<StudioStore>): StudioStore {
  return {
    blueprints: [],
    studioTab: "image",
    gallery: [],
    selectedId: null,
    detail: null,
    selectedGalleryId: null,
    controlValues: {},
    loraStack: [],
    loraPacks: [],
    ...partial,
  } as StudioStore
}

describe("selectPromptToolsArch", () => {
  const list = [
    bp({ id: "img", category: "image", arch: "sdxl" }),
    bp({ id: "vid", category: "video", arch: "flux" }),
  ]

  it("on /tools, is the active Image Blueprint's arch", () => {
    const detail = { id: "img", arch: "sdxl", controls: [] } as never
    expect(
      selectPromptToolsArch(
        s({ studioTab: "tools", blueprints: list, selectedId: "img", detail })
      )
    ).toBe("sdxl")
    // Its detail is still loading: the Blueprint row says the same.
    expect(
      selectPromptToolsArch(
        s({ studioTab: "tools", blueprints: list, selectedId: "img" })
      )
    ).toBe("sdxl")
    // A video Blueprint was picked last: Tools still uses the Image tab's.
    expect(
      selectPromptToolsArch(
        s({ studioTab: "tools", blueprints: list, selectedId: "vid" })
      )
    ).toBe("sdxl")
  })

  it("is null with no Image Blueprint", () => {
    expect(selectPromptToolsArch(s({ studioTab: "tools" }))).toBeNull()
  })
})

describe("selectCanEdit and selectEditing", () => {
  const list = [
    bp({ id: "f2", arch: "flux2" }),
    bp({ id: "xl", arch: "sdxl" }),
    bp({ id: "vid", category: "video", arch: "flux2" }),
  ]
  const on = (id: string, extra: Partial<StudioStore> = {}) =>
    s({
      blueprints: list,
      selectedId: id,
      detail: { id, arch: list.find((b) => b.id === id)!.arch } as never,
      ...extra,
    })

  it("offers Edit mode only for a Blueprint whose arch edits", () => {
    expect(selectCanEdit(on("f2"))).toBe(true)
    expect(selectCanEdit(on("xl"))).toBe(false)
    // Video Blueprints can't vary or edit yet.
    expect(selectCanEdit(on("vid", { studioTab: "video" }))).toBe(false)
    // Its detail is still loading: no arch yet, so no Edit.
    expect(selectCanEdit(s({ blueprints: list, selectedId: "f2" }))).toBe(false)
  })

  it("offers Edit on Qwen Image only for a Blueprint made to edit", () => {
    const qwen = [
      bp({ id: "qwen-image", arch: "qwen-image" }),
      bp({ id: "qwen-image-edit-2511", arch: "qwen-image" }),
    ]
    const open = (id: string, flowType: string, extra = {}) =>
      s({
        blueprints: qwen,
        selectedId: id,
        detail: { id, arch: "qwen-image", flowType } as never,
        ...extra,
      })
    expect(selectCanEdit(open("qwen-image", "txt2img"))).toBe(false)
    expect(
      selectEditing(open("qwen-image", "txt2img", { editMode: true }))
    ).toBe(false)
    expect(selectCanEdit(open("qwen-image-edit-2511", "edit"))).toBe(true)
    expect(selectEditing(open("qwen-image-edit-2511", "edit"))).toBe(true)
  })

  it("edits when Edit mode is on and the Blueprint can", () => {
    expect(selectEditing(on("f2", { editMode: true }))).toBe(true)
    expect(selectEditing(on("f2", { editMode: false }))).toBe(false)
    // Edit mode left on from a Flux.2 Blueprint varies on SDXL.
    expect(selectEditing(on("xl", { editMode: true }))).toBe(false)
    // A Blueprint that only edits always does.
    expect(
      selectEditing(
        on("f2", {
          editMode: false,
          detail: { id: "f2", arch: "flux2", flowType: "edit" } as never,
        })
      )
    ).toBe(true)
  })
})

describe("selectRailGalleryTab / selectTabGalleryPaging", () => {
  const paging = {
    image: { next: { at: 5, seq: 5 }, unloaded: 3 },
    video: { next: null, unloaded: 0 },
    audio: { next: null, unloaded: 0 },
  }

  it("pages the image gallery on Image and Chat, and nothing on tabs without a rail", () => {
    const on = (studioTab: StudioTab) =>
      s({ studioTab, galleryPaging: paging } as Partial<StudioStore>)
    expect(selectRailGalleryTab(on("image"))).toBe("image")
    expect(selectRailGalleryTab(on("chat"))).toBe("image")
    expect(selectTabGalleryPaging(on("chat"))).toBe(paging.image)
    expect(selectTabGalleryPaging(on("video"))).toBe(paging.video)
    // Tools picks images in its own panels: no rail, no paging.
    for (const tab of ["tools", "creator", "downloads", "settings"] as const) {
      expect(selectRailGalleryTab(on(tab)), tab).toBeNull()
      expect(selectTabGalleryPaging(on(tab)), tab).toBeNull()
    }
  })
})

describe("select-catalog", () => {
  it("scopes blueprints/gallery and derives active selection", () => {
    const list = [bp({ id: "i" }), bp({ id: "v", category: "video" })]
    expect(
      selectTabBlueprints(s({ blueprints: list })).map((b) => b.id)
    ).toEqual(["i"])
    expect(selectTabGallery(s({ studioTab: "tools" }))).toEqual([])
    expect(selectTabGallery(s({ studioTab: "creator" }))).toEqual([])
    const g: GalleryItem = {
      id: "g1",
      jobId: null,
      path: "a.png",
      thumbnailPath: null,
      thumbnailRev: 0,
      metadataJson: JSON.stringify({ category: "image", values: { seed: 7 } }),
      createdAt: 0,
      favorite: false,
      category: "image",
    }
    expect(selectTabGallery(s({ gallery: [g] }))).toEqual([g])
    expect(
      selectActiveSelectedId(s({ blueprints: list, selectedId: "i" }))
    ).toBe("i")
    const detail = {
      id: "i",
      controls: [
        { id: "width", type: "n", nodeId: "1", input: "w", group: "core" },
        { id: "height", type: "n", nodeId: "1", input: "h", group: "core" },
        { id: "cfg", type: "n", nodeId: "1", input: "c", default: 4 },
        {
          id: "steps",
          type: "n",
          nodeId: "1",
          input: "s",
          group: "advanced",
        },
        { id: "prompt", type: "t", nodeId: "1", input: "p", group: "core" },
      ],
      capabilities: { negative: true, loras: true },
      arch: "flux",
    } as BlueprintDetail
    const store = s({
      blueprints: list,
      selectedId: "i",
      detail,
      controlValues: { cfg: 2 },
      loraStack: [{ id: "p1", strength: 1 }],
      loraPacks: [
        {
          id: "p1",
          name: "P",
          description: "",
          source: "mine",
          triggerWords: [],
          defaultStrength: null,
          strengthMin: null,
          strengthMax: null,
          arches: ["flux"],
          variants: [
            {
              arch: "flux",
              filename: "a.safetensors",
              path: "loras",
              url: "",
              ready: true,
              triggerWords: [],
              license: null,
            },
          ],
          variantsReady: 1,
          variantCount: 1,
          helperFor: [],
          thumbnailPath: null,
        },
      ],
      gallery: [g],
      selectedGalleryId: "g1",
    })
    expect(selectActiveDetail(store)?.id).toBe("i")
    expect(selectSelected(store)?.id).toBe("i")
    expect(
      selectSelected(s({ blueprints: [], selectedId: "missing" }))
    ).toBeNull()
    expect(selectPreviewItem(store)?.id).toBe("g1")
    expect(selectPreviewItem(s({ selectedGalleryId: null }))).toBeNull()
    expect(
      selectPreviewItem(
        s({
          selectedGalleryId: "missing",
          gallery: [g],
          studioTab: "image",
        })
      )
    ).toBeNull()
    expect(selectHasSizeControls(store)).toBe(true)
    expect(
      selectHasSizeControls(
        s({
          blueprints: list,
          selectedId: "i",
          detail: {
            ...detail,
            controls: detail.controls.filter((c) => c.id !== "width"),
          },
        })
      )
    ).toBe(false)
    expect(
      selectHasSizeControls(
        s({
          blueprints: list,
          selectedId: "i",
          detail: {
            ...detail,
            controls: detail.controls.filter((c) => c.id !== "height"),
          },
        })
      )
    ).toBe(false)
    expect(
      selectHasSizeControls(
        s({ detail: null, selectedId: "i", blueprints: list })
      )
    ).toBe(false)
    expect(
      selectHasSizeControls(
        s({
          blueprints: list,
          selectedId: "i",
          // Older IPC payloads could omit `controls`.
          detail: {
            id: "i",
            controls: undefined,
          } as unknown as BlueprintDetail,
        })
      )
    ).toBe(false)
    expect(selectCfgValue(store)).toBe(2)
    expect(
      selectCfgValue(s({ detail, selectedId: "i", blueprints: list }))
    ).toBe(4)
    expect(
      selectCfgValue(
        s({
          detail: { ...detail, controls: [] },
          selectedId: "i",
          blueprints: list,
          controlValues: {},
        })
      )
    ).toBe(1)
    expect(selectSupportsLoras(store)).toBe(true)
    expect(selectActiveArch(store)).toBe("flux")
    expect(selectActiveLoraStack(store)).toEqual([{ id: "p1", strength: 1 }])
    expect(
      selectActiveLoraStack(s({ detail: { ...detail, arch: undefined } }))
    ).toEqual([])
    expect(selectHasNegativePrompt(store)).toBe(true)
    expect(selectAdvancedControls(store).map((c) => c.id)).toEqual(["steps"])
    expect(
      selectAdvancedControls(
        s({ blueprints: list, selectedId: "i", detail: null })
      )
    ).toEqual([])
    const sized = {
      ...detail,
      controls: [
        ...detail.controls,
        { id: "width", type: "n", nodeId: "1", input: "w", group: "core" },
        { id: "height", type: "n", nodeId: "1", input: "h", group: "core" },
      ],
    } as BlueprintDetail
    expect(
      selectAdvancedControls(
        s({
          blueprints: list,
          selectedId: "i",
          detail: sized,
        })
      ).map((c) => c.id)
    ).not.toContain("width")
    expect(
      selectAdvancedControls(
        s({
          blueprints: list,
          selectedId: "i",
          detail: {
            id: "i",
            controls: [
              {
                id: "width",
                type: "n",
                nodeId: "1",
                input: "w",
                group: "core",
              },
              {
                id: "steps",
                type: "n",
                nodeId: "1",
                input: "s",
                group: "advanced",
              },
            ],
          } as BlueprintDetail,
        })
      ).map((c) => c.id)
    ).toContain("width")
    expect(
      selectAdvancedControls(
        s({
          blueprints: list,
          selectedId: "i",
          detail: {
            id: "i",
            controls: [
              {
                id: "height",
                type: "n",
                nodeId: "1",
                input: "h",
                group: "core",
              },
              {
                id: "width",
                type: "n",
                nodeId: "1",
                input: "w",
                group: "core",
              },
              {
                id: "steps",
                type: "n",
                nodeId: "1",
                input: "s",
                group: "advanced",
              },
            ],
          } as BlueprintDetail,
        })
      ).map((c) => c.id)
    ).toEqual(["steps"])
    expect(selectGallerySeed(store)).toBe(7)
    expect(selectGallerySeed(s({ studioTab: "image", gallery: [] }))).toBeNull()
  })

  it("takes the seed from the selected image, else the newest", () => {
    const img = (id: string, seed: unknown): GalleryItem => ({
      id,
      jobId: null,
      path: `${id}.png`,
      thumbnailPath: null,
      thumbnailRev: 0,
      metadataJson: JSON.stringify({ category: "image", values: { seed } }),
      createdAt: 0,
      favorite: false,
      category: "image",
    })
    const gallery = [img("newest", 111), img("older", 222), img("random", 0)]
    expect(selectGallerySeed(s({ gallery, selectedGalleryId: "older" }))).toBe(
      222
    )
    expect(selectGallerySeed(s({ gallery, selectedGalleryId: null }))).toBe(111)
    // Seed 0 means random: nothing to lock.
    expect(
      selectGallerySeed(s({ gallery, selectedGalleryId: "random" }))
    ).toBeNull()
  })

  it("filters a tab's gallery once per gallery array, not once per store change", () => {
    const row = (id: string, category: MediaCategory): GalleryItem => ({
      id,
      jobId: null,
      path: `${id}.png`,
      thumbnailPath: null,
      thumbnailRev: 0,
      metadataJson: JSON.stringify({ category, prompt: id }),
      createdAt: 0,
      favorite: false,
      category,
    })
    const gallery = [row("i1", "image"), row("v1", "video"), row("i2", "image")]
    const parse = vi.spyOn(JSON, "parse")
    try {
      const first = selectTabGallery(s({ gallery }))
      expect(first.map((g) => g.id)).toEqual(["i1", "i2"])
      // Typing, progress ticks...: other fields change, the gallery array doesn't.
      for (let i = 0; i < 20; i++) {
        expect(
          selectTabGallery(
            s({ gallery, prompt: `p${i}` } as Partial<StudioStore>)
          )
        ).toBe(first)
        selectGallerySeed(s({ gallery }))
      }
      // Filtering reads each row's own category: only the seed reads metadata, once.
      expect(parse).toHaveBeenCalledTimes(1)

      // Each tab keeps its own list.
      const video = selectTabGallery(s({ gallery, studioTab: "video" }))
      expect(video.map((g) => g.id)).toEqual(["v1"])
      expect(selectTabGallery(s({ gallery }))).toBe(first)
      // Chat's rail shows the image gallery: the very same list.
      expect(selectTabGallery(s({ gallery, studioTab: "chat" }))).toBe(first)

      // A new gallery array (a row added) filters again, still parsing nothing.
      const grown = [row("i0", "image"), ...gallery]
      expect(selectTabGallery(s({ gallery: grown })).map((g) => g.id)).toEqual([
        "i0",
        "i1",
        "i2",
      ])
      expect(parse).toHaveBeenCalledTimes(1)
    } finally {
      parse.mockRestore()
    }
  })
})
