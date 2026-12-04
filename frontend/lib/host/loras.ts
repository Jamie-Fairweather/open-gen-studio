import { commands } from "@/lib/generated/bindings"
import { invokeWithImage, PACK_ID_HEADER } from "./raw-image"
import type { RecipeArch } from "@/lib/arch"
import { bumpPackThumbnails } from "./gallery"
import type {
  CivitaiLoraExpand,
  SaveUserLoraArgs,
  UninstallSummary,
} from "@/lib/generated/bindings"
import type { BrokenLoraPack, LoraPack } from "./types"

export type { UninstallSummary }

export type { CivitaiLoraExpand }

/** Expand a CivitAI URL into per-arch download URLs via `expand_civitai_lora_url`. */
export async function expandCivitaiLoraUrl(
  url: string
): Promise<CivitaiLoraExpand> {
  return commands.expandCivitaiLoraUrl(url)
}

/**
 * Installed + user LoRA packs via `list_loras`. When a Mine pack and an Official one
 * share an id, the Mine pack keeps the plain id and the Official one is `official@<id>`.
 */
export async function listLoras(): Promise<LoraPack[]> {
  return commands.listLoras()
}

/**
 * LoRA pack folders the library leaves out because their manifest can't be used, each
 * with the reason, via `list_broken_loras`.
 */
export async function listBrokenLoras(): Promise<BrokenLoraPack[]> {
  return commands.listBrokenLoras()
}

/** Single LoRA pack (variants, files, install state) via `get_lora`. */
export async function getLora(id: string): Promise<LoraPack> {
  return commands.getLora(id)
}

/** Remove a variant weight if unused via `uninstall_lora_variant`. */
export async function uninstallLoraVariant(
  id: string,
  arch: RecipeArch
): Promise<UninstallSummary> {
  return commands.uninstallLoraVariant(id, arch)
}

/** Persist a user-authored LoRA pack via `save_user_lora`. */
export async function saveUserLora(input: SaveUserLoraArgs): Promise<LoraPack> {
  return commands.saveUserLora(input)
}

/**
 * Delete a user-authored LoRA pack via `delete_user_lora`. Its variant files go first
 * (only those nothing else needs); the summary says what was removed and what was left.
 */
export async function deleteUserLora(id: string): Promise<UninstallSummary> {
  return commands.deleteUserLora(id)
}

/** Open the user-LoRAs folder in the OS file manager via `open_user_loras_dir`. */
export async function openUserLorasDir(): Promise<string> {
  return commands.openUserLorasDir()
}

/**
 * Write a custom thumbnail for a user LoRA via `set_user_lora_thumbnail`. The bytes go as a raw body
 * (the id in a header); the host judges the type from them, so the file name doesn't matter.
 */
export async function setUserLoraThumbnail(
  id: string,
  bytes: Uint8Array
): Promise<string> {
  const path = await invokeWithImage<string>("set_user_lora_thumbnail", bytes, {
    [PACK_ID_HEADER]: id,
  })
  bumpPackThumbnails()
  return path
}

/** Drop a user LoRA's custom thumbnail via `clear_user_lora_thumbnail`. */
export async function clearUserLoraThumbnail(id: string): Promise<void> {
  await commands.clearUserLoraThumbnail(id)
  bumpPackThumbnails()
}
