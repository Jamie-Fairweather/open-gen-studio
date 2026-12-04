import { commands } from "@/lib/generated/bindings"
import { invokeWithImage } from "./raw-image"
import type { Job, PromptToolsWeightInfo } from "./types"

/** Catalog of Prompt Tools weight files and readiness via `list_prompt_tools_weights`. */
export async function listPromptToolsWeights(): Promise<
  PromptToolsWeightInfo[]
> {
  return commands.listPromptToolsWeights()
}

/** Enqueue a prompt-tools provider install via `ensure_prompt_tools_provider` (Download Manager). */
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

/** Queue image→prompt via `run_image_to_prompt`; returns immediately, result on `jobs://progress`. */
export async function runImageToPrompt(args: {
  imagePath: string
  format: string
  target: string
  arch?: string | null
}): Promise<Job> {
  return commands.runImageToPrompt({
    imagePath: args.imagePath,
    format: args.format,
    target: args.target,
    arch: args.arch ?? null,
  })
}

/** Queue prompt enhance via `run_prompt_enhance`; returns immediately as a Job. */
export async function runPromptEnhance(args: {
  prompt: string
  target: string
  arch?: string | null
  mode?: string | null
}): Promise<Job> {
  return commands.runPromptEnhance({
    prompt: args.prompt,
    target: args.target,
    arch: args.arch ?? null,
    mode: args.mode ?? null,
  })
}
