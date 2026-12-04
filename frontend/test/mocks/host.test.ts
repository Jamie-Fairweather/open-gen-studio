import { describe, expect, it, vi } from "vitest"
import * as realHost from "@/lib/host"
import { createHostMock } from "./host"

describe("createHostMock", () => {
  it("only mocks what @/lib/host still exports, keeping each export's kind", () => {
    const real = realHost as Record<string, unknown>
    const mock = createHostMock() as Record<string, unknown>
    for (const name of Object.keys(mock)) {
      expect(typeof real[name], name).toBe(typeof mock[name])
      if (typeof mock[name] !== "function") {
        expect(mock[name], name).toBe(real[name])
      }
    }
  })

  it("types overrides against the real host API", () => {
    // @ts-expect-error -- not a host function; typecheck catches stale mocks.
    createHostMock({ listDownloadJobs: vi.fn() })
    // @ts-expect-error -- wrong return type for a real host function.
    createHostMock({ listGallery: async () => [{ id: "g1" }] })

    const mock = createHostMock({ isTauri: () => true })
    expect(mock.isTauri()).toBe(true)
    expect(mock.listGallery).toHaveProperty("mock")
  })
})
