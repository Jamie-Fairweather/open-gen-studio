import { describe, expect, it } from "vitest"
import type { CommercialUse } from "@/lib/host"
import { licenseBadgeLabel } from "./model-license"

describe("licenseBadgeLabel", () => {
  it("badges every license that isn't plainly commercial-OK", () => {
    const cases: [CommercialUse, string | null][] = [
      ["yes", null],
      ["no", "Non-commercial"],
      ["revenueCap", "Revenue cap"],
      ["unclear", "Check license"],
    ]
    for (const [use, label] of cases) {
      expect(licenseBadgeLabel(use), use).toBe(label)
    }
  })
})
