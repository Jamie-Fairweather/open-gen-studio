import type {
  Blueprint,
  CatalogOrigin,
  GalleryRecipe,
  LoraPack,
  LoraStackEntry,
  StudioTab,
  UpscaleKind,
} from "@/lib/host"
import { DEFAULT_UPSCALE_MODEL_ID } from "@/lib/generated/bindings"
import { defaultUsduDenoise, defaultUsduSteps } from "@/lib/host"
import { dropGoneLoras, type StackWithoutGone } from "@/lib/retired-loras"

/** True when every required model file is already on disk (or the pack has none). */
export function isInstalled(bp: Blueprint): boolean {
  return bp.modelCount === 0 || bp.modelsReady >= bp.modelCount
}

/** Catalog card origin pill text: the glossary's word for each origin. */
export type CatalogOriginLabel = "Official" | "Mine"

const ORIGIN_LABELS: Record<CatalogOrigin, CatalogOriginLabel> = {
  official: "Official",
  mine: "Mine",
}

/** The origin pill for a Catalog row (Blueprint or LoRA pack). */
export function catalogOriginLabel(origin: CatalogOrigin): CatalogOriginLabel {
  return ORIGIN_LABELS[origin]
}

/** Catalog card badge: Installed vs Not installed. */
export function catalogInstallLabel(
  installed: boolean
): "Installed" | "Not installed" {
  return installed ? "Installed" : "Not installed"
}

/** Prefer saved id, else first installed pack for the media tab, else first in list. */
export function pickDefaultBlueprintId(
  bps: Blueprint[],
  preferred: string | null | undefined,
  tab: StudioTab = "image"
): string | null {
  if (preferred && bps.some((bp) => bp.id === preferred)) return preferred
  const forTab = bps.filter((bp) => bp.category === tab)
  const installed = forTab.find(isInstalled)
  return installed?.id ?? forTab[0]?.id ?? null
}

/**
 * Full gallery reuse: every stored control except the prompt, LoRAs, Refine,
 * the start image, the ControlNet control image, the style reference and the
 * layout boxes (those are separate state, put back by the gallery's reuse).
 */
export function applyReuseAllSettings(
  base: Record<string, unknown>,
  recipe: GalleryRecipe
): Record<string, unknown> {
  const next = { ...base }
  for (const [key, value] of Object.entries(recipe.values)) {
    // LoRAs, Refine, the start image, the ControlNet, the style reference and
    // the layout boxes have their own controls.
    if (
      key === "prompt" ||
      key === "loras" ||
      key === "upscale" ||
      key === "img2img" ||
      key === "controlnet" ||
      key === "styleReference" ||
      key === "layout"
    ) {
      continue
    }
    next[key] = value
  }
  return next
}

/**
 * A seed taken from a gallery image, as a number that pins every Generate to
 * it. Null when missing, 0 (0 means a new random seed each time), or not a
 * seed the Seed control takes (negative, fractional, past the safe integers).
 */
export function lockedSeed(value: unknown): number | null {
  const seed =
    typeof value === "number"
      ? value
      : typeof value === "string" && value.trim() !== ""
        ? Number(value)
        : NaN
  return Number.isSafeInteger(seed) && seed > 0 ? seed : null
}

/** Toast line telling the user a reused seed now stays fixed. */
export function seedLockedNote(seed: number): string {
  return `Seed ${seed} is now locked; set it to 0 for a new seed each time.`
}

/**
 * The upscale model Refine starts on for this machine: the one the host marks
 * `isDefault` (SeedVR2 3B where the NVIDIA card runs it, the plain upscaler
 * on AMD, Intel or an older card), else the plain default.
 */
export function defaultUpscaleModelId(
  models: readonly { id: string; isDefault?: boolean }[]
): string {
  return models.find((m) => m.isDefault)?.id ?? DEFAULT_UPSCALE_MODEL_ID
}

/**
 * The upscale model Refine uses: the stored id when the list knows it, else
 * this machine's default, else the first model listed. The Refine menu and
 * the Generate payload both resolve through this, so they never disagree. With
 * no list yet, the stored id is kept.
 */
export function resolveUpscaleModelId(
  models: readonly { id: string; isDefault?: boolean }[],
  modelId: string
): string {
  if (models.some((m) => m.id === modelId)) return modelId
  const fallback = defaultUpscaleModelId(models)
  if (models.some((m) => m.id === fallback)) return fallback
  return models[0]?.id ?? (modelId || DEFAULT_UPSCALE_MODEL_ID)
}

/**
 * What Refine calls a model that restores detail as it upscales (SUPIR,
 * SeedVR2), or null for a plain upscale model. A restore model refines by
 * itself, so Ultimate SD Upscale never runs after it.
 */
