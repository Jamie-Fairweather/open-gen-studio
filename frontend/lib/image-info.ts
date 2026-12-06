import { comfyChoiceLabel } from "@/lib/comfy-samplers"
import {
  CONTROL_TYPE_INFO,
  controlNetOf,
  formatControlStrength,
  type ControlType,
} from "@/lib/controlnet"
import type { GalleryRecipe, LoraPack } from "@/lib/host"
import { goneLoraName } from "@/lib/retired-loras"
import { labelledLayoutBoxes, layoutBoxesOf } from "@/lib/layout"
import { formatStyleStrength, styleStrengthOf } from "@/lib/style-reference"
import {
  VARY_MODE_LABEL,
  formatVaryStrength,
  varyModeOf,
  varyStrengthOf,
  type VaryMode,
} from "@/lib/vary"

/** A LoRA an image was made with, named for people (its pack name when installed). */
export type ImageInfoLora = { name: string; strength: number }

/**
 * The gallery image an image was made from: an Upscale of it, a Vary that started
 * from it, an Edit of it, or a Remove background of it. `id` is its gallery row,
 * which may since have been deleted.
 */
export type ImageSource = {
  id: string
  madeBy: "upscale" | "vary" | "edit" | "remove-background"
}

/**
 * What made a gallery image, read from the recipe stored with it. A field is null when
 * the image did not record it (older builds stored fewer settings), so the panel shows
 * only what is known rather than guessing from today's Blueprint.
 */
export type ImageInfo = {
  prompt: string | null
  negative: string | null
  seed: number | null
  /** Blueprint name when the image was made, else its id. */
  blueprint: string | null
  width: number | null
  height: number | null
  steps: number | null
  cfg: number | null
  guidance: number | null
  /** ComfyUI sampler id (`dpmpp_2m`); show it with `comfyChoiceLabel`. */
  sampler: string | null
  /** ComfyUI scheduler id (`karras`). */
  scheduler: string | null
  loras: ImageInfoLora[]
  /** How much of its start image a Vary redrew (0.05 to 1); null when made from noise. */
  varyStrength: number | null
  /** What its start image did (a Vary, an inpaint, an outpaint or an edit); null when made from noise. */
  varyMode: VaryMode | null
  /** What its ControlNet control image showed, and how strongly; null without one. */
  controlNet: { controlType: ControlType; strength: number } | null
  /** How strongly it followed its style reference picture; null without one. */
  styleStrength: number | null
  /** The labels of the layout boxes it placed things in, in order; empty without any. */
  layout: string[]
  /** The gallery image it was made from; null when it was made from scratch. */
  source: ImageSource | null
  /** Made in Chat mode (its record names a chat message). */
  fromChat: boolean
  /**
   * A chat Edit that had the original's untouched areas blended back in. Reuse rebuilds
   * the raw edit, not this blended picture, so the panel says so.
   */
  keepUntouchedApplied: boolean
}

/** One labelled setting line of the info panel and of "Copy all". */
export type ImageInfoRow = {
  label: string
  value: string
  /** The panel offers a copy button for it (the seed). */
  copy?: boolean
}

function text(raw: unknown): string | null {
  return typeof raw === "string" && raw.trim() !== "" ? raw.trim() : null
}

/** A finite number from a stored number or numeric string; null otherwise. */
function num(raw: unknown): number | null {
  const n =
    typeof raw === "number"
      ? raw
      : typeof raw === "string" && raw.trim() !== ""
        ? Number(raw)
        : Number.NaN
  return Number.isFinite(n) ? n : null
}

/** At most two decimals, no trailing zeros: 3.5, 1, 0.85. */
function formatNumber(n: number): string {
  return String(Math.round(n * 100) / 100)
}

/**
 * The stored LoRA stack, named from the installed packs. Newer rows store pack ids;
 * older ones only the resolved filename. A pack no longer installed keeps its raw id
 * or filename, so the panel still says what was used.
 */
function lorasOf(raw: unknown, packs: readonly LoraPack[]): ImageInfoLora[] {
  if (!Array.isArray(raw)) return []
  const out: ImageInfoLora[] = []
  for (const entry of raw) {
    if (!entry || typeof entry !== "object") continue
    const row = entry as {
      id?: unknown
      filename?: unknown
      strength?: unknown
    }
    const strength = num(row.strength)
    if (strength === null) continue
    const id = text(row.id)
    const filename = text(row.filename)
    const pack = id
      ? packs.find((p) => p.id === id)
      : filename
        ? packs.find((p) => p.variants.some((v) => v.filename === filename))
        : undefined
    // A pack an update retired keeps its old name (`goneLoraName`).
    const name = pack?.name ?? (id ? goneLoraName(id) : filename)
    if (name) out.push({ name, strength })
  }
  return out
}

