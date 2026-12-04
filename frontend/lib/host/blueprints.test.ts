import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  resolveModelUrl: vi.fn(async () => ({
    url: "https://x/y",
    filename: "y.safetensors",
  })),
  clearUserBlueprintThumbnail: vi.fn(async () => {}),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))
const invoke = vi.hoisted(() => vi.fn(async (): Promise<unknown> => "/t.png"))
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => `asset://${p}`,
  invoke,
}))

import {
  clearUserBlueprintThumbnail,
  resolveModelUrl,
  setUserBlueprintThumbnail,
} from "./blueprints"
import { packThumbnailSrc } from "./gallery"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("blueprints host calls", () => {
  it("resolves a model URL with no arch as null", async () => {
    await resolveModelUrl("https://hf.co/x")
    expect(commands.resolveModelUrl).toHaveBeenLastCalledWith(
      "https://hf.co/x",
      null
    )
    await resolveModelUrl("https://civitai.com/models/1", "sdxl")
    expect(commands.resolveModelUrl).toHaveBeenLastCalledWith(
      "https://civitai.com/models/1",
      "sdxl"
    )
  })

  it("sends a new thumbnail as raw bytes with the pack id in an encoded header", async () => {
    const bytes = new Uint8Array([1, 2])
    await expect(setUserBlueprintThumbnail("my pack é", bytes)).resolves.toBe(
      "/t.png"
    )
    // Never a JSON number array.
    expect(invoke).toHaveBeenCalledWith("set_user_blueprint_thumbnail", bytes, {
      headers: { "ogs-pack-id": "my%20pack%20%C3%A9" },
    })
  })

  it("setting or clearing a thumbnail changes thumbnail URLs, so the new picture shows", async () => {
    const before = packThumbnailSrc("/thumb.png")
    await setUserBlueprintThumbnail("u1", new Uint8Array([1]))
    const afterSet = packThumbnailSrc("/thumb.png")
    expect(afterSet).not.toBe(before)

    await clearUserBlueprintThumbnail("u1")
    expect(commands.clearUserBlueprintThumbnail).toHaveBeenCalledWith("u1")
    expect(packThumbnailSrc("/thumb.png")).not.toBe(afterSet)
  })
})
