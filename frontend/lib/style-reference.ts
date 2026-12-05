import { isRecipeArch, RECIPE_ARCHES, RECIPE_ARCH_PROFILES } from "@/lib/arch"
import {
  STYLE_STRENGTH_DEFAULT,
  STYLE_STRENGTH_MAX,
  STYLE_STRENGTH_MIN,
  type ControlModelInfo,
  type StyleReference,
  type StyleReferenceRequest,
} from "@/lib/generated/bindings"
import type { StudioTab } from "@/lib/host"

export {
  STYLE_STRENGTH_DEFAULT,
  STYLE_STRENGTH_MAX,
  STYLE_STRENGTH_MIN,
  type StyleReference,
}

/** Steps of the style strength slider. */
export const STYLE_STRENGTH_STEP = 0.05

/**
 * The picture whose look the next Generate takes (a style reference): a
 * gallery image, or an image the user dropped or picked, saved as an upload.
 */
export type StyleImage = {
  /** The image's file: a gallery image, or the upload the host saved. */
  path: string
  /** The gallery row, when it is a gallery image (never deleted); null for an upload. */
  sourceId: string | null
}

/** How the Studio names what runs each kind of style reference. */
export const STYLE_REFERENCE_LABEL: Record<StyleReference, string> = {
  ipAdapterSd15: "IP-Adapter",
  ipAdapterSdxl: "IP-Adapter",
  fluxRedux: "Flux Redux",
  fluxUso: "USO",
  krea2StyleLora: "Krea 2 Style Reference",
}

/** A line on what each kind of style reference is like, for picking one. */
export const STYLE_REFERENCE_HINT: Record<StyleReference, string> = {
  ipAdapterSd15: "Takes the whole picture's look.",
  ipAdapterSdxl: "Takes the picture's look, not what it shows.",
  fluxRedux: "Mixes the picture into your prompt. Strong at high strength.",
  fluxUso:
    "ByteDance's style model: copies brushwork and colours while your prompt sets the scene.",
  krea2StyleLora: "Krea 2's own style LoRA.",
}

/** The style references that run on the IP-Adapter custom node. */
const IP_ADAPTER_STYLES: readonly StyleReference[] = [
  "ipAdapterSd15",
  "ipAdapterSdxl",
]

/** Whether `style` runs on the IP-Adapter custom node (not on core nodes). */
export function runsIpAdapter(style: StyleReference): boolean {
  return IP_ADAPTER_STYLES.includes(style)
}

/**
 * The ways an `arch` Blueprint takes a style reference, the one a request that
 * picks none gets first; empty when it takes none (or the arch is unknown).
 * From the Rust profile table, the fact the compiler checks.
 */
export function styleReferencesOf(
  arch: string | null | undefined
): readonly StyleReference[] {
  if (!arch || !isRecipeArch(arch)) return []
  return RECIPE_ARCH_PROFILES[arch].styleReferences
}

/**
 * How an `arch` Blueprint takes a style reference: `picked` when the arch runs
 * it, else the arch's first; null when it takes none (or the arch is unknown).
 */
export function styleReferenceOf(
  arch: string | null | undefined,
  picked: StyleReference | null = null
): StyleReference | null {
  const styles = styleReferencesOf(arch)
  if (picked && styles.includes(picked)) return picked
  return styles[0] ?? null
}

/**
 * The archs that take a style reference, as people read them ("SDXL, SD 1.5
 * or Flux.1"). Pony and Illustrious run SDXL's, so they are not named apart.
 */
export function styleReferenceArchList(): string {
  const labels = RECIPE_ARCHES.filter((arch) => {
    const profile = RECIPE_ARCH_PROFILES[arch]
    return profile.styleReferences.length > 0 && profile.loraFamily === arch
  }).map((arch) => RECIPE_ARCH_PROFILES[arch].label)
  if (labels.length <= 1) return labels.join("")
  return `${labels.slice(0, -1).join(", ")} or ${labels.at(-1)}`
}

/** The catalog row holding `style`'s models, or null before the catalog loads. */
export function styleModelsFor(
  models: readonly ControlModelInfo[] | null,
  style: StyleReference | null
): ControlModelInfo | null {
  if (!models || !style) return null
  return (
    models.find(
      (m) => m.kind === "styleReference" && m.styleReference === style
    ) ?? null
  )
}

/**
 * A strength the host takes: from `STYLE_STRENGTH_MIN` to `STYLE_STRENGTH_MAX`,
 * in slider steps. Junk (not a number) is the default.
 */
export function clampStyleStrength(value: number): number {
  if (!Number.isFinite(value)) return STYLE_STRENGTH_DEFAULT
  const stepped = Math.round(value / STYLE_STRENGTH_STEP) * STYLE_STRENGTH_STEP
  const clamped = Math.min(
    STYLE_STRENGTH_MAX,
    Math.max(STYLE_STRENGTH_MIN, stepped)
  )
  // No float dust (0.35000000000000003) in what is sent and stored.
  return Math.round(clamped * 100) / 100
}

/** A strength as people read it: `60%`. */
export function formatStyleStrength(value: number): string {
  return `${Math.round(clampStyleStrength(value) * 100)}%`
}

/** The Studio's style reference state, as a Generate reads it. */
export type StyleReferenceInput = {
  styleImage?: StyleImage | null
  styleStrength?: number
  /**
   * The way picked to run it (Flux.1: Flux Redux or USO); omitted, null or one
   * the arch doesn't run means the arch's first.
   */
  styleMethod?: StyleReference | null
  studioTab: StudioTab
  activeArch: string | null
}

/**
 * The `values.styleReference` a Generate sends, or null when it has none: no
 * picture, a tab other than Image, or a Blueprint whose arch takes none. Where
 * the arch offers more than one way, it names the one that runs.
 */
export function styleReferenceRequest(
  input: StyleReferenceInput
): StyleReferenceRequest | null {
  if (!input.styleImage || input.studioTab !== "image") return null
  const style = styleReferenceOf(input.activeArch, input.styleMethod ?? null)
  if (style === null) return null
  return {
    path: input.styleImage.path,
    strength: clampStyleStrength(input.styleStrength ?? STYLE_STRENGTH_DEFAULT),
    ...(styleReferencesOf(input.activeArch).length > 1
      ? { method: style }
      : {}),
  }
}

/**
 * The catalog row a Generate must download first: the request needs a style
 * reference whose models the catalog says are not installed. Null when nothing
 * is missing, or before the catalog has loaded (the host checks again).
 */
export function missingStyleModels(
  input: StyleReferenceInput,
  models: readonly ControlModelInfo[] | null
): ControlModelInfo | null {
  if (!styleReferenceRequest(input)) return null
  const row = styleModelsFor(
    models,
    styleReferenceOf(input.activeArch, input.styleMethod ?? null)
  )
  return row && !row.ready ? row : null
}

/**
 * How strongly a gallery image followed its style reference, from its stored
 * values; null when it had none (or the record is junk).
 */
export function styleStrengthOf(
  values: Record<string, unknown>
): number | null {
  const raw = values.styleReference
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null
  const { path, strength } = raw as { path?: unknown; strength?: unknown }
  if (typeof path !== "string" || !path) return null
  return typeof strength === "number" && Number.isFinite(strength)
    ? clampStyleStrength(strength)
    : STYLE_STRENGTH_DEFAULT
}
