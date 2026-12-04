import { describe, expect, it } from "vitest"
import {
  blueprintVramFit,
  hasAtLeastGb,
  vramRequirementLabel,
} from "./hardware-fit"

const MIB = 1 / 1024

describe("hasAtLeastGb", () => {
  it("lets normal 16 GB RAM / 8 GB VRAM readings pass", () => {
    // Windows' usable total on a 16 GB PC, and an 8 GB card reported as 8188 MiB.
    expect(hasAtLeastGb(15.6, 16)).toBe(true)
    expect(hasAtLeastGb(8188 * MIB, 8)).toBe(true)
    expect(hasAtLeastGb(16, 16)).toBe(true)
  })

  it("still fails clearly smaller memory and unknown values", () => {
    expect(hasAtLeastGb(12, 16)).toBe(false)
    expect(hasAtLeastGb(6, 8)).toBe(false)
    expect(hasAtLeastGb(null, 8)).toBe(false)
    expect(hasAtLeastGb(undefined, 8)).toBe(false)
    expect(hasAtLeastGb(Number.NaN, 8)).toBe(false)
  })
})

describe("blueprintVramFit", () => {
  it("compares the manifest minimum with the detected VRAM", () => {
    expect(blueprintVramFit(8, 8188 * MIB)).toBe("fits")
    expect(blueprintVramFit(16, 8)).toBe("needs-more")
    expect(blueprintVramFit(12, 24)).toBe("fits")
  })

  it("is unknown when either side is", () => {
    expect(blueprintVramFit(null, 8)).toBeNull()
    expect(blueprintVramFit(8, null)).toBeNull()
    expect(blueprintVramFit(undefined, undefined)).toBeNull()
  })
})

describe("vramRequirementLabel", () => {
  it("builds the VRAM text from the manifest", () => {
    expect(vramRequirementLabel(12)).toBe("12 GB VRAM")
    expect(vramRequirementLabel(null)).toBeNull()
  })
})
