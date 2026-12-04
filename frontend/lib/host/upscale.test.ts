import { describe, expect, it } from "vitest"
import { defaultUsduDenoise, defaultUsduSteps } from "./upscale"

describe("defaultUsduSteps / defaultUsduDenoise", () => {
  it("turbo families take fewer steps and less denoise; anything unknown gets the safe middle", () => {
    expect(defaultUsduSteps("krea2")).toBe(8)
    expect(defaultUsduSteps("z-image")).toBe(8)
    expect(defaultUsduSteps("flux")).toBe(12)
    expect(defaultUsduSteps(null)).toBe(12)
    expect(defaultUsduSteps("not-arch")).toBe(12)
    expect(defaultUsduSteps()).toBe(12)

    expect(defaultUsduDenoise("krea2")).toBe(0.15)
    expect(defaultUsduDenoise("z-image")).toBe(0.15)
    expect(defaultUsduDenoise("flux")).toBe(0.2)
    expect(defaultUsduDenoise("flux2")).toBe(0.2)
    expect(defaultUsduDenoise("ideogram4")).toBe(0.2)
    expect(defaultUsduDenoise("sdxl")).toBe(0.25)
    expect(defaultUsduDenoise(null)).toBe(0.25)
    expect(defaultUsduDenoise("nope")).toBe(0.25)
    expect(defaultUsduDenoise()).toBe(0.25)
  })
})
