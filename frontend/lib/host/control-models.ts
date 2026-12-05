import { commands } from "@/lib/generated/bindings"
import type { ControlModelInfo, CustomNodeInfo } from "./types"

/**
 * The ControlNet, style reference and Select by name models the app installs with
 * one click, each with whether it is installed (`list_control_models`). Install and Uninstall go
 * through `ensureDownload` / `uninstallCatalogRow` with a `control-model` spec.
 */
export async function listControlModels(): Promise<ControlModelInfo[]> {
  return commands.listControlModels()
}

/**
 * The custom nodes ControlNet and style reference install on first use (the
 * preprocessors, IP-Adapter), each with whether it is on disk
 * (`list_custom_nodes`). Uninstall goes through `uninstallCatalogRow` with a
 * `custom-node` spec.
 */
export async function listCustomNodes(): Promise<CustomNodeInfo[]> {
  return commands.listCustomNodes()
}
