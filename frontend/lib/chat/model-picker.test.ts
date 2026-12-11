import { describe, expect, it } from "vitest"
import { makeBlueprint } from "@/test/fixtures"
import { chatModelOptions, newChatBlueprintId } from "./model-picker"

const klein = makeBlueprint({ id: "klein", name: "Klein", arch: "flux2" })
const qwenEdit = makeBlueprint({
  id: "qwen-edit",
  name: "Qwen Edit",
  arch: "qwen-image",
  flowType: "edit",
})
const zImage = makeBlueprint({ id: "z", name: "Z", arch: "z-image" })

describe("chat model picker rules", () => {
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
