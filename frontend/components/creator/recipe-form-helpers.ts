import type { ArchDef, ModelSlotDef } from "@/lib/creator-arches"
import {
  SAVED_DEFAULT_RANGES,
  type ModelEntry,
  type SavedDefaultRange,
} from "@/lib/generated/bindings"
import type { BlueprintModelEntry as BlueprintModelInfo } from "@/lib/host"

/** One model-slot draft: role, Comfy folder, filename, and download URL. */
export type ModelDraft = {
  role: string
  path: string
  filename: string
  url: string
}

/** Last path segment of a download URL (query/hash stripped). */
export function filenameFromUrl(url: string): string {
  const trimmed = url.trim()
  if (!trimmed) return ""
  try {
    const parsed = new URL(trimmed)
    const segment = parsed.pathname.split("/").filter(Boolean).pop() ?? ""
    return decodeURIComponent(segment)
  } catch {
    const noQuery = trimmed.split(/[?#]/)[0]
    const segment = noQuery.split("/").filter(Boolean).pop() ?? ""
    try {
      return decodeURIComponent(segment)
    } catch {
      return segment
    }
  }
}

/**
 * The filename a slot's download is saved under: the slot's own name for its stock
 * download when it has one (FLUX 3's VAE is `flux2-vae.safetensors` upstream, but is not
 * Flux.2's file of that name), else the URL's last path segment.
 */
export function slotFilename(
  slot: Pick<ModelSlotDef, "defaultUrl" | "defaultFilename"> | undefined,
  url: string
): string {
  if (slot?.defaultFilename && url.trim() === slot.defaultUrl) {
    return slot.defaultFilename
  }
  return filenameFromUrl(url)
}

/** Page URLs (CivitAI, …) need a backend resolve for the real filename. */
export function needsProviderResolve(url: string): boolean {
  const u = url.trim().toLowerCase()
  if (!u) return false
  if (u.includes("civitai.com") || u.includes("civitai.red")) {
    // Direct API download already has a version id - still resolve for filename.
    return true
  }
  const guessed = filenameFromUrl(url)
  return !guessed.includes(".")
}

/**
 * Match a saved Blueprint's models to the arch slots the form shows. The first model
 * with a slot's role fills it (the recipe compiler picks the same one); every other
 * model is returned in `extras` so a save can keep it even though the form hides it.
 */
export function splitSavedModels(
  arch: ArchDef,
  models: BlueprintModelInfo[]
): { bySlot: Map<string, BlueprintModelInfo>; extras: BlueprintModelInfo[] } {
  const bySlot = new Map<string, BlueprintModelInfo>()
  const extras: BlueprintModelInfo[] = []
  const slotRoles = new Set(arch.slots.map((s) => s.role))
  for (const model of models) {
    const role = model.role ?? ""
    if (slotRoles.has(role) && !bySlot.has(role)) {
      bySlot.set(role, model)
    } else {
      extras.push(model)
    }
  }
  return { bySlot, extras }
}

/** Saved model as a manifest entry, unchanged (the backend re-checks `gated`). */
export function savedModelEntry(model: BlueprintModelInfo): ModelEntry {
  return {
    role: model.role ?? "",
    filename: model.filename,
    path: model.path,
    url: model.url ?? "",
    sha256: model.sha256 ?? null,
    gated: model.gated ?? false,
  }
}

/** Generate defaults the Blueprint form edits; everything else comes from the arch or the saved pack. */
export type EditedDefaults = {
  steps: number
  cfg: number
  guidance: number
}

/** The edited defaults as the form holds them: `null` while a field is empty. */
export type DraftDefaults = {
  [K in keyof EditedDefaults]: number | null
}

/**
 * Allowed values for one edited default: Rust's `SavedDefaultRange`, whose numbers the
 * bindings type as nullable (every Rust float is) though the table always sets them.
 */
export type DefaultRange = {
  [K in keyof SavedDefaultRange]: NonNullable<SavedDefaultRange[K]>
}

/**
 * Allowed values for Steps, CFG and Guidance, from Rust (`recipe::SAVED_DEFAULT_RANGES`),
 * which keeps them in line with the Generate sliders. Zero, negatives and empty never save.
 */
export const DEFAULT_RANGES: Record<keyof EditedDefaults, DefaultRange> =
  SAVED_DEFAULT_RANGES

/** What is wrong with one field's value, or `null` when it is in range. */
export function defaultFieldError(
  range: DefaultRange,
  value: number | null
): string | null {
  const allowed = `${range.min} to ${range.max}`
  if (value == null || !Number.isFinite(value)) {
    return `${range.label} needs a value from ${allowed}`
  }
  if (range.integer && !Number.isInteger(value)) {
    return `${range.label} must be a whole number from ${allowed}`
  }
  if (value < range.min || value > range.max) {
    return `${range.label} must be from ${allowed}`
  }
  return null
}

/**
 * The fields this arch's form shows: Guidance for distilled-guidance archs, neither
 * Guidance nor CFG for one that samples at CFG 1 without guidance (Flux.1 Schnell),
 * else CFG.
 */
export function editedDefaultKeys(arch: ArchDef): (keyof EditedDefaults)[] {
  if (arch.usesGuidance) return ["steps", "guidance"]
  return arch.cfgFixed ? ["steps"] : ["steps", "cfg"]
}

/**
 * The first shown field that can't be saved, as a message; `null` when all are fine.
 * Hidden fields are not checked (Save writes CFG 1 for guidance archs).
 */
export function draftDefaultsError(
  arch: ArchDef,
  draft: DraftDefaults
): string | null {
  for (const key of editedDefaultKeys(arch)) {
    const error = defaultFieldError(DEFAULT_RANGES[key], draft[key])
    if (error) return error
  }
  return null
}

/** A saved default if it is a usable value for `key`, else `fallback` (the arch's). */
export function loadedDefault(
  key: keyof EditedDefaults,
  saved: unknown,
  fallback: number
): number {
  // `Number(null)` is 0: only real numbers (or numeric strings) count as saved.
  const value =
    typeof saved === "number" || typeof saved === "string"
      ? Number(saved)
      : Number.NaN
  return defaultFieldError(DEFAULT_RANGES[key], value) == null
    ? value
    : fallback
}

/**
 * True when a model row holds a URL the user typed (or a saved pack loaded) rather
 * than the arch's prefilled default: switching arch would throw it away.
 */
export function hasEnteredModelUrls(
  arch: ArchDef,
  models: ModelDraft[]
): boolean {
  return models.some((m) => {
    const url = m.url.trim()
    if (!url) return false
    const slot = arch.slots.find((s) => s.role === m.role)
    return url !== (slot?.defaultUrl ?? "")
  })
}

/**
 * Defaults to save: the arch's product defaults and arch settings (`clipType`, …, from
 * the Rust profile), then the saved pack's own defaults (only while the arch is
 * unchanged, so a hand-set size, seed or extra key survives an edit), then the values
 * the form edits, then the picked variant's marker (`fluxVariant: "schnell"`), which
 * replaces any other one.
 */
export function defaultsForSave(
  arch: ArchDef,
  saved: Record<string, unknown> | null,
  edited: EditedDefaults
): Record<string, unknown> {
  // Size/seed are product defaults (arch size, seed always random=0) - not authorable here.
  const fromArch: Record<string, unknown> = {
    width: arch.defaults.width,
    height: arch.defaults.height,
    seed: 0,
    ...arch.tuning,
  }
  let formValues: Record<string, unknown>
  if (arch.usesGuidance) {
    formValues = { steps: edited.steps, guidance: edited.guidance, cfg: 1 }
  } else if (arch.cfgFixed) {
    formValues = { steps: edited.steps, cfg: 1 }
  } else {
    formValues = { steps: edited.steps, cfg: edited.cfg }
  }
  const out = { ...fromArch, ...(saved ?? {}), ...formValues }
  for (const key of arch.variantKeys) delete out[key]
  if (arch.variant) out[arch.variant.key] = arch.variant.value
  // No guidance input (Schnell): a guidance kept from the Dev pack would do nothing.
  if (arch.cfgFixed && !arch.usesGuidance) delete out.guidance
  return out
}

/** One model-slot draft per arch slot, with its stock download and the name it is saved as. */
export function draftsForArch(arch: ArchDef): ModelDraft[] {
  return arch.slots.map((s) => {
    const url = s.defaultUrl ?? ""
    return {
      role: s.role,
      path: s.path,
      filename: slotFilename(s, url),
      url,
    }
  })
}

/**
 * Why a Blueprint whose arch this build doesn't know opens read-only. `arch` is the
 * value saved in its manifest (empty when it has none).
 */
export function unknownArchMessage(arch: string): string {
  const what = arch
    ? `uses the model family "${arch}", which this version of Open Gen Studio doesn't know`
    : "has no model family set"
  return `This blueprint ${what}, so it opens read-only: saving it here would turn it into a different model family. Update the app, fix "arch" in its manifest.json, or convert it to a family this version knows.`
}

/** Shown over the form after converting a pack away from the unknown arch `from`. */
export function convertedNote(from: string): string {
  const old = from ? `"${from}"` : "no model family"
  return `This blueprint was saved with ${old}. Check its models and settings, then save to keep the new family. Leave without saving to keep it as it was.`
}

/**
 * What converting a pack of the unknown arch `from` to the family `to` does, said
 * before it happens. The models may not fit the new family, and Save drops whatever the
 * form doesn't show.
 */
export function convertArchWarning(from: string, to: string): string {
  const old = from ? `"${from}"` : "no model family"
  return `It opens as ${to} instead of ${old}. Saved models whose role matches a ${to} slot are kept, empty slots get ${to}'s defaults, and saved settings carry over where ${to} can use them. When you save, other models and settings are dropped. If the models weren't made for ${to}, its images will fail or look wrong. Nothing changes on disk until you save.`
}
