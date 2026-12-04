import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  expandCivitaiLoraUrl: vi.fn(async () => ({ id: "c1" })),
  listLoras: vi.fn(async () => []),
  listBrokenLoras: vi.fn(async () => [
    { folder: "bad", source: "user", reason: "invalid manifest.json" },
  ]),
  getLora: vi.fn(async () => ({ id: "l1" })),
  uninstallLoraVariant: vi.fn(async () => ({
    removed: 1,
    kept: 0,
    skipped: 0,
    failed: [],
  })),
  saveUserLora: vi.fn(async () => ({ id: "u1" })),
  deleteUserLora: vi.fn(async () => ({
    removed: 1,
    kept: 1,
    skipped: 0,
    failed: [],
  })),
  openUserLorasDir: vi.fn(async () => "/loras"),
  clearUserLoraThumbnail: vi.fn(async () => {}),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))
const invoke = vi.hoisted(() => vi.fn(async (): Promise<unknown> => "/t.png"))
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => `asset://${p}`,
  invoke,
}))

import {
  clearUserLoraThumbnail,
  deleteUserLora,
  expandCivitaiLoraUrl,
  getLora,
  uninstallLoraVariant,
  listBrokenLoras,
  listLoras,
  openUserLorasDir,
  saveUserLora,
  setUserLoraThumbnail,
} from "./loras"
import { packThumbnailSrc } from "./gallery"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("loras host wrappers", () => {
  it("delegates expand/list/uninstall/thumbnail APIs", async () => {
    await expandCivitaiLoraUrl("https://civitai.com/models/1")
    await listLoras()
    await expect(listBrokenLoras()).resolves.toEqual([
      { folder: "bad", source: "user", reason: "invalid manifest.json" },
    ])
    await getLora("l1")
    await expect(uninstallLoraVariant("l1", "flux")).resolves.toEqual({
      removed: 1,
      kept: 0,
      skipped: 0,
      failed: [],
    })
    expect(commands.uninstallLoraVariant).toHaveBeenCalledWith("l1", "flux")
    const input = { id: "u1", name: "L" } as never
    await saveUserLora(input)
    expect(commands.saveUserLora).toHaveBeenCalledWith(input)
    await expect(deleteUserLora("u1")).resolves.toMatchObject({ kept: 1 })
    await openUserLorasDir()
    const srcBefore = packThumbnailSrc("/t.png")
    const bytes = new Uint8Array([9])
    await setUserLoraThumbnail("u1", bytes)
    expect(invoke).toHaveBeenCalledWith("set_user_lora_thumbnail", bytes, {
      headers: { "ogs-pack-id": "u1" },
    })
    expect(packThumbnailSrc("/t.png")).not.toBe(srcBefore)
    await clearUserLoraThumbnail("u1")
    expect(commands.clearUserLoraThumbnail).toHaveBeenCalledWith("u1")
  })
})
