import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  listJobs: vi.fn(async () => []),
  generateImage: vi.fn(async () => ({ id: "j1" })),
  cancelJob: vi.fn(async () => ({ id: "j1" })),
  listJobQueue: vi.fn(async () => ({ items: [] })),
  listJobHistory: vi.fn(async () => []),
  pauseJob: vi.fn(async () => ({ id: "j1" })),
  resumeJob: vi.fn(async () => ({ id: "j1" })),
  reorderJobQueue: vi.fn(async () => ({ items: [] })),
  clearJobQueue: vi.fn(async () => {}),
  deleteJobHistoryItem: vi.fn(async () => {}),
  clearJobHistory: vi.fn(async () => {}),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))

import {
  cancelJob,
  clearJobHistory,
  clearJobQueue,
  deleteJobHistoryItem,
  generateImage,
  listJobHistory,
  listJobQueue,
  listJobs,
  pauseJob,
  reorderJobQueue,
  resumeJob,
} from "./generate"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("generate host wrappers", () => {
  it("delegates job queue APIs", async () => {
    await listJobs()
    await generateImage("bp1", { seed: 1 })
    await cancelJob("j1")
    await listJobQueue()
    await listJobHistory()
    await pauseJob("j1")
    await resumeJob("j1")
    await reorderJobQueue(["a", "b"])
    await clearJobQueue()
    await deleteJobHistoryItem("j1", true)
    await clearJobHistory(false)
    expect(commands.clearJobHistory).toHaveBeenCalledWith(false)
    expect(commands.listJobHistory).toHaveBeenCalledWith(null, 100)
    await listJobHistory({ at: 3, seq: 4 }, 10)
    expect(commands.listJobHistory).toHaveBeenCalledWith({ at: 3, seq: 4 }, 10)
  })
})
