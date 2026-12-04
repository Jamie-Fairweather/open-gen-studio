import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  listJobs: vi.fn(async () => []),
  generateImages: vi.fn(async () => [{ id: "j1" }]),
  retryJob: vi.fn(async () => ({ id: "j2" })),
  cancelJob: vi.fn(async () => ({ id: "j1" })),
  listJobQueue: vi.fn(async () => ({ items: [] })),
  listJobHistory: vi.fn(async () => []),
  pauseJob: vi.fn(async () => ({ id: "j1" })),
  resumeJob: vi.fn(async () => ({ id: "j1" })),
  reorderJobQueue: vi.fn(async () => ({ seq: 1, items: [] })),
  clearJobQueue: vi.fn(async () => ({ seq: 1, items: [] })),
  deleteJobHistoryItem: vi.fn(async () => {}),
  clearJobHistory: vi.fn(async () => {}),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))

import {
  cancelJob,
  clearJobHistory,
  clearJobQueue,
  deleteJobHistoryItem,
  generateImages,
  listJobHistory,
  listJobQueue,
  listJobs,
  pauseJob,
  reorderJobQueue,
  resumeJob,
  retryJob,
} from "./generate"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("generate host wrappers", () => {
  it("delegates job queue APIs", async () => {
    await listJobs()
    await generateImages("bp1", { seed: 1 }, 3)
    expect(commands.generateImages).toHaveBeenCalledWith("bp1", { seed: 1 }, 3)
    await retryJob("j1")
    expect(commands.retryJob).toHaveBeenCalledWith("j1")
    await cancelJob("j1")
    await listJobQueue()
    await listJobHistory()
    await pauseJob("j1")
    await resumeJob("j1")
    await reorderJobQueue("a", 1)
    expect(commands.reorderJobQueue).toHaveBeenCalledWith("a", 1)
    await clearJobQueue(true)
    expect(commands.clearJobQueue).toHaveBeenCalledWith(true)
    await deleteJobHistoryItem("j1", true)
    await clearJobHistory(false)
    expect(commands.clearJobHistory).toHaveBeenCalledWith(false)
    expect(commands.listJobHistory).toHaveBeenCalledWith(null, 100)
    await listJobHistory({ at: 3, seq: 4 }, 10)
    expect(commands.listJobHistory).toHaveBeenCalledWith({ at: 3, seq: 4 }, 10)
  })
})
