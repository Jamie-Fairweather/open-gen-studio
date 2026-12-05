import type { LoraPack, LoraStackEntry } from "@/lib/host"

/**
 * Official LoRA packs removed by updates (#299), by id, with the name to show since the
 * library no longer lists them. A saved stack or an old gallery image can still name them.
 */
export const RETIRED_LORAS: Readonly<Record<string, string>> = {
  "age-slider": "THE age slider",
  "cinematic-shot": "Cinematic Shot",
  "lenovo-ultrareal": "Lenovo UltraReal",
}

/** Prefix of the list id of an Official pack whose id a Mine pack also uses. */
const OFFICIAL_REF_PREFIX = "official@"

/** Name to show for a LoRA id the library no longer lists (retired, or a deleted Mine pack). */
export function goneLoraName(id: string): string {
  const plain = id.startsWith(OFFICIAL_REF_PREFIX)
    ? id.slice(OFFICIAL_REF_PREFIX.length)
    : id
  return RETIRED_LORAS[plain] ?? plain
}

/** A stack split into the entries whose pack is still listed and the names of the rest. */
export interface StackWithoutGone {
  kept: LoraStackEntry[]
  /** Names of the dropped entries, in stack order. */
  gone: string[]
}

/** Drop the entries of `stack` whose pack `packs` no longer lists, and name them. */
export function dropGoneLoras(
  stack: readonly LoraStackEntry[],
  packs: readonly LoraPack[]
): StackWithoutGone {
  const known = new Set(packs.map((p) => p.id))
  const kept: LoraStackEntry[] = []
  const gone: string[] = []
  for (const entry of stack) {
    if (known.has(entry.id)) kept.push(entry)
    else gone.push(goneLoraName(entry.id))
  }
  return { kept, gone }
}

/**
 * One plain line saying the LoRAs named `gone` were left out, e.g. "Cinematic Shot isn't
 * available any more, so it was left out." Empty when nothing was.
 */
export function goneLorasNote(gone: readonly string[]): string {
  if (gone.length === 0) return ""
  if (gone.length === 1) {
    return `The LoRA ${gone[0]} isn't available any more, so it was left out.`
  }
  const names = `${gone.slice(0, -1).join(", ")} and ${gone[gone.length - 1]}`
  return `The LoRAs ${names} aren't available any more, so they were left out.`
}
