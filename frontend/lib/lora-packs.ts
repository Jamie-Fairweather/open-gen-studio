import type { BlueprintDetail, LoraPack } from "@/lib/host"

/** A Blueprint as far as helper LoRAs care: its list id and where it comes from. */
export type HelperTarget = Pick<BlueprintDetail, "id" | "source">

/** Prefix of the list id of an Official pack whose id a Mine pack also uses. */
const OFFICIAL_REF_PREFIX = "official@"

/**
 * LoRA packs the LoRA picker and library list: the user's own (Mine) packs. Official LoRA
 * packs are helpers that power a Blueprint feature (Qwen Image Edit's 4-step Lightning),
 * offered only in the LoRA panel of the Blueprints they name (see `helperLorasFor`).
 */
export function pickableLoraPacks(packs: readonly LoraPack[]): LoraPack[] {
  return packs.filter((p) => p.source === "mine")
}

/**
 * Whether `pack` may run on `blueprint`. The user's own packs run on any Blueprint (their
 * arch decides); an Official helper only on the Official Blueprints its `helperFor` names.
 * The host refuses the same stacks, so the two never disagree.
 */
export function loraAllowedOn(
  pack: LoraPack,
  blueprint: HelperTarget | null | undefined
): boolean {
  if (pack.source === "mine") return true
  if (!blueprint || blueprint.source !== "official") return false
  const id = blueprint.id.startsWith(OFFICIAL_REF_PREFIX)
    ? blueprint.id.slice(OFFICIAL_REF_PREFIX.length)
    : blueprint.id
  return pack.helperFor.includes(id)
}

/** The Official helper LoRAs `blueprint` offers in its LoRA panel. */
export function helperLorasFor(
  packs: readonly LoraPack[],
  blueprint: HelperTarget | null | undefined
): LoraPack[] {
  return packs.filter(
    (p) => p.source === "official" && loraAllowedOn(p, blueprint)
  )
}
