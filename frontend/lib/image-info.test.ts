import { describe, expect, it } from "vitest"
import { makeGalleryRecipe, makeLoraPack } from "@/test/fixtures"
import { imageInfo, imageInfoRows, imageInfoText } from "./image-info"

const packs = [
  makeLoraPack({ id: "film", name: "Film Grain" }),
  makeLoraPack({
    id: "ink",
    name: "Ink Lines",
    variants: [
      {
        arch: "sdxl",
        filename: "ink_sdxl.safetensors",
        path: "loras",
        url: "",
        ready: true,
        triggerWords: [],
        license: null,
      },
    ],
  }),
]

/** What Rust stores for an SDXL generate with two LoRAs. */
const recipe = makeGalleryRecipe({
  blueprintId: "sdxl-base",
  blueprintName: "SDXL Base",
  prompt: "a red fox in snow",
  values: {
    prompt: "a red fox in snow",
    negative: "blurry",
    seed: 123456789,
    width: 1024,
    height: 768,
    steps: 28,
    cfg: 6.5,
    sampler: "dpmpp_2m",
    scheduler: "karras",
    loras: [
      { id: "film", strength: 0.8 },
      // Older rows stored only the resolved filename.
      { filename: "ink_sdxl.safetensors", strength: 1 },
      // A pack that is gone keeps its id.
      { id: "removed-pack", strength: 0.5 },
      // An Official pack an update retired keeps its old name.
      { id: "cinematic-shot", strength: 1 },
      { id: "no-strength" },
    ],
  },
})

