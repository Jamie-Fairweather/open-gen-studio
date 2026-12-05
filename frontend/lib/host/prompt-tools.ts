import { commands, type ImageSetMode } from "@/lib/generated/bindings"
import { invokeWithImage } from "./raw-image"
import type { Job, PromptToolsModelId, PromptToolsModels } from "./types"

/**
 * The Prompt Tools models (Qwen3.5 9B and 4B) via `list_prompt_tools_models`: each one's
 * size, GPU memory need and readiness, the one recommended for this GPU, and the active
 * one (null when none is installed, so the tools stay locked).
 */
export async function listPromptToolsModels(): Promise<PromptToolsModels> {
  return commands.listPromptToolsModels()
}

/** Save which installed model the tools use via `set_prompt_tools_model`. */
export async function setPromptToolsModel(
  model: PromptToolsModelId
): Promise<void> {
  await commands.setPromptToolsModel(model)
}

/**
 * Enqueue the install of the Prompt Tools model `providerId` names (`qwen3.5-9b`,
 * `qwen3.5-4b`) via `ensure_prompt_tools_provider` (Download Manager).
 */
export async function ensurePromptToolsProvider(
  providerId: string
): Promise<void> {
  await commands.ensurePromptToolsProvider(providerId)
}

/**
 * Save a dropped, pasted or picked image for Image to Prompt or the Studio's start, style
 * or control image via `save_temp_tool_image`;
 * returns its path. The bytes go as a raw body, not JSON. The host decides the type from the
 * bytes and refuses anything but PNG, JPEG and WebP up to `MAX_IMAGE_BYTES`.
 */
export async function saveTempToolImage(bytes: Uint8Array): Promise<string> {
  return invokeWithImage<string>("save_temp_tool_image", bytes)
}

/**
 * Save the image on the system clipboard as an upload via `paste_tool_image`, like
 * `saveTempToolImage` (Paste and Ctrl+V for Image to Prompt and the Studio's start, style
 * and control images: the host reads the clipboard, so no browser permission is needed and
 * a file copied in the file manager works too). Returns its path, or null when the
 * clipboard holds no image.
 */
export async function pasteToolImage(): Promise<string | null> {
  return commands.pasteToolImage()
}

/**
 * Delete an upload the Image to Prompt panel no longer shows via `discard_temp_tool_image`.
 * Safe with any path: the host only deletes its own uploads that no queued job reads.
 */
export async function discardTempToolImage(path: string): Promise<void> {
  await commands.discardTempToolImage(path)
}

/**
 * Queue image→prompt via `run_image_to_prompt` on `imagePaths` (one to
 * `IMAGE_TO_PROMPT_MAX_IMAGES`, in order); returns immediately, result on
 * `jobs://progress`. No `model` runs the active one; `thinking` defaults to off; `mode`
 * (what to write from several images) defaults to "common" and is ignored for one image.
 */
export async function runImageToPrompt(args: {
  imagePaths: string[]
  format: string
  target: string
  arch?: string | null
  model?: PromptToolsModelId | null
  thinking?: boolean
  mode?: ImageSetMode
}): Promise<Job> {
  return commands.runImageToPrompt({
    imagePaths: args.imagePaths,
    format: args.format,
    target: args.target,
    arch: args.arch ?? null,
    model: args.model ?? null,
    thinking: args.thinking ?? false,
    mode: args.mode ?? "common",
  })
}

/**
 * Queue prompt enhance via `run_prompt_enhance`; returns immediately as a Job. No `model`
 * runs the active one; `thinking` defaults to off.
 */
export async function runPromptEnhance(args: {
  prompt: string
  target: string
  arch?: string | null
  mode?: string | null
  model?: PromptToolsModelId | null
  thinking?: boolean
}): Promise<Job> {
  return commands.runPromptEnhance({
    prompt: args.prompt,
    target: args.target,
    arch: args.arch ?? null,
    mode: args.mode ?? null,
    model: args.model ?? null,
    thinking: args.thinking ?? false,
  })
}
