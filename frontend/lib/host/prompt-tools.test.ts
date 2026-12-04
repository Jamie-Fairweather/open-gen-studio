import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  runImageToPrompt: vi.fn(async () => ({ id: "j1" })),
  runPromptEnhance: vi.fn(async () => ({ id: "j2" })),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))
const invoke = vi.hoisted(() =>
  vi.fn(async (): Promise<unknown> => "/tmp/x.png")
)
vi.mock("@tauri-apps/api/core", () => ({ invoke }))

import {
  runImageToPrompt,
  runPromptEnhance,
  saveTempToolImage,
} from "./prompt-tools"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("prompt-tools host calls", () => {
  it("sends a picked image as a raw body, never a JSON number array", async () => {
    const bytes = new Uint8Array([1, 2, 3])
    await expect(saveTempToolImage(bytes)).resolves.toBe("/tmp/x.png")
    expect(invoke).toHaveBeenCalledWith("save_temp_tool_image", bytes, {
      headers: {},
    })
  })

  it("Image to Prompt sends no arch as null", async () => {
    const args = {
      imagePath: "/a.png",
      format: "general",
      target: "auto",
    } as const
    await runImageToPrompt(args)
    expect(commands.runImageToPrompt).toHaveBeenLastCalledWith({
      ...args,
      arch: null,
      model: null,
      thinking: false,
    })
    await runImageToPrompt({ ...args, arch: "flux" })
    expect(commands.runImageToPrompt).toHaveBeenLastCalledWith({
      ...args,
      arch: "flux",
      model: null,
      thinking: false,
    })
  })

  it("sends the chosen model and thinking with a run", async () => {
    await runImageToPrompt({
      imagePath: "/a.png",
      format: "json",
      target: "auto",
      model: "qwen3.5-9b",
      thinking: true,
    })
    expect(commands.runImageToPrompt).toHaveBeenLastCalledWith(
      expect.objectContaining({ model: "qwen3.5-9b", thinking: true })
    )
    await runPromptEnhance({
      prompt: "hi",
      target: "auto",
      model: "qwen3.5-4b",
      thinking: true,
    })
    expect(commands.runPromptEnhance).toHaveBeenLastCalledWith(
      expect.objectContaining({ model: "qwen3.5-4b", thinking: true })
    )
  })

  it("the Prompt Enhancer sends no arch or mode as null", async () => {
    await runPromptEnhance({ prompt: "hi", target: "auto" })
    expect(commands.runPromptEnhance).toHaveBeenLastCalledWith({
      prompt: "hi",
      target: "auto",
      arch: null,
      mode: null,
      model: null,
      thinking: false,
    })
    await runPromptEnhance({
      prompt: "hi",
      target: "auto",
      arch: "sdxl",
      mode: "expand",
    })
    expect(commands.runPromptEnhance).toHaveBeenLastCalledWith({
      prompt: "hi",
      target: "auto",
      arch: "sdxl",
      mode: "expand",
      model: null,
      thinking: false,
    })
  })
})
