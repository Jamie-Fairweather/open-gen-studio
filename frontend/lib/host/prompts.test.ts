import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  listPrompts: vi.fn(async () => []),
  savePrompt: vi.fn(async () => ({ id: "p1" })),
  unsavePrompt: vi.fn(async () => null),
  forgetPrompt: vi.fn(async () => null),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))

import {
  forgetPrompt,
  listPrompts,
  PROMPT_LIBRARY_LIMIT,
  savePrompt,
  unsavePrompt,
} from "./prompts"

describe("prompt library host calls", () => {
  beforeEach(() => vi.clearAllMocks())

  it("lists a library list with a search and a limit", async () => {
    await listPrompts("recent")
    expect(commands.listPrompts).toHaveBeenLastCalledWith(
      "recent",
      "",
      PROMPT_LIBRARY_LIMIT
    )
    await listPrompts("saved", "red car", 5)
    expect(commands.listPrompts).toHaveBeenLastCalledWith("saved", "red car", 5)
  })

  it("saves, unsaves and forgets prompts", async () => {
    await expect(savePrompt("a fox")).resolves.toEqual({ id: "p1" })
    expect(commands.savePrompt).toHaveBeenLastCalledWith("a fox", "")
    await savePrompt("a fox", "blur")
    expect(commands.savePrompt).toHaveBeenLastCalledWith("a fox", "blur")
    await expect(unsavePrompt("p1")).resolves.toBeUndefined()
    expect(commands.unsavePrompt).toHaveBeenCalledWith("p1")
    await expect(forgetPrompt("p2")).resolves.toBeUndefined()
    expect(commands.forgetPrompt).toHaveBeenCalledWith("p2")
  })
})
