import { describe, expect, it } from "vitest"
import { makePromptToolsModels } from "@/test/fixtures"
import {
  recommendedBadge,
  smallGpuWarning,
  vramGbOnBox,
} from "./prompt-tools-models"

const MIB = 1024 * 1024
const GIB = 1024 * MIB

/** The 9B and 4B rows of a host answer recommending `recommended`. */
function rows(recommended: "qwen3.5-9b" | "qwen3.5-4b") {
  const [big, small] = makePromptToolsModels({ recommended }).models
  return { big, small }
}

describe("vramGbOnBox / recommendedBadge", () => {
  it("names the size on the box, which cards report a little under", () => {
    expect(vramGbOnBox(8188 * MIB)).toBe(8)
    expect(vramGbOnBox(12_282 * MIB)).toBe(12)
    expect(vramGbOnBox(null)).toBeNull()
    expect(recommendedBadge(24 * GIB)).toBe("Recommended for your GPU (24 GB)")
    expect(recommendedBadge(null)).toBe("Recommended")
  })
})

describe("smallGpuWarning", () => {
  it("warns when the model needs more GPU memory than the card has", () => {
    const { big, small } = rows("qwen3.5-4b")
    expect(smallGpuWarning(big, 8188 * MIB)).toBe(
      "May be slow or run out of memory on 8 GB."
    )
    expect(smallGpuWarning(small, 8188 * MIB)).toBeNull()
    // Even the 4B is more than a 6 GB card holds.
    expect(smallGpuWarning(small, 6 * GIB)).toBe(
      "May be slow or run out of memory on 6 GB."
    )
  })

  it("is quiet when the model fits", () => {
    const { big, small } = rows("qwen3.5-9b")
    expect(smallGpuWarning(big, 12_282 * MIB)).toBeNull()
    expect(smallGpuWarning(big, 24 * GIB)).toBeNull()
    expect(smallGpuWarning(small, 24 * GIB)).toBeNull()
  })

  it("with unknown memory, warns only off the recommended (safe) model", () => {
    const { big, small } = rows("qwen3.5-4b")
    expect(smallGpuWarning(small, null)).toBeNull()
    expect(smallGpuWarning(big, null)).toBe(
      "May be slow or run out of memory if your GPU has less than 12 GB."
    )
  })
})
