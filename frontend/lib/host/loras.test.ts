import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  clearUserLoraThumbnail: vi.fn(async () => {}),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))
const invoke = vi.hoisted(() => vi.fn(async (): Promise<unknown> => "/t.png"))
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => `asset://${p}`,
  invoke,
}))

import { clearUserLoraThumbnail, setUserLoraThumbnail } from "./loras"
import { packThumbnailSrc } from "./gallery"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("loras host calls", () => {
  it("sends a new thumbnail as raw bytes with the pack id in a header", async () => {
    const bytes = new Uint8Array([9])
    await expect(setUserLoraThumbnail("u1", bytes)).resolves.toBe("/t.png")
    expect(invoke).toHaveBeenCalledWith("set_user_lora_thumbnail", bytes, {
      headers: { "ogs-pack-id": "u1" },
    })
  })

  it("setting or clearing a thumbnail changes thumbnail URLs, so the new picture shows", async () => {
    const before = packThumbnailSrc("/t.png")
    await setUserLoraThumbnail("u1", new Uint8Array([9]))
    const afterSet = packThumbnailSrc("/t.png")
    expect(afterSet).not.toBe(before)

    await clearUserLoraThumbnail("u1")
    expect(commands.clearUserLoraThumbnail).toHaveBeenCalledWith("u1")
    expect(packThumbnailSrc("/t.png")).not.toBe(afterSet)
  })
})
