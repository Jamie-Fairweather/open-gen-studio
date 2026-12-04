import {
  FALLBACK_ARCH_DEFAULTS,
  RECIPE_ARCH_DEFAULTS,
  RECIPE_ARCHES,
  type RecipeArch,
} from "@/lib/generated/bindings"

export { RECIPE_ARCHES, RECIPE_ARCH_DEFAULTS, type RecipeArch }

/** Type guard: string is a closed RecipeArch from IPC bindings. */
export function isRecipeArch(s: string): s is RecipeArch {
  return (RECIPE_ARCHES as readonly string[]).includes(s)
}

/** One row of the Rust-owned stock settings table (`recipe::arch_defaults`). */
export type StockArchDefaults =
  (typeof RECIPE_ARCH_DEFAULTS)[RecipeArch] | typeof FALLBACK_ARCH_DEFAULTS

/**
 * Stock settings for an arch id from Rust; unknown or missing ids get the same
 * fallback row the compiler uses, so the UI and the graph never disagree.
 */
export function archDefaults(arch?: string | null): StockArchDefaults {
  return arch && isRecipeArch(arch)
    ? RECIPE_ARCH_DEFAULTS[arch]
    : FALLBACK_ARCH_DEFAULTS
}
