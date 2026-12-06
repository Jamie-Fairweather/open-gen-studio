import { describe, expect, it } from "vitest"
import type { ChatPart, ToolResultPart } from "@/lib/host"
import { makeChatAsset, makeGalleryItem } from "@/test/fixtures"
import {
  changeMaskPath,
  keepUntouchedChip,
  keepUntouchedOf,
  keptNote,
  parseChatParts,
  partsConfirm,
  partsReasoning,
  resultLine,
  sentPrompt,
  toolLabel,
  toolSteps,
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

  it("pairs each tool call with its result, and skips unreadable answers", () => {
    const steps = toolSteps([
      editCall,
      result(),
      result({ tool: null, ok: false, images: [] }),
      {
        type: "reply",
        text: "",
        reasoning: null,
        call: { name: "upscale", arguments: [["image", "img_2"]] },
        echo: "",
      },
    ])
    expect(steps).toHaveLength(2)
    expect(steps[0].tool).toBe("edit_image")
    expect(steps[0].call).toBe((editCall as { call: unknown }).call)
    expect(steps[0].result?.images).toEqual(["img_2"])
    // The turn ended before the upscale finished.
    expect(steps[1]).toMatchObject({ tool: "upscale", result: null })
  })

  it("keeps a result without its call as its own step", () => {
    expect(toolSteps([result({ tool: "inpaint" })])).toMatchObject([
      { tool: "inpaint", call: null },
    ])
  })

  it("joins the reasoning of each answer, and finds the license question", () => {
    const confirm: ChatPart = {
      type: "confirm",
      from: "z-image",
      to: "flux2-dev",
      fromTerms: "yes",
      toTerms: "unclear",
    }
    const parts = [editCall, result(), { ...editCall, reasoning: "Again." }]
    expect(partsReasoning(parts)).toBe("One edit is enough.\n\nAgain.")
    expect(partsReasoning([result()])).toBeNull()
    expect(partsConfirm([...parts, confirm])).toEqual(confirm)
    expect(partsConfirm(parts)).toBeNull()
  })

  it("names tools and the prompt each call sent", () => {
    expect(toolLabel("edit_image")).toBe("Edit")
    expect(toolLabel("remove_background")).toBe("Remove background")
    expect(toolLabel("new_tool")).toBe("new_tool")
    const [step] = toolSteps([editCall])
    expect(sentPrompt(step.call)).toBe("make the raincoat red leather")
    expect(
      sentPrompt({ name: "generate_image", arguments: [["prompt", " a fox "]] })
    ).toBe("a fox")
    expect(sentPrompt(null)).toBeNull()
  })

  it("says what came of a call", () => {
    const ok = (images: string[]) =>
      result({ images }) as ToolResultPart & { type: "toolResult" }
    expect(resultLine(ok(["img_2"]))).toBe("Made 1 picture.")
    expect(resultLine(ok(["img_2", "img_3"]))).toBe("Made 2 pictures.")
    expect(resultLine(ok([]))).toBe("Done.")
    expect(resultLine(null)).toBe("Didn't finish.")
    expect(
      resultLine(
        result({
          ok: false,
          response: '{"ok":false,"error":"Blocked by a safety check."}',
        }) as ToolResultPart
      )
    ).toBe("Blocked by a safety check.")
    expect(
      resultLine(result({ ok: false, response: "oops" }) as ToolResultPart)
    ).toBe("It didn't work.")
    expect(
      keptNote(
        result({
          response: '{"ok":true,"kept_untouched":"14% of the picture changed"}',
        }) as ToolResultPart
      )
    ).toBe("14% of the picture changed")
    expect(keptNote(result() as ToolResultPart)).toBeNull()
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

  it("puts how much changed, or why it skipped, on the chip", () => {
    expect(keepUntouchedChip({ applied: true, changedFraction: 0.14 })).toBe(
      "Kept untouched areas · 14% changed"
    )
    expect(keepUntouchedChip({ applied: true, changedFraction: 0.003 })).toBe(
      "Kept untouched areas · under 1% changed"
    )
    expect(keepUntouchedChip({ applied: true })).toBe("Kept untouched areas")
    expect(
      keepUntouchedChip({ applied: false, skippedReason: "the picture moved" })
    ).toBe("Didn't keep untouched areas · the picture moved")
    expect(keepUntouchedChip({ applied: false })).toBe(
      "Didn't keep untouched areas"
    )
    expect(keepUntouchedChip(null)).toBeNull()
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
