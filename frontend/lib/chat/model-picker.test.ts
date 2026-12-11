import { describe, expect, it } from "vitest"
import { makeBlueprint } from "@/test/fixtures"
import {
  chatModelOptions,
  chatPickable,
  chatPickerBlueprints,
  newChatBlueprintId,
} from "./model-picker"

const klein = makeBlueprint({ id: "klein", name: "Klein", arch: "flux2" })
const qwenEdit = makeBlueprint({
  id: "qwen-edit",
  name: "Qwen Edit",
  arch: "qwen-image",
  flowType: "edit",
})
const zImage = makeBlueprint({ id: "z", name: "Z", arch: "z-image" })

describe("chat model picker rules", () => {
  it("the picker lists every image Blueprint that can edit, installed or not", () => {
    const dev = makeBlueprint({ id: "dev", arch: "flux2", modelsReady: 0 })
    const mineEdit = makeBlueprint({
      id: "mine",
      arch: "qwen-image",
      flowType: "edit",
      source: "mine",
      modelsReady: 0,
    })
    const blueprints = [
      zImage,
      klein,
      dev,
      makeBlueprint({ id: "vid", arch: "flux2", category: "video" }),
      makeBlueprint({
        id: "qwen-t2i",
        arch: "qwen-image",
        flowType: "txt2img",
      }),
      mineEdit,
      qwenEdit,
    ]
    expect(chatPickerBlueprints(blueprints).map((bp) => bp.id)).toEqual([
      "klein",
      "dev",
      "mine",
      "qwen-edit",
    ])
    // Only an installed one can be saved to a chat.
    expect(chatPickable(blueprints, "klein")).toBe(true)
    expect(chatPickable(blueprints, "dev")).toBe(false)
    expect(chatPickable(blueprints, "z")).toBe(false)
    expect(chatPickable(blueprints, "gone")).toBe(false)
  })

  it("offers installed image Blueprints that can edit, Mine ones too", () => {
    const options = chatModelOptions([
      zImage,
      klein,
      makeBlueprint({ id: "dev", arch: "flux2", modelsReady: 0 }),
      makeBlueprint({ id: "vid", arch: "flux2", category: "video" }),
      makeBlueprint({
        id: "mine",
        name: "Mine",
        arch: "flux2",
        source: "mine",
      }),
      qwenEdit,
    ])
    expect(options).toEqual([
      { id: "klein", name: "Klein" },
      { id: "mine", name: "Mine" },
      { id: "qwen-edit", name: "Qwen Edit" },
    ])
  })

  it("a new chat shows the last pick, then the Image tab's, then the first listed", () => {
    const options = chatModelOptions([zImage, klein, qwenEdit])
    expect(newChatBlueprintId(options, "qwen-edit", "klein")).toBe("qwen-edit")
    expect(newChatBlueprintId(options, "gone", "qwen-edit")).toBe("qwen-edit")
    expect(newChatBlueprintId(options, null, "z")).toBe("klein")
    expect(newChatBlueprintId(options, null, null)).toBe("klein")
    expect(newChatBlueprintId(options, null, " ")).toBe("klein")
    // Nothing listed: the Image tab's, as the host keeps it.
    expect(newChatBlueprintId([], "klein", "z")).toBe("z")
    expect(newChatBlueprintId([], "klein", null)).toBeNull()
  })
})
