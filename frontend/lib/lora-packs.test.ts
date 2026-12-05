import { describe, expect, it } from "vitest"
import type { BlueprintDetail } from "@/lib/host"
import {
  helperLorasFor,
  loraAllowedOn,
  pickableLoraPacks,
} from "@/lib/lora-packs"
import { sentLoraStack, skippedLoraStack } from "@/lib/generate-lane"
import { makeLoraPack } from "@/test/fixtures"

const qwenVariant = {
  arch: "qwen-image",
  filename: "lightning.safetensors",
  path: "loras",
  url: "u",
  ready: true,
  triggerWords: [],
  license: null,
}

const lightning = makeLoraPack({
  id: "qwen-edit-lightning",
  name: "Lightning",
  source: "official",
  helperFor: ["qwen-image-edit-2511"],
  arches: ["qwen-image"],
  variants: [qwenVariant],
})
const mine = makeLoraPack({
  id: "my-style",
  name: "My style",
  source: "mine",
  arches: ["qwen-image"],
  variants: [{ ...qwenVariant, filename: "mine.safetensors" }],
})

function detail(id: string, source: "official" | "mine" = "official") {
  return {
    id,
    source,
    arch: "qwen-image",
    capabilities: { negative: true, loras: true },
  } as BlueprintDetail
}

describe("pickableLoraPacks", () => {
  it("keeps only the user's own packs", () => {
    expect(pickableLoraPacks([lightning, mine])).toEqual([mine])
  })
})

describe("loraAllowedOn / helperLorasFor", () => {
  it("offers a helper only on the Official Blueprints it names", () => {
    const edit = detail("qwen-image-edit-2511")
    expect(loraAllowedOn(lightning, edit)).toBe(true)
    expect(helperLorasFor([lightning, mine], edit)).toEqual([lightning])

    // Same arch, another Blueprint.
    const plain = detail("qwen-image-2512")
    expect(loraAllowedOn(lightning, plain)).toBe(false)
    expect(helperLorasFor([lightning, mine], plain)).toEqual([])

    // The Official copy of a shadowed Blueprint keeps its helper.
    expect(
      loraAllowedOn(lightning, detail("official@qwen-image-edit-2511"))
    ).toBe(true)
    // A Mine Blueprint with the same id is not the Official one.
    expect(
      loraAllowedOn(lightning, detail("qwen-image-edit-2511", "mine"))
    ).toBe(false)
    expect(loraAllowedOn(lightning, null)).toBe(false)
  })

  it("lets the user's own packs run on any Blueprint", () => {
    expect(loraAllowedOn(mine, detail("qwen-image-2512"))).toBe(true)
    expect(loraAllowedOn(mine, detail("x", "mine"))).toBe(true)
    expect(loraAllowedOn(mine, null)).toBe(true)
  })
})

describe("sentLoraStack with helpers", () => {
  const stack = [
    { id: "qwen-edit-lightning", strength: 1 },
    { id: "my-style", strength: 0.8 },
  ]
  const input = (id: string) => ({
    activeDetail: detail(id),
    activeArch: "qwen-image",
    loraStack: stack,
    loraPacks: [lightning, mine],
  })

  it("sends the helper on its Blueprint", () => {
    expect(sentLoraStack(input("qwen-image-edit-2511"))).toEqual(stack)
    expect(skippedLoraStack(input("qwen-image-edit-2511"))).toEqual([])
  })

  it("leaves the helper out elsewhere, and names it, as the host refuses it there", () => {
    expect(sentLoraStack(input("qwen-image-2512"))).toEqual([stack[1]])
    expect(skippedLoraStack(input("qwen-image-2512"))).toEqual([stack[0]])
  })
})
