import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  listPromptToolWeights: vi.fn(async () => []),
  ensurePromptToolsProvider: vi.fn(async () => {}),
  pasteToolImage: vi.fn(async () => "/tmp/pasted.png"),
  discardTempToolImage: vi.fn(async () => null),
  runImageToPrompt: vi.fn(async () => ({ id: "j1" })),
  runPromptEnhance: vi.fn(async () => ({ id: "j2" })),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))
const invoke = vi.hoisted(() =>
  vi.fn(async (): Promise<unknown> => "/tmp/x.png")
)
vi.mock("@tauri-apps/api/core", () => ({ invoke }))

import {
  discardTempToolImage,
  ensurePromptToolsProvider,
  listPromptToolWeights,
  pasteToolImage,
  runImageToPrompt,
  runPromptEnhance,
  saveTempToolImage,
} from "./prompt-tools"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("prompt-tools host wrappers", () => {
  it("delegates with null defaults for optional arch/mode", async () => {
    await listPromptToolWeights()
    await ensurePromptToolsProvider("local")

    // The image goes as a raw binary body, not a JSON number array.
    const bytes = new Uint8Array([1, 2, 3])
    await expect(saveTempToolImage(bytes)).resolves.toBe("/tmp/x.png")
    expect(invoke).toHaveBeenCalledWith("save_temp_tool_image", bytes, {
      headers: {},
    })
    await expect(pasteToolImage()).resolves.toBe("/tmp/pasted.png")
    await discardTempToolImage("/data/prompt-tools/upload_1.png")
    expect(commands.discardTempToolImage).toHaveBeenCalledWith(
      "/data/prompt-tools/upload_1.png"
    )

    await runImageToPrompt({
      imagePath: "/a.png",
      format: "general",
      target: "auto",
    })
    expect(commands.runImageToPrompt).toHaveBeenCalledWith({
      imagePath: "/a.png",
      format: "general",
      target: "auto",
      arch: null,
    })
    await runImageToPrompt({
      imagePath: "/a.png",
      format: "general",
      target: "auto",
      arch: "flux",
    })
    expect(commands.runImageToPrompt).toHaveBeenCalledWith({
      imagePath: "/a.png",
      format: "general",
      target: "auto",
      arch: "flux",
    })

    await runPromptEnhance({ prompt: "hi", target: "auto" })
    expect(commands.runPromptEnhance).toHaveBeenCalledWith({
      prompt: "hi",
      target: "auto",
      arch: null,
      mode: null,
    })
    await runPromptEnhance({
      prompt: "hi",
      target: "auto",
      arch: "sdxl",
      mode: "expand",
    })
    expect(commands.runPromptEnhance).toHaveBeenCalledWith({
      prompt: "hi",
      target: "auto",
      arch: "sdxl",
      mode: "expand",
    })
  })
})
