import { describe, expect, it } from "vitest"
import type { ReuseImages } from "@/lib/host"
import {
  CONTROL_IMAGE_GONE,
  MASK_GONE,
  NO_REUSE_IMAGES,
  START_IMAGE_GONE,
  STYLE_IMAGE_GONE,
  namesReusePictures,
  planReusePictures,
} from "./reuse-pictures"

const sdxl = { name: "SDXL", arch: "sdxl" }
const flux2 = { name: "Flux.2", arch: "flux2" }

/** The host found the start image as gallery row `g0`, and the mask. */
const found: ReuseImages = {
  ...NO_REUSE_IMAGES,
  startImage: { path: "gallery/g0.png", sourceId: "g0" },
  maskPath: "uploads/mask.png",
}

const plan = (
  values: Record<string, unknown>,
  target: Parameters<typeof planReusePictures>[0]["target"] = sdxl,
  pictures: ReuseImages = found
) => planReusePictures({ values, found: pictures, target, fitted: true })

describe("namesReusePictures", () => {
  it("is true only for a start image, control image or style reference", () => {
    expect(namesReusePictures({ seed: 1 })).toBe(false)
    expect(namesReusePictures({ img2img: null, controlnet: "x" })).toBe(false)
    expect(namesReusePictures({ img2img: { path: " " } })).toBe(false)
    expect(namesReusePictures({ img2img: { path: "a.png" } })).toBe(true)
    expect(namesReusePictures({ controlnet: { path: "c.png" } })).toBe(true)
    expect(namesReusePictures({ styleReference: { path: "s.png" } })).toBe(true)
  })
})

