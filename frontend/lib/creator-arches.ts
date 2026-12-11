/**
 * Creator arch registry: one row per Architecture picker choice, built from the Rust
 * tables in the generated bindings (`RECIPE_ARCH_PROFILES` for slots, labels,
 * capabilities, arch settings and variants; `RECIPE_ARCH_DEFAULTS` for stock
 * settings). Nothing here is written by hand, so the Creator and the compiler can't
 * disagree about a model family.
 */

import type {
  ArchModelSlot,
  RecipeCapabilities,
} from "@/lib/generated/bindings"
import {
  archLabel as profileLabel,
  isRecipeArch,
  RECIPE_ARCH_DEFAULTS,
  RECIPE_ARCH_PROFILES,
  RECIPE_ARCHES,
  type RecipeArch,
} from "@/lib/arch"

/** Creator/recipe architecture id — same closed set as IPC `RecipeArch`. */
type ArchId = RecipeArch

/**
 * Architecture picker value: the arch id, or `<arch>:<variant>` for a variant of it
 * (`flux:schnell`). The manifest stores the arch id plus the variant's `defaults` entry.
 */
type ArchKey = string

/** One downloadable weight slot for an arch; `defaultUrl` prefills the stock companion. */
type ModelSlotDef = {
  role: string
  path: string
  label: string
  required: boolean
  /** Stock companion URL prefilled when this arch is selected. */
  defaultUrl?: string
  /**
   * Filename the stock download is saved under, when it is not the URL's own name (FLUX
   * 3's VAE, which upstream shares a name with the Flux.2 VAE).
   */
  defaultFilename?: string
}

/** The manifest `defaults` entry that picks an arch variant (`fluxVariant: "schnell"`). */
type ArchVariantMarker = { key: string; value: string }

/** Creator UI arch registry row — one Architecture picker choice. */
type ArchDef = {
  /** Picker value (see {@link ArchKey}). */
  key: ArchKey
  /** Arch id written to the manifest. */
  id: ArchId
  label: string
  /** Shown under the Architecture picker: when to pick this arch (or another one). */
  hint?: string
  /** Shown above the model slots: what the default downloads need before they install. */
  modelsHint?: string
  slots: ModelSlotDef[]
  sampler: string
  scheduler: string
  /** Local metadata - always fully specified (IPC RecipeCapabilities fields are optional). */
  capabilities: Required<RecipeCapabilities>
  /** Steered by distilled guidance (Flux) instead of CFG. */
  usesGuidance: boolean
  /**
   * CFG is never edited: the graph always samples at CFG 1 (a guidance-distilled arch, and
   * Flux.1 Schnell, which has no guidance input either), or has no CFG at all (Ideogram 4.6,
   * whose profile says `hasCfg: false`).
   */
  cfgFixed: boolean
  defaults: {
    width: number
    height: number
    steps: number
    cfg: number
    seed: number
    guidance?: number
  }
  /**
   * Arch-specific `defaults` entries every new Blueprint of this arch gets
   * (`clipType`, `auraShift`, …), from the Rust profile's `tuning`.
   */
  tuning: Record<string, string | number>
  /** The `defaults` entry that marks this variant; `null` for the arch itself. */
  variant: ArchVariantMarker | null
  /** Every variant marker key the arch knows: a save sets only the picked one. */
  variantKeys: string[]
}

/** The profile's set tuning values, keyed by their manifest `defaults` key. */
function tuningDefaults(id: ArchId): Record<string, string | number> {
  const out: Record<string, string | number> = {}
  for (const [key, value] of Object.entries(RECIPE_ARCH_PROFILES[id].tuning)) {
    if (value != null && value !== "") out[key] = value
  }
  return out
}

/** Creator slot rows for a profile's (or a variant's) model slots. */
function slotDefs(slots: readonly ArchModelSlot[]): ModelSlotDef[] {
  return slots.map((s) => ({
    role: s.role,
    path: s.path,
    label: s.label,
    required: s.required,
    ...(s.defaultUrl ? { defaultUrl: s.defaultUrl } : {}),
    ...(s.defaultFilename ? { defaultFilename: s.defaultFilename } : {}),
  }))
}

