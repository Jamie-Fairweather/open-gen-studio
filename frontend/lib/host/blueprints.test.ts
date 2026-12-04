import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  listBlueprints: vi.fn(async () => [{ id: "bp1" }]),
  resolveModelUrl: vi.fn(async () => ({
    url: "https://x/y",
    filename: "y.safetensors",
  })),
  uninstallBlueprint: vi.fn(async () => ({
    removed: 1,
    kept: 0,
    skipped: 0,
    failed: [],
  })),
  listModelFiles: vi.fn(async () => []),
  openModelsDir: vi.fn(async () => "/models"),
  getBlueprint: vi.fn(async () => ({ id: "bp1", controls: [] })),
  saveUserBlueprint: vi.fn(async () => "user-bp"),
  deleteUserBlueprint: vi.fn(async () => ({
    removed: 2,
    kept: 0,
    skipped: 0,
    failed: ["vae/locked.safetensors"],
  })),
  openUserBlueprintsDir: vi.fn(async () => "/user-bps"),
  setUserBlueprintThumbnail: vi.fn(async () => "/thumb.png"),
  clearUserBlueprintThumbnail: vi.fn(async () => {}),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => `asset://${p}`,
}))

import {
  clearUserBlueprintThumbnail,
  deleteUserBlueprint,
  getBlueprint,
  uninstallBlueprint,
  listBlueprints,
  listModelFiles,
  openModelsDir,
  openUserBlueprintsDir,
  resolveModelUrl,
  saveUserBlueprint,
  setUserBlueprintThumbnail,
} from "./blueprints"
import { packThumbnailSrc } from "./gallery"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("blueprints host wrappers", () => {
  it("delegates list/get/uninstall/save/thumbnail APIs", async () => {
    await expect(listBlueprints()).resolves.toEqual([{ id: "bp1" }])
    expect(commands.listBlueprints).toHaveBeenCalledTimes(1)

    await resolveModelUrl("https://hf.co/x")
    expect(commands.resolveModelUrl).toHaveBeenCalledWith(
      "https://hf.co/x",
      null
    )
    await resolveModelUrl("https://civitai.com/models/1", "sdxl")
    expect(commands.resolveModelUrl).toHaveBeenCalledWith(
      "https://civitai.com/models/1",
      "sdxl"
    )

    await expect(uninstallBlueprint("bp1")).resolves.toEqual({
      removed: 1,
      kept: 0,
      skipped: 0,
      failed: [],
    })
    expect(commands.uninstallBlueprint).toHaveBeenCalledWith("bp1")
    await listModelFiles()
    await openModelsDir()

    await expect(getBlueprint("bp1")).resolves.toMatchObject({ id: "bp1" })
    expect(commands.getBlueprint).toHaveBeenCalledWith("bp1")

    const input = { id: "u1", name: "User" } as never
    await saveUserBlueprint(input)
    expect(commands.saveUserBlueprint).toHaveBeenCalledWith(input)
    await expect(deleteUserBlueprint("u1")).resolves.toMatchObject({
      removed: 2,
      failed: ["vae/locked.safetensors"],
    })
    await openUserBlueprintsDir()
    const srcBefore = packThumbnailSrc("/thumb.png")
    await setUserBlueprintThumbnail("u1", [1, 2], "png")
    expect(commands.setUserBlueprintThumbnail).toHaveBeenCalledWith(
      "u1",
      [1, 2],
      "png"
    )
    // Same path, new image: thumbnail URLs must change so it shows.
    const srcAfterSet = packThumbnailSrc("/thumb.png")
    expect(srcAfterSet).not.toBe(srcBefore)
    await clearUserBlueprintThumbnail("u1")
    expect(commands.clearUserBlueprintThumbnail).toHaveBeenCalledWith("u1")
    expect(packThumbnailSrc("/thumb.png")).not.toBe(srcAfterSet)
  })
})