export function restorerName(
  model: { kind: UpscaleKind } | undefined
): "SUPIR" | "SeedVR2" | null {
  if (model?.kind === "supir") return "SUPIR"
  if (model?.kind === "seedvr2") return "SeedVR2"
  return null
}

/** Refine / USDU settings stored on gallery items as `values.upscale`. */
export type ReusedUpscaleSettings = {
  enabled: boolean
  modelId: string
  usduEnabled: boolean
  usduScale: 2 | 4
  usduSteps: number
  usduDenoise: number
}

/** Hydrate Refine / USDU from gallery `values.upscale`; missing/invalid → defaults. */
export function upscaleFromRecipe(
  recipe: GalleryRecipe,
  arch?: string | null
): ReusedUpscaleSettings {
  const raw = recipe.values.upscale
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return {
      enabled: false,
      modelId: DEFAULT_UPSCALE_MODEL_ID,
      usduEnabled: false,
      usduScale: 2,
      usduSteps: defaultUsduSteps(arch),
      usduDenoise: defaultUsduDenoise(arch),
    }
  }
  const row = raw as {
    modelId?: unknown
    usdu?: unknown
    usduScale?: unknown
    usduSteps?: unknown
    usduDenoise?: unknown
  }
  const modelId =
    typeof row.modelId === "string" && row.modelId
      ? row.modelId
      : DEFAULT_UPSCALE_MODEL_ID
  const usduEnabled = row.usdu === true
  const usduScale = row.usduScale === 4 ? 4 : 2
  const stepsRaw = Number(row.usduSteps)
  const denoiseRaw = Number(row.usduDenoise)
  return {
    enabled: true,
    modelId,
    usduEnabled,
    usduScale,
    usduSteps: Number.isFinite(stepsRaw)
      ? Math.min(40, Math.max(1, Math.round(stepsRaw)))
      : defaultUsduSteps(arch),
    usduDenoise: Number.isFinite(denoiseRaw)
      ? Math.min(0.75, Math.max(0.05, denoiseRaw))
      : defaultUsduDenoise(arch),
  }
}

/**
 * Trigger words for `pack` on `arch`. A variant's own words replace the pack's (each
 * arch's file is often trained on a different word); with no arch, or a variant
 * without words of its own, the pack's words apply.
 */
export function loraTriggerWords(
  pack: LoraPack,
  arch?: string | null
): string[] {
  const own = arch
    ? pack.variants.find((v) => v.arch === arch)?.triggerWords
    : undefined
  return own && own.length > 0 ? own : pack.triggerWords
}

/**
 * A gallery image's `values.loras` read against the library: the stack entries whose pack
 * it still lists, and the names of the rest (packs an update retired or the user deleted).
 */
function readRecipeLoras(
  recipe: GalleryRecipe,
  packs: readonly LoraPack[]
): StackWithoutGone {
  const raw = recipe.values.loras
  if (!Array.isArray(raw)) return { kept: [], gone: [] }
  const entries: LoraStackEntry[] = []
  const unmatched: string[] = []
  for (const entry of raw) {
    if (!entry || typeof entry !== "object") continue
    const row = entry as {
      id?: unknown
      filename?: unknown
      strength?: unknown
    }
    const strength =
      typeof row.strength === "number" && Number.isFinite(row.strength)
        ? row.strength
        : null
    if (strength == null) continue
    if (typeof row.id === "string" && row.id) {
      entries.push({ id: row.id, strength })
      continue
    }
    // Older gallery items only stored resolved filename - map back to pack id.
    if (typeof row.filename === "string" && row.filename) {
      const pack = packs.find((p) =>
        p.variants.some((v) => v.filename === row.filename)
      )
      if (pack) entries.push({ id: pack.id, strength })
      else unmatched.push(row.filename)
    }
  }
  const { kept, gone } = dropGoneLoras(entries, packs)
  return { kept, gone: [...gone, ...unmatched] }
}

/**
 * Rebuild the LoRA stack from gallery `values.loras`; older items map filename → pack id.
 * LoRAs whose pack is gone are left out (`goneRecipeLoras` names them).
 */
export function lorasFromRecipe(
  recipe: GalleryRecipe,
  packs: readonly LoraPack[]
): LoraStackEntry[] {
  return readRecipeLoras(recipe, packs).kept
}

/** Names of the LoRAs a gallery image used whose pack the library no longer lists. */
export function goneRecipeLoras(
  recipe: GalleryRecipe,
  packs: readonly LoraPack[]
): string[] {
  return readRecipeLoras(recipe, packs).gone
}