/** The arch's own picker row. */
function baseDef(id: ArchId): ArchDef {
  const profile = RECIPE_ARCH_PROFILES[id]
  const stock = RECIPE_ARCH_DEFAULTS[id]
  const usesGuidance = stock.guidance != null
  return {
    key: id,
    id,
    label: profile.label,
    ...(profile.hint ? { hint: profile.hint } : {}),
    ...(profile.modelsHint ? { modelsHint: profile.modelsHint } : {}),
    slots: slotDefs(profile.slots),
    sampler: stock.sampler,
    scheduler: stock.scheduler,
    capabilities: { ...profile.capabilities },
    usesGuidance,
    cfgFixed: usesGuidance || !profile.hasCfg,
    defaults: {
      width: stock.size,
      height: stock.size,
      steps: stock.steps,
      cfg: stock.cfg,
      seed: 0,
      ...(stock.guidance != null ? { guidance: stock.guidance } : {}),
    },
    tuning: tuningDefaults(id),
    variant: null,
    variantKeys: [...new Set(profile.variants.map((v) => v.key))],
  }
}

/**
 * The arch row, then one row per variant: its steps, guidance only if it keeps it, and its
 * own models and capabilities when it has them (Flux.2 [klein]'s text encoder, no LoRAs).
 */
function archDefs(id: ArchId): ArchDef[] {
  const base = baseDef(id)
  const variants = RECIPE_ARCH_PROFILES[id].variants.map((v): ArchDef => {
    const usesGuidance = base.usesGuidance && v.guidance
    const { guidance, ...defaults } = base.defaults
    return {
      ...base,
      key: `${id}:${v.value}`,
      label: v.label,
      hint: v.hint ?? undefined,
      slots: v.slots ? slotDefs(v.slots) : base.slots,
      capabilities: v.capabilities
        ? { ...v.capabilities }
        : { ...base.capabilities },
      usesGuidance,
      defaults: {
        ...defaults,
        steps: v.steps,
        ...(usesGuidance && guidance != null ? { guidance } : {}),
      },
      variant: { key: v.key, value: v.value },
    }
  })
  return [base, ...variants]
}

const ARCHES: ArchDef[] = RECIPE_ARCHES.flatMap(archDefs)

const ARCH_ITEMS = ARCHES.map((a) => ({ label: a.label, value: a.key }))

/** Creator arch registry types — product metadata (slots/defaults), not IPC DTOs. */
export type { ArchId, ArchKey, ModelSlotDef, ArchDef, ArchVariantMarker }
export { ARCHES, ARCH_ITEMS }

/** Type guard: string is a Creator/RecipeArch id (same closed set as IPC). */
export function isArchId(value: string): value is ArchId {
  return isRecipeArch(value)
}

/** Display name for an arch id ("Flux.1" for `flux`); an unknown id is shown as-is. */
export function archLabel(arch: string): string {
  return profileLabel(arch)
}

/**
 * Whether switching the picker from `from` to `to` keeps the entered models: only between
 * rows of one arch with the same slots and stock downloads (Flux.1 and Flux.1 Schnell).
 * Flux.2 [klein] downloads another text encoder than Flux.2, so its models are redrafted.
 */
export function keepsModels(from: ArchDef, to: ArchDef): boolean {
  if (from.id !== to.id || from.slots.length !== to.slots.length) return false
  return from.slots.every((slot, i) => {
    const other = to.slots[i]
    return (
      slot.role === other.role &&
      slot.path === other.path &&
      slot.required === other.required &&
      slot.defaultUrl === other.defaultUrl &&
      slot.defaultFilename === other.defaultFilename
    )
  })
}

/**
 * The picker row a saved Blueprint opens as: its arch's variant when its `defaults`
 * carry that variant's marker (`fluxVariant: "schnell"`), else the arch itself;
 * `null` for an arch this build doesn't know.
 */
export function archDefFor(
  arch: string,
  defaults?: Record<string, unknown> | null
): ArchDef | null {
  if (!isArchId(arch)) return null
  const rows = ARCHES.filter((a) => a.id === arch)
  return (
    rows.find(
      (a) => a.variant != null && defaults?.[a.variant.key] === a.variant.value
    ) ??
    rows.find((a) => a.variant == null) ??
    null
  )
}
