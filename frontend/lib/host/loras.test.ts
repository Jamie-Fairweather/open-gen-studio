import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  expandCivitaiLoraUrl: vi.fn(async () => ({ id: "c1" })),
  listLoras: vi.fn(async () => []),
  getLora: vi.fn(async () => ({ id: "l1" })),
  installLoraVariant: vi.fn(async () => {}),
  uninstallLoraVariant: vi.fn(async () => ({ removed: 1, kept: 0 })),
  saveUserLora: vi.fn(async () => ({ id: "u1" })),
  deleteUserLora: vi.fn(async () => {}),
  openUserLorasDir: vi.fn(async () => "/loras"),
  setUserLoraThumbnail: vi.fn(async () => "/t.png"),
  clearUserLoraThumbnail: vi.fn(async () => {}),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => `asset://${p}`,
}))

import {
  clearUserLoraThumbnail,
  deleteUserLora,
  expandCivitaiLoraUrl,
  getLora,
  installLoraVariant,
  uninstallLoraVariant,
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
  it("delegates expand/list/install/thumbnail APIs", async () => {
    await expandCivitaiLoraUrl("https://civitai.com/models/1")
    await listLoras()
    await getLora("l1")
    await installLoraVariant("l1", "flux")
    expect(commands.installLoraVariant).toHaveBeenCalledWith("l1", "flux")
    await expect(uninstallLoraVariant("l1", "flux")).resolves.toEqual({
      removed: 1,
      kept: 0,
    })
    expect(commands.uninstallLoraVariant).toHaveBeenCalledWith("l1", "flux")
    const input = { id: "u1", name: "L" } as never
    await saveUserLora(input)
    expect(commands.saveUserLora).toHaveBeenCalledWith(input)
    await deleteUserLora("u1")
    await openUserLorasDir()
    const srcBefore = packThumbnailSrc("/t.png")
    await setUserLoraThumbnail("u1", [9], "jpg")
    expect(commands.setUserLoraThumbnail).toHaveBeenCalledWith("u1", [9], "jpg")
    expect(packThumbnailSrc("/t.png")).not.toBe(srcBefore)
    await clearUserLoraThumbnail("u1")
    expect(commands.clearUserLoraThumbnail).toHaveBeenCalledWith("u1")
  })
})