describe("imageInfo", () => {
  it("reads every setting the image recorded, naming LoRAs from their packs", () => {
    expect(imageInfo(recipe, packs)).toEqual({
      prompt: "a red fox in snow",
      negative: "blurry",
      seed: 123456789,
      blueprint: "SDXL Base",
      width: 1024,
      height: 768,
      steps: 28,
      cfg: 6.5,
      guidance: null,
      sampler: "dpmpp_2m",
      scheduler: "karras",
      loras: [
        { name: "Film Grain", strength: 0.8 },
        { name: "Ink Lines", strength: 1 },
        { name: "removed-pack", strength: 0.5 },
        { name: "Cinematic Shot", strength: 1 },
      ],
      varyStrength: null,
      varyMode: null,
      controlNet: null,
      styleStrength: null,
      layout: [],
      source: null,
      fromChat: false,
      keepUntouchedApplied: false,
    })
  })

  it("says when Chat mode made it, and when its untouched areas were blended back", () => {
    const chat = { threadId: "t1", messageId: "m1" }
    const info = imageInfo(
      makeGalleryRecipe({ prompt: "fox", chat, keepUntouchedApplied: true }),
      []
    )
    expect(info.fromChat).toBe(true)
    expect(info.keepUntouchedApplied).toBe(true)
    expect(
      imageInfo(makeGalleryRecipe({ prompt: "fox", chat }), [])
    ).toMatchObject({ fromChat: true, keepUntouchedApplied: false })
    // Neither is a setting: not in the rows or Copy all.
    expect(imageInfoRows(info)).toEqual([])
    expect(imageInfoText(info)).toBe("fox")
  })

  it("names the image it was upscaled or varied from", () => {
    const sourceOf = (sourceId: string | null, values = {}) =>
      imageInfo(makeGalleryRecipe({ sourceId, values }), []).source
    expect(sourceOf(null)).toBeNull()
    // An Upscale stores only its source.
    expect(sourceOf("g1", { upscale: { modelId: "x" } })).toEqual({
      id: "g1",
      madeBy: "upscale",
    })
    // A Vary names its start image in img2img too.
    expect(
      sourceOf("g1", { img2img: { path: "a.png", sourceId: "g1" } })
    ).toEqual({ id: "g1", madeBy: "vary" })
    // An Upscale of a Vary keeps the Vary's img2img, which names another image.
    expect(
      sourceOf("v1", { img2img: { path: "a.png", sourceId: "g1" } })
    ).toEqual({ id: "v1", madeBy: "upscale" })
    // A Remove background says so in its record, whatever its copied values hold.
    expect(
      imageInfo(
        makeGalleryRecipe({
          sourceId: "g1",
          backgroundRemoved: true,
          values: { img2img: { path: "a.png", sourceId: "g1" } },
        }),
        []
      ).source
    ).toEqual({ id: "g1", madeBy: "remove-background" })
    // It is a link, not a setting: not in the rows or Copy all.
    const info = imageInfo(makeGalleryRecipe({ sourceId: "g1" }), [])
    expect(imageInfoRows(info)).toEqual([])
    expect(imageInfoText(info)).toBe("")
  })

  it("says what a ControlNet image showed and how strongly", () => {
    const info = imageInfo(
      makeGalleryRecipe({
        blueprintId: "sdxl-base",
        values: {
          controlnet: {
            path: "C:/uploads/pose.png",
            controlType: "pose",
            model: "union.safetensors",
            strength: 1.25,
          },
        },
      }),
      []
    )
    expect(info.controlNet).toEqual({ controlType: "pose", strength: 1.25 })
    expect(imageInfoRows(info)).toContainEqual({
      label: "ControlNet",
      value: "Pose (1.25)",
    })
    // No strength stored: the default. Junk or a cleared image: none.
    const noStrength = imageInfo(
      makeGalleryRecipe({
        values: {
          controlnet: { path: "a.png", controlType: "canny", model: "c" },
        },
      }),
      []
    )
    expect(noStrength.controlNet).toEqual({
      controlType: "canny",
      strength: 0.8,
    })
    for (const controlnet of [
      null,
      "a.png",
      { path: "", controlType: "canny" },
      { path: "a.png", controlType: "segment" },
    ]) {
      expect(
        imageInfo(makeGalleryRecipe({ values: { controlnet } }), []).controlNet
      ).toBeNull()
    }
  })

  it("says how strongly it followed a style reference", () => {
    const info = imageInfo(
      makeGalleryRecipe({
        values: {
          styleReference: { path: "C:/gallery/look.png", strength: 0.75 },
        },
      }),
      []
    )
    expect(info.styleStrength).toBe(0.75)
    expect(imageInfoRows(info)).toContainEqual({
      label: "Style reference",
      value: "75%",
    })
    const none = imageInfo(makeGalleryRecipe({ values: {} }), [])
    expect(none.styleStrength).toBeNull()
    expect(
      imageInfoRows(none).some((row) => row.label === "Style reference")
    ).toBe(false)
  })

  it("names what its layout boxes placed, in order", () => {
    const info = imageInfo(
      makeGalleryRecipe({
        values: {
          layout: {
            boxes: [
              { x: 0, y: 0.5, width: 0.5, height: 0.25, label: "a red car" },
              { x: 0.5, y: 0, width: 0.5, height: 0.5, label: " a dog " },
            ],
          },
        },
      }),
      []
    )
    expect(info.layout).toEqual(["a red car", "a dog"])
    expect(imageInfoRows(info)).toContainEqual({
      label: "Layout",
      value: "a red car, a dog",
    })
    const none = imageInfo(makeGalleryRecipe({ values: {} }), [])
    expect(none.layout).toEqual([])
    expect(imageInfoRows(none).some((row) => row.label === "Layout")).toBe(
      false
    )
  })

  it("says how much a Vary changed its start image", () => {
    const info = imageInfo(
      makeGalleryRecipe({
        blueprintId: "sdxl-base",
        values: { img2img: { path: "C:/gallery/a.png", denoise: 0.35 } },
      }),
      []
    )
    expect(info.varyStrength).toBe(0.35)
    expect(info.varyMode).toBe("vary")
    expect(imageInfoRows(info)).toContainEqual({
      label: "Vary",
      value: "35% changed",
    })
  })

  it("names an inpaint and an outpaint instead of a Vary", () => {
    const rows = (img2img: Record<string, unknown>) =>
      imageInfoRows(imageInfo(makeGalleryRecipe({ values: { img2img } }), []))
    expect(
      rows({ path: "C:/gallery/a.png", denoise: 1, maskPath: "C:/up/m.png" })
    ).toContainEqual({ label: "Inpaint", value: "100% changed" })
    expect(
      rows({
        path: "C:/gallery/a.png",
        denoise: 0.8,
        maskPath: "C:/up/m.png",
        outpaint: { left: 64 },
      })
    ).toContainEqual({ label: "Outpaint", value: "80% changed" })
    // An outpaint of nothing is a plain Vary.
    expect(
      rows({ path: "C:/gallery/a.png", denoise: 0.5, outpaint: { left: 0 } })
    ).toContainEqual({ label: "Vary", value: "50% changed" })
  })

  it("names an edit and the picture it edited, with no strength", () => {
    const info = imageInfo(
      makeGalleryRecipe({
        sourceId: "g1",
        values: {
          img2img: { path: "C:/gallery/sky.png", sourceId: "g1", edit: true },
        },
      }),
      []
    )
    expect(info.varyMode).toBe("edit")
    expect(info.varyStrength).toBeNull()
    expect(info.source).toEqual({ id: "g1", madeBy: "edit" })
    expect(imageInfoRows(info)).toContainEqual({
      label: "Edit",
      value: "Changed as the prompt says",
    })
  })

  it("leaves out what an older image never stored instead of guessing", () => {
    const info = imageInfo(
      makeGalleryRecipe({
        blueprintId: "flux-dev",
        values: { seed: "42", guidance: 3.5, negative: "  " },
      }),
      []
    )
    expect(info).toMatchObject({
      prompt: null,
      negative: null,
      seed: 42,
      blueprint: "flux-dev",
      cfg: null,
      guidance: 3.5,
      sampler: null,
      loras: [],
    })
    expect(imageInfoRows(info)).toEqual([
      { label: "Blueprint", value: "flux-dev" },
      { label: "Seed", value: "42", copy: true },
      { label: "Guidance", value: "3.5" },
    ])
  })
})

describe("imageInfoRows and imageInfoText", () => {
  it("labels settings for people and copies them as plain lines", () => {
    const info = imageInfo(recipe, packs)
    expect(imageInfoRows(info)).toEqual([
      { label: "Blueprint", value: "SDXL Base" },
      { label: "Size", value: "1024 × 768" },
      { label: "Seed", value: "123456789", copy: true },
      { label: "Steps", value: "28" },
      { label: "CFG", value: "6.5" },
      { label: "Sampler", value: "DPM++ 2M" },
      { label: "Scheduler", value: "Karras" },
      {
        label: "LoRAs",
        value:
          "Film Grain (0.8), Ink Lines (1), removed-pack (0.5), Cinematic Shot (1)",
      },
    ])
    expect(imageInfoText(info)).toBe(
      [
        "a red fox in snow",
        "Negative prompt: blurry",
        "Blueprint: SDXL Base",
        "Size: 1024 × 768",
        "Seed: 123456789",
        "Steps: 28",
        "CFG: 6.5",
        "Sampler: DPM++ 2M",
        "Scheduler: Karras",
        "LoRAs: Film Grain (0.8), Ink Lines (1), removed-pack (0.5), Cinematic Shot (1)",
      ].join("\n")
    )
  })
})
