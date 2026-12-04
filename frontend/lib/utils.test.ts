import { describe, expect, it } from "vitest"
import { cn } from "./utils"

describe("cn", () => {
  it("merges class names and resolves tailwind conflicts", () => {
    expect(cn("px-2", "px-4", false && "hidden", "text-sm")).toBe(
      "px-4 text-sm"
    )
  })

  it("treats the app's small text sizes as sizes, not colours", () => {
    expect(cn("text-sm text-muted-foreground", "text-2xs")).toBe(
      "text-muted-foreground text-2xs"
    )
    expect(cn("text-2xs", "text-3xs text-foreground")).toBe(
      "text-3xs text-foreground"
    )
  })

  it("merges the label tracking with other letter-spacing", () => {
    expect(cn("tracking-label uppercase", "tracking-wide")).toBe(
      "uppercase tracking-wide"
    )
    expect(cn("tracking-tight", "tracking-label")).toBe("tracking-label")
  })
})
