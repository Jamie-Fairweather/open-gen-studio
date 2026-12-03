import { describe, expect, it, vi } from "vitest"
import * as realHost from "@/lib/host"
import { createHostMock } from "./host"

describe("createHostMock", () => {
  it("only mocks functions that @/lib/host still exports", () => {
    const real = realHost as Record<string, unknown>
    for (const name of Object.keys(createHostMock())) {
      expect(typeof real[name], name).toBe("function")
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
