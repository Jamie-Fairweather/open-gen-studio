import { describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  ensureDownload: vi.fn(async () => ({ status: "queued", jobId: "j1" })),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))

import { ensureDownload } from "./downloads"

describe("downloads host calls", () => {
  it("sends no ensure options as null, and given ones as they are", async () => {
    const spec = { url: "https://x", relativePath: "a" } as never
    await ensureDownload(spec)
    expect(commands.ensureDownload).toHaveBeenLastCalledWith(spec, null)
    await ensureDownload(spec, { force: true })
    expect(commands.ensureDownload).toHaveBeenLastCalledWith(spec, {
      force: true,
    })
  })
})
