import { commands } from "@/lib/generated/bindings"
import type { ControlModelInfo } from "./types"

/**
 * The ControlNet and style reference models the app installs with one click, each
 * with whether it is installed (`list_control_models`). Install and Uninstall go
 * through `ensureDownload` / `uninstallCatalogRow` with a `control-model` spec.
 */
export async function listControlModels(): Promise<ControlModelInfo[]> {
  return commands.listControlModels()
}
