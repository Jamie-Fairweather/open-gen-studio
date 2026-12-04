import { beforeEach, describe, expect, it, vi } from "vitest"

const host = await vi.hoisted(async () => {
  const { makeUpscaler } = await import("@/test/fixtures")
  return {
    listUpscalers: vi.fn(async () => [makeUpscaler({ id: "u1" })]),
    usduNodeReady: vi.fn(async () => true),
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

import { createTestStudioStore } from "@/test/create-test-store"
import { makeUpscaler } from "@/test/fixtures"
import { selectGenerating } from "@/components/studio/selectors/select-lane"
import {
  finishGenerateJob,
  refreshUpscaleCatalog,
} from "./host-listeners-shared"

beforeEach(() => vi.clearAllMocks())

describe("host-listeners-shared", () => {
  it("finishGenerateJob and refreshUpscaleCatalog", async () => {
    const store = createTestStudioStore()
    store.setState({
      jobQueue: [
        { jobId: "a", kind: "generate", status: "running" } as never,
        { jobId: "b", kind: "generate", status: "queued" } as never,
      ],
      genStep: { jobId: "a", step: 3, max: 4 },
      livePreviewSrc: "x",
    })
    finishGenerateJob(() => store.getState(), "a")
    expect(selectGenerating(store.getState())).toBe(true)
    expect(store.getState().genStep).toBeNull()
    expect(store.getState().livePreviewSrc).toBe("x")

    finishGenerateJob(() => store.getState(), "b")
    expect(selectGenerating(store.getState())).toBe(false)
    expect(store.getState().livePreviewSrc).toBeNull()

    refreshUpscaleCatalog(() => store.getState())
    await vi.waitFor(() =>
      expect(store.getState().upscaleModels).toEqual([
        makeUpscaler({ id: "u1" }),
      ])
    )
    expect(store.getState().usduReady).toBe(true)

    host.listUpscalers.mockRejectedValueOnce(new Error("x"))
    host.usduNodeReady.mockRejectedValueOnce(new Error("y"))
    refreshUpscaleCatalog(() => store.getState())
    await Promise.resolve()
  })
})
