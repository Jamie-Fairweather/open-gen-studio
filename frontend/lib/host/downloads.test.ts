import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  ensureDownload: vi.fn(async () => ({ status: "queued", jobId: "j1" })),
  listDownloads: vi.fn(async () => ({
    active: null,
    queued: [],
    history: [],
  })),
  pauseDownload: vi.fn(async () => {}),
  resumeDownload: vi.fn(async () => {}),
  cancelDownload: vi.fn(async () => {}),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))

import {
  cancelDownload,
  ensureDownload,
  listDownloads,
  pauseDownload,
  resumeDownload,
} from "./downloads"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("downloads host wrappers", () => {
  it("delegates with nullish defaults for optional args", async () => {
    const spec = { url: "https://x", relativePath: "a" } as never
    await ensureDownload(spec)
    expect(commands.ensureDownload).toHaveBeenCalledWith(spec, null)
    await ensureDownload(spec, { force: true })
    expect(commands.ensureDownload).toHaveBeenCalledWith(spec, { force: true })

    await listDownloads()
    await pauseDownload("j1")
    await resumeDownload("j1")
    await cancelDownload("j1")
    expect(commands.cancelDownload).toHaveBeenCalledWith("j1")
  })
})
