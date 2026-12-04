import { describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  listJobHistory: vi.fn(async () => []),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))

import { listJobHistory } from "./generate"

describe("generate host calls", () => {
  it("job history starts from the newest, 100 at a time, unless asked otherwise", async () => {
    await listJobHistory()
    expect(commands.listJobHistory).toHaveBeenLastCalledWith(null, 100)
    await listJobHistory({ at: 3, seq: 4 }, 10)
    expect(commands.listJobHistory).toHaveBeenLastCalledWith(
      { at: 3, seq: 4 },
      10
    )
  })
})
