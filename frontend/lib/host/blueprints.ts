import { commands } from "@/lib/generated/bindings"
import { invokeWithImage, PACK_ID_HEADER } from "./raw-image"
import { bumpPackThumbnails } from "./gallery"
import type {
  RecipeArch,
  SaveUserBlueprintArgs,
  UninstallSummary,
} from "@/lib/generated/bindings"
import type {
  Blueprint,
  BlueprintDetail,
  ModelFileEntry,
  ResolvedModelUrl,
} from "./types"

export type { UninstallSummary }

/** Catalog of official, installed, and user blueprints via `list_blueprints`. */
export async function listBlueprints(): Promise<Blueprint[]> {
  return commands.listBlueprints()
}

/**
 * Resolve a model page/file URL to a download URL + suggested filename. Pass the arch
 * the file is for: a CivitAI model page then resolves to its newest version for that
 * arch instead of the newest version of any base model.
 */
export async function resolveModelUrl(
  url: string,
  arch: RecipeArch | null = null
): Promise<ResolvedModelUrl> {
  return commands.resolveModelUrl(url, arch)
}

/** Remove unused weight files for a pack via `uninstall_blueprint`. */
export async function uninstallBlueprint(
  id: string
): Promise<UninstallSummary> {
  return commands.uninstallBlueprint(id)
}

/** Scan the models folder via `list_model_files`. */
export async function listModelFiles(): Promise<ModelFileEntry[]> {
  return commands.listModelFiles()
}

/** Open the models folder in the OS file manager via `open_models_dir`. */
export async function openModelsDir(): Promise<string> {
  return commands.openModelsDir()
}

/** Full blueprint detail (nodes, files, install state) via `get_blueprint`. */
export async function getBlueprint(id: string): Promise<BlueprintDetail> {
  return commands.getBlueprint(id)
}

/** Persist a user-authored blueprint via `save_user_blueprint`. */
export async function saveUserBlueprint(
  input: SaveUserBlueprintArgs
): Promise<string> {
  return commands.saveUserBlueprint(input)
}

/**
 * Delete a user-authored blueprint via `delete_user_blueprint`. Its model files go first
 * (only those nothing else needs); the summary says what was removed and what was left.
 */
export async function deleteUserBlueprint(
  id: string
): Promise<UninstallSummary> {
  return commands.deleteUserBlueprint(id)
}

/** Open the user-blueprints folder in the OS file manager via `open_user_blueprints_dir`. */
export async function openUserBlueprintsDir(): Promise<string> {
  return commands.openUserBlueprintsDir()
}

/**
 * Write a custom thumbnail for a user blueprint via `set_user_blueprint_thumbnail`. The bytes go as a raw body
 * (the id in a header); the host judges the type from them, so the file name doesn't matter.
 */
export async function setUserBlueprintThumbnail(
  id: string,
  bytes: Uint8Array
): Promise<string> {
  const path = await invokeWithImage<string>(
    "set_user_blueprint_thumbnail",
    bytes,
    {
      [PACK_ID_HEADER]: id,
    }
  )
  bumpPackThumbnails()
  return path
}

/** Drop a user blueprint's custom thumbnail via `clear_user_blueprint_thumbnail`. */
export async function clearUserBlueprintThumbnail(id: string): Promise<void> {
  await commands.clearUserBlueprintThumbnail(id)
  bumpPackThumbnails()
}