/**
 * Where the image came from. A Remove background says so in its record. A Vary
 * (or an Edit) names its start image in `values.img2img`; an Upscale copies its
 * source's values (a Vary's `img2img` included), so a source the `img2img` does
 * not name was upscaled.
 */
function sourceOf(recipe: GalleryRecipe): ImageSource | null {
  const id = recipe.sourceId
  if (!id) return null
  if (recipe.backgroundRemoved) return { id, madeBy: "remove-background" }
  const img2img = recipe.values.img2img
  const start =
    !!img2img && typeof img2img === "object"
      ? (img2img as { sourceId?: unknown; edit?: unknown })
      : null
  if (start?.sourceId !== id) return { id, madeBy: "upscale" }
  return { id, madeBy: start.edit === true ? "edit" : "vary" }
}

/** Read an image's settings from its gallery recipe, LoRAs named from `loraPacks`. */
export function imageInfo(
  recipe: GalleryRecipe,
  loraPacks: readonly LoraPack[]
): ImageInfo {
  const v = recipe.values
  return {
    prompt: text(recipe.prompt),
    negative: text(v.negative),
    seed: num(v.seed),
    blueprint: text(recipe.blueprintName) ?? text(recipe.blueprintId),
    width: num(v.width),
    height: num(v.height),
    steps: num(v.steps),
    cfg: num(v.cfg),
    guidance: num(v.guidance),
    sampler: text(v.sampler),
    scheduler: text(v.scheduler),
    loras: lorasOf(v.loras, loraPacks),
    varyStrength: varyStrengthOf(v),
    varyMode: varyModeOf(v),
    controlNet: controlNetOf(v),
    styleStrength: styleStrengthOf(v),
    layout: labelledLayoutBoxes(layoutBoxesOf(v)).map((b) => b.label.trim()),
    source: sourceOf(recipe),
    fromChat: recipe.chat !== null,
    keepUntouchedApplied: recipe.keepUntouchedApplied,
  }
}

/** The settings lines (Blueprint to LoRAs), in panel order, skipping unknown ones. */
export function imageInfoRows(info: ImageInfo): ImageInfoRow[] {
  const rows: ImageInfoRow[] = []
  const add = (label: string, value: string | null, copy?: boolean) => {
    if (value !== null)
      rows.push(copy ? { label, value, copy } : { label, value })
  }
  add("Blueprint", info.blueprint)
  add(
    "Size",
    info.width !== null && info.height !== null
      ? `${info.width} × ${info.height}`
      : null
  )
  add("Seed", info.seed === null ? null : String(info.seed), true)
  add("Steps", info.steps === null ? null : formatNumber(info.steps))
  add("CFG", info.cfg === null ? null : formatNumber(info.cfg))
  add("Guidance", info.guidance === null ? null : formatNumber(info.guidance))
  add("Sampler", info.sampler === null ? null : comfyChoiceLabel(info.sampler))
  add(
    "Scheduler",
    info.scheduler === null ? null : comfyChoiceLabel(info.scheduler)
  )
  add(
    "LoRAs",
    info.loras.length > 0
      ? info.loras
          .map((l) => `${l.name} (${formatNumber(l.strength)})`)
          .join(", ")
      : null
  )
  add(
    VARY_MODE_LABEL[info.varyMode ?? "vary"],
    info.varyMode === "edit"
      ? "Changed as the prompt says"
      : info.varyStrength === null
        ? null
        : `${formatVaryStrength(info.varyStrength)} changed`
  )
  add(
    "ControlNet",
    info.controlNet === null
      ? null
      : `${CONTROL_TYPE_INFO[info.controlNet.controlType].label} (${formatControlStrength(info.controlNet.strength)})`
  )
  add(
    "Style reference",
    info.styleStrength === null ? null : formatStyleStrength(info.styleStrength)
  )
  add("Layout", info.layout.length > 0 ? info.layout.join(", ") : null)
  return rows
}

/**
 * Everything the panel shows as plain text, for "Copy all": the prompt first, then
 * one `Label: value` line per setting, so it pastes cleanly into notes or a chat.
 */
export function imageInfoText(info: ImageInfo): string {
  const lines: string[] = []
  if (info.prompt) lines.push(info.prompt)
  if (info.negative) lines.push(`Negative prompt: ${info.negative}`)
  for (const row of imageInfoRows(info)) {
    lines.push(`${row.label}: ${row.value}`)
  }
  return lines.join("\n")
}
