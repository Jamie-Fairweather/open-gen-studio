import { describe, expect, it } from "vitest"
import type { ChatPart, ToolResultPart } from "@/lib/host"
import { makeChatAsset, makeGalleryItem } from "@/test/fixtures"
import {
  changeMaskPath,
  keepUntouchedOf,
  parseChatParts,
  partsConfirm,
  partsInstallModel,
} from "./result"

/** A tool result part; pass only the fields a test cares about. */
function result(partial: Partial<ToolResultPart> = {}): ChatPart {
  return {
    type: "toolResult",
    tool: "edit_image",
    blueprintId: "klein",
    ok: true,
    images: ["img_2"],
    response: '{"ok":true,"new_images":["img_2"]}',
    ...partial,
  }
}

const editCall: ChatPart = {
  type: "reply",
  text: "Making it red.",
  reasoning: "One edit is enough.",
  call: {
    name: "edit_image",
    arguments: [
      ["image", "img_1"],
      ["instruction", "make the raincoat red leather"],
    ],
  },
  echo: "",
}

describe("chat result parts", () => {
  it("reads parts, and nothing from text that isn't a list of parts", () => {
    expect(parseChatParts(JSON.stringify([editCall, result()]))).toHaveLength(2)
    expect(parseChatParts("not json")).toEqual([])
    expect(parseChatParts('{"type":"reply"}')).toEqual([])
    expect(parseChatParts('[{"type":"other"},null,3]')).toEqual([])
  })

  it("finds the license question", () => {
    const confirm: ChatPart = {
      type: "confirm",
      from: "z-image",
      to: "flux2-dev",
      fromTerms: "yes",
      toTerms: "unclear",
    }
    const parts = [editCall, result(), { ...editCall, reasoning: "Again." }]
    expect(partsConfirm([...parts, confirm])).toEqual(confirm)
    expect(partsConfirm(parts)).toBeNull()
  })

  it("finds the model to install", () => {
    const install: ChatPart = {
      type: "installModel",
      kind: "control-model",
      id: "wevisone-vl-4b",
      name: "WeVisOne-VL 4B",
      sizeBytes: null,
      purpose: "removeBackground",
    }
    const parts = parseChatParts(JSON.stringify([editCall, result(), install]))
    expect(parts).toHaveLength(3)
    expect(partsInstallModel(parts)).toEqual({
      kind: "control-model",
      id: "wevisone-vl-4b",
      name: "WeVisOne-VL 4B",
      sizeBytes: null,
      purpose: "removeBackground",
    })
    expect(partsInstallModel([editCall, result()])).toBeNull()
  })

  it("reads an upscaler saved before #476 as the same card", () => {
    const old: ChatPart = {
      type: "installUpscaler",
      modelId: "4x-nomos2-hq-dat2",
      name: "4x Nomos2 HQ DAT2",
    }
    const parts = parseChatParts(JSON.stringify([editCall, result(), old]))
    expect(parts).toHaveLength(3)
    expect(partsInstallModel(parts)).toEqual({
      kind: "upscale",
      id: "4x-nomos2-hq-dat2",
      name: "4x Nomos2 HQ DAT2",
      sizeBytes: null,
      purpose: "upscale",
    })
  })
})

describe("keep untouched areas", () => {
  const item = (keepUntouched: unknown) =>
    makeGalleryItem({ metadataJson: JSON.stringify({ keepUntouched }) })

  it("reads the record from the picture's metadata", () => {
    expect(
      keepUntouchedOf(item({ applied: true, changedFraction: 0.14 }))
    ).toEqual({ applied: true, skippedReason: null, changedFraction: 0.14 })
    expect(keepUntouchedOf(item(null))).toBeNull()
    expect(keepUntouchedOf(item({ changedFraction: 0.1 }))).toBeNull()
    expect(keepUntouchedOf(makeGalleryItem({ metadataJson: "{" }))).toBeNull()
    expect(keepUntouchedOf(null)).toBeNull()
  })

  it("finds the change mask saved for a picture", () => {
    const picture = makeChatAsset({
      galleryItem: makeGalleryItem({ id: "g2" }),
    })
    const mask = (id: string, partial = {}) =>
      makeChatAsset({
        role: "change_mask",
        galleryItem: null,
        path: `C:/chat/${id}.png`,
        metaJson: JSON.stringify({ galleryItemId: id }),
        ...partial,
      })
    expect(changeMaskPath([picture, mask("g1"), mask("g2")], picture)).toBe(
      "C:/chat/g2.png"
    )
    expect(changeMaskPath([picture, mask("g1")], picture)).toBeNull()
    expect(
      changeMaskPath([picture, mask("g2", { deleted: true })], picture)
    ).toBeNull()
    expect(
      changeMaskPath(
        [picture, mask("g2", { role: "raw_edit" as const })],
        picture
      )
    ).toBeNull()
  })
})
