import { archDefaults } from "@/lib/arch"
import { commands } from "@/lib/generated/bindings"
import type { UpscaleModelInfo } from "./types"

/** Default USDU steps for an arch, from the Rust stock table (turbo archs refine in fewer). */
export function defaultUsduSteps(arch?: string | null): number {
  return archDefaults(arch).usduSteps
}

/** Default USDU denoise for an arch, from the Rust stock table (distilled archs stay low). */
export function defaultUsduDenoise(arch?: string | null): number {
  return archDefaults(arch).usduDenoise
}

/** Installed + catalog upscale models via `list_upscalers`. */
export async function listUpscalers(): Promise<UpscaleModelInfo[]> {
  return commands.listUpscalers()
}

/** Whether the USDU custom node is installed and pinned via `usdu_node_ready`. */
export async function usduNodeReady(): Promise<boolean> {
  return commands.usduNodeReady()
}
