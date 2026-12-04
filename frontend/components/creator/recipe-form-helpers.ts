import type { ArchDef } from "@/lib/creator-arches"
import type { ModelEntry } from "@/lib/generated/bindings"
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

/**
 * Defaults to save: the arch's product defaults, then the saved pack's own defaults
 * (only while the arch is unchanged, so a hand-set size, seed or extra key survives an
 * edit), then the values the form edits.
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
  }
  const optional = [
    "clipType",
    "auraShift",
    "sd3Shift",
    "weightDtype",
    "mu",
    "std",
    "cfgOverride",
    "cfgOverrideStart",
    "cfgOverrideEnd",
  ] as const
  for (const key of optional) {
    const value = arch.defaults[key]
    if (value != null && value !== "") fromArch[key] = value
  }
  const formValues: Record<string, unknown> = arch.usesGuidance
    ? { steps: edited.steps, guidance: edited.guidance, cfg: 1 }
    : { steps: edited.steps, cfg: edited.cfg }
  return { ...fromArch, ...(saved ?? {}), ...formValues }
}

/** One model-slot draft per arch slot, filename guessed from the default URL. */
export function draftsForArch(arch: ArchDef): ModelDraft[] {
  return arch.slots.map((s) => {
    const url = s.defaultUrl ?? ""
    return {
      role: s.role,
      path: s.path,
      filename: filenameFromUrl(url),
      url,
    }
  })
}