describe("planReusePictures", () => {
  it("puts back an edit's start image with Edit mode on, leaving the strength", () => {
    const p = plan(
      { img2img: { path: "old.png", sourceId: "g0", edit: true } },
      flux2
    )
    expect(p).toMatchObject({
      startImage: { path: "gallery/g0.png", sourceId: "g0", fitted: true },
      editMode: true,
      varyStrength: null,
      notes: [],
    })
    // An edit never carries a mask.
    expect(p.startImage).not.toHaveProperty("maskPath")
  })

  it("puts back a Vary's start image at the same strength, with Edit mode off", () => {
    const p = plan(
      { img2img: { path: "a.png", sourceId: "g0", denoise: 0.35 } },
      flux2
    )
    expect(p).toMatchObject({
      startImage: { path: "gallery/g0.png", sourceId: "g0" },
      editMode: false,
      varyStrength: 0.35,
      notes: [],
    })
  })

  it("puts back an inpaint's mask, inpaint area and strength", () => {
    const p = plan({
      img2img: {
        path: "a.png",
        denoise: 0.8,
        maskPath: "uploads/mask.png",
        inpaintArea: "whole",
      },
    })
    expect(p).toMatchObject({
      startImage: {
        path: "gallery/g0.png",
        maskPath: "uploads/mask.png",
        inpaintArea: "whole",
      },
      editMode: false,
      varyStrength: 0.8,
      notes: [],
    })
  })

  it("puts back an outpaint's sides and feathering, and its mask", () => {
    const p = plan({
      img2img: {
        path: "a.png",
        denoise: 1,
        maskPath: "uploads/mask.png",
        outpaint: { left: 64, bottom: 32, feathering: 16 },
      },
    })
    expect(p.startImage).toMatchObject({
      maskPath: "uploads/mask.png",
      outpaint: { left: 64, top: 0, right: 0, bottom: 32, feathering: 16 },
    })
    expect(p.varyStrength).toBe(1)
    expect(p.notes).toEqual([])
  })

  it("keeps the mode and strength without a start image that is gone, and says so", () => {
    const p = plan(
      { img2img: { path: "a.png", sourceId: "g9", denoise: 0.5 } },
      sdxl,
      NO_REUSE_IMAGES
    )
    expect(p).toMatchObject({
      startImage: null,
      varyStrength: 0.5,
      notes: [START_IMAGE_GONE],
    })
    const edit = plan(
      { img2img: { path: "a.png", edit: true } },
      flux2,
      NO_REUSE_IMAGES
    )
    expect(edit).toMatchObject({ startImage: null, editMode: true })
    expect(edit.notes).toEqual([START_IMAGE_GONE])
  })

  it("drops a mask that is gone and says so, keeping the rest", () => {
    const p = plan(
      {
        img2img: {
          path: "a.png",
          maskPath: "uploads/swept.png",
          outpaint: { right: 32 },
        },
      },
      sdxl,
      { ...found, maskPath: null }
    )
    expect(p.startImage).not.toHaveProperty("maskPath")
    expect(p.startImage?.outpaint).toMatchObject({ right: 32 })
    expect(p.notes).toEqual([MASK_GONE])
  })

  it("varies an edit on a Blueprint that can't edit, and says so", () => {
    const p = plan({ img2img: { path: "a.png", edit: true } }, sdxl)
    expect(p).toMatchObject({
      startImage: { path: "gallery/g0.png" },
      editMode: false,
    })
    expect(p.notes).toEqual([
      "SDXL can't edit pictures, so it varies this one instead.",
    ])
  })

  it("varies the whole picture on a Blueprint that can't inpaint, and says so", () => {
    const p = plan(
      { img2img: { path: "a.png", maskPath: "uploads/mask.png" } },
      { name: "Odd", arch: "dalle" }
    )
    expect(p.startImage).toEqual({
      path: "gallery/g0.png",
      sourceId: "g0",
      fitted: true,
    })
    expect(p.notes).toEqual([
      "Odd can't inpaint or outpaint, so it varies the whole picture.",
    ])
  })

  it("says when a Blueprint that only edits will edit a Vary's picture", () => {
    const p = plan(
      { img2img: { path: "a.png", denoise: 0.5 } },
      { name: "Qwen Edit", arch: "qwen-image", flowType: "edit" }
    )
    expect(p.notes).toEqual([
      "Qwen Edit only edits pictures, so it edits this one from the prompt instead.",
    ])
  })

  it("clears every picture for an image made from noise", () => {
    expect(plan({ seed: 1 })).toEqual({
      startImage: null,
      editMode: false,
      varyStrength: null,
      controlImage: null,
      control: null,
      styleImage: null,
      style: null,
      notes: [],
    })
  })

  it("puts back the control image and style reference, or says they are gone", () => {
    const values = {
      controlnet: {
        path: "c.png",
        controlType: "depth",
        model: "d.safetensors",
        strength: 0.7,
        preprocess: true,
      },
      styleReference: { path: "s.png", strength: 0.4, method: "fluxUso" },
    }
    const p = plan(values, sdxl, {
      ...NO_REUSE_IMAGES,
      controlImage: { path: "c.png", sourceId: null },
      styleImage: { path: "s.png", sourceId: null },
    })
    expect(p).toMatchObject({
      controlImage: { path: "c.png", sourceId: null },
      control: { controlType: "depth", strength: 0.7, preprocess: true },
      styleImage: { path: "s.png", sourceId: null },
      style: { strength: 0.4, method: "fluxUso" },
      notes: [],
    })

    const gone = plan(
      { ...values, styleReference: { path: "s.png", method: "junk" } },
      sdxl,
      NO_REUSE_IMAGES
    )
    expect(gone).toMatchObject({
      controlImage: null,
      control: { controlType: "depth" },
      styleImage: null,
      style: { method: null },
      notes: [CONTROL_IMAGE_GONE, STYLE_IMAGE_GONE],
    })
    // A stored method that is only an object key, not a way to run it.
    const inherited = plan(
      { styleReference: { path: "s.png", method: "constructor" } },
      sdxl,
      NO_REUSE_IMAGES
    )
    expect(inherited.style).toMatchObject({ method: null })
  })
})
