import { isRecipeArch } from "@/lib/arch"
import {
  commands,
  USDU_DEFAULTS,
  USDU_FALLBACK_DEFAULTS,
} from "@/lib/generated/bindings"
import type { UpscaleModelInfo } from "./types"

function usduDefaults(arch?: string | null) {
  return arch && isRecipeArch(arch)
    ? USDU_DEFAULTS[arch]
    : USDU_FALLBACK_DEFAULTS
}

/** Default USDU steps for an arch: the value Rust compiles with when none is sent. */
export function defaultUsduSteps(arch?: string | null): number {
  return usduDefaults(arch).steps
}

/** Default USDU denoise for an arch: the value Rust compiles with when none is sent. */
export function defaultUsduDenoise(arch?: string | null): number {
  return usduDefaults(arch).denoise
}

/** Installed + catalog upscale models via `list_upscalers`. */
export async function listUpscalers(): Promise<UpscaleModelInfo[]> {
  return commands.listUpscalers()
}

/** Whether the USDU custom node is installed and pinned via `usdu_node_ready`. */
export async function usduNodeReady(): Promise<boolean> {
  return commands.usduNodeReady()
}
