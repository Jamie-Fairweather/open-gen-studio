import {
  FALLBACK_ARCH_DEFAULTS,
  RECIPE_ARCH_DEFAULTS,
  RECIPE_ARCH_PROFILES,
  RECIPE_ARCHES,
  type RecipeArch,
} from "@/lib/generated/bindings"

export {
  RECIPE_ARCHES,
  RECIPE_ARCH_DEFAULTS,
  RECIPE_ARCH_PROFILES,
  type RecipeArch,
}

/** Type guard: string is a closed RecipeArch from IPC bindings. */
export function isRecipeArch(s: string): s is RecipeArch {
  return (RECIPE_ARCHES as readonly string[]).includes(s)
}

/** Display name for an arch id ("Flux.1" for `flux`); an unknown id is shown as-is. */
export function archLabel(arch: string): string {
  return isRecipeArch(arch) ? RECIPE_ARCH_PROFILES[arch].label : arch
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

/**
 * Whether a LoRA made for `loraArch` runs on a `modelArch` model: the same arch, or
 * two archs of one LoRA family from the Rust profile table (SDXL, Pony and
 * Illustrious). Same rule as `recipe::loras_compatible`.
 */
export function lorasCompatible(loraArch: string, modelArch: string): boolean {
  if (loraArch === modelArch) return true
  if (!isRecipeArch(loraArch) || !isRecipeArch(modelArch)) return false
  return (
    RECIPE_ARCH_PROFILES[loraArch].loraFamily ===
    RECIPE_ARCH_PROFILES[modelArch].loraFamily
  )
}

/**
 * The LoRA variant a model of `arch` loads: its own when the pack has one, else the
 * first one of the same LoRA family (an `sdxl` file on a Pony model). Same rule as
 * the generate-time `loras::variant_for_model`, so the stack shows, installs and
 * sends the file the backend will load.
 */
export function loraVariantFor<V extends { arch: string }>(
  variants: readonly V[],
  arch: string
): V | null {
  return (
    variants.find((v) => v.arch === arch) ??
    variants.find((v) => lorasCompatible(v.arch, arch)) ??
    null
  )
}
