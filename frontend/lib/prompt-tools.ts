/** Shared Format × Target helpers for Prompt Tools UI. */

import {
  IMAGE_TO_PROMPT_MAX_IMAGES,
  IMAGE_TO_PROMPT_SECTIONS,
  type ImageSetMode,
  type PromptFormat,
  type PromptTarget,
} from "@/lib/generated/bindings"

export { IMAGE_TO_PROMPT_MAX_IMAGES }

/** What Image to Prompt writes from several images — the IPC `ImageSetMode` enum. */
export type ImageSetModeId = ImageSetMode

/**
 * The mode chips shown once Image to Prompt has more than one image. Each has its own
 * instructions on the host; a single image ignores the mode.
 */
export const IMAGE_SET_MODES: {
  id: ImageSetModeId
  label: string
  hint: string
}[] = [
  {
    id: "common",
    label: "Common style",
    hint: "One prompt for the look they share.",
  },
  {
    id: "each",
    label: "Describe each",
    hint: "One prompt per image, in order.",
  },
  {
    id: "difference",
    label: "What's different",
    hint: "A list of what changes between them.",
  },
]

/** Parse a saved mode, falling back to "Common style" for anything unknown. */
export function parseImageSetMode(v: unknown): ImageSetModeId {
  return v === "each" || v === "difference" ? v : "common"
}

/**
 * Add `incoming` images to Image to Prompt's `current` list, in order: images already in
 * it are skipped, and anything past `IMAGE_TO_PROMPT_MAX_IMAGES` is left out (`overflow`)
 * so the caller can let go of those uploads and say so.
 */
export function addImagePaths(
  current: readonly string[],
  incoming: readonly string[]
): { paths: string[]; added: string[]; overflow: string[] } {
  const paths = [...current]
  const added: string[] = []
  const overflow: string[] = []
  for (const path of incoming) {
    if (paths.includes(path)) continue
    if (paths.length >= IMAGE_TO_PROMPT_MAX_IMAGES) {
      overflow.push(path)
      continue
    }
    paths.push(path)
    added.push(path)
  }
  return { paths, added, overflow }
}

/**
 * True for an Image to Prompt upload (`{library}/prompt-tools/upload_*`): a copy the host
 * deletes once the panel lets go of it and at the next launch, so it is never kept in the
 * saved session. Gallery images and other picked files are not uploads.
 */
export function isToolUpload(path: string | null | undefined): boolean {
  if (!path) return false
  return /(^|\/)prompt-tools\/upload_[^/]+$/i.test(path.replace(/\\/g, "/"))
}

/** Prompt Tools format id — same closed set as the IPC `PromptFormat` enum. */
export type PromptFormatId = PromptFormat
/** Prompt Tools model-family target; `auto` lets the host pick from the recipe arch. */
export type PromptTargetId = PromptTarget

export const PROMPT_FORMATS: {
  id: PromptFormatId
  label: string
}[] = [
  { id: "general", label: "General" },
  { id: "structured", label: "Structured" },
  { id: "graphicDesign", label: "Graphic design" },
  { id: "json", label: "JSON" },
]

export const PROMPT_TARGETS: {
  id: PromptTargetId
  label: string
}[] = [
  { id: "auto", label: "Auto" },
  { id: "flux", label: "Flux" },
  { id: "stableDiffusion", label: "Stable Diffusion" },
  { id: "ideogram", label: "Ideogram" },
  { id: "qwenImage", label: "Qwen Image" },
  { id: "zImageKrea", label: "Z-Image / Krea" },
]

/**
 * Target chips for a run on the active Image Blueprint, named `archName` (e.g. "SDXL").
 * "Auto" says which model it writes for ("Auto · SDXL"), since that is what the host
 * resolves it to.
 */
export function promptTargetOptions(
  archName: string | null | undefined
): { id: PromptTargetId; label: string }[] {
  if (!archName) return PROMPT_TARGETS
  return PROMPT_TARGETS.map((t) =>
    t.id === "auto" ? { ...t, label: `Auto · ${archName}` } : t
  )
}

export const ENHANCE_MODES: { id: string; label: string }[] = [
  { id: "expand", label: "Expand" },
  { id: "clean", label: "Clean" },
  { id: "style", label: "Style" },
  { id: "composition", label: "Composition" },
  { id: "concrete", label: "More concrete" },
  { id: "lighting", label: "Lighting / camera" },
  { id: "tags", label: "Tag-dense" },
  { id: "short", label: "Keep short" },
]

/** Preset looks when Mode = Style (encoded as mode `style:<id>`). */
export const STYLE_LOOKS: { id: string; label: string }[] = [
  { id: "cinematic", label: "Cinematic" },
  { id: "anime", label: "Anime" },
  { id: "product", label: "Product" },
  { id: "portrait", label: "Portrait" },
]

/** Encode enhance mode for IPC; Style becomes `style:<look>`. */
export function enhanceModePayload(
  mode: string,
  styleLook: string = "cinematic"
): string {
  if (mode === "style") return `style:${styleLook || "cinematic"}`
  return mode
}

export { IMAGE_TO_PROMPT_SECTIONS }

/** Section label (`Medium`, `Pose`, …); the Rust prompt asks for exactly these. */
export type StructuredFieldLabel =
  (typeof IMAGE_TO_PROMPT_SECTIONS)[number]["label"]

/** Section labels in display order, from the Rust-owned section list. */
export const STRUCTURED_FIELDS: readonly StructuredFieldLabel[] =
  IMAGE_TO_PROMPT_SECTIONS.map((s) => s.label)

/** Section editors for Structured / JSON output; keys are display labels, not JSON keys. */
export type StructuredFields = Record<StructuredFieldLabel, string>

/** Empty section editors, one per Rust section. */
export function emptyStructuredFields(): StructuredFields {
  const fields = {} as StructuredFields
  for (const label of STRUCTURED_FIELDS) fields[label] = ""
  return fields
}

function parseJsonObject(text: string): Record<string, unknown> | null {
  const trimmed = text.trim()
  if (!trimmed.startsWith("{")) return null
  try {
    const value: unknown = JSON.parse(trimmed)
    return typeof value === "object" && value !== null && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : null
  } catch {
    return null
  }
}

function isListOfText(v: unknown): v is (string | number)[] {
  return (
    Array.isArray(v) &&
    v.every((x) => typeof x === "string" || typeof x === "number")
  )
}

function parseJsonSections(obj: Record<string, unknown>) {
  const fields = emptyStructuredFields()
  let hit = false
  for (const { label, jsonKey } of IMAGE_TO_PROMPT_SECTIONS) {
    const v = obj[jsonKey]
    if (v === undefined || v === null) continue
    if (typeof v === "string") fields[label] = v.trim()
    else if (isListOfText(v)) fields[label] = v.map(String).join(", ")
    // Nested objects etc. can't round-trip through a text box.
    else return null
    hit = true
  }
  return hit ? fields : null
}

const SECTION_LINE = new RegExp(
  `^(${STRUCTURED_FIELDS.join("|")})\\s*:\\s*(.*)$`,
  "i"
)

function parseLabeledSections(text: string) {
  const fields = emptyStructuredFields()
  let current: StructuredFieldLabel | null = null
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim()
    if (!line) continue
    const m = SECTION_LINE.exec(line)
    if (m) {
      current = STRUCTURED_FIELDS.find(
        (f) => f.toLowerCase() === m[1].toLowerCase()
      )!
      const value = m[2].trim()
      fields[current] = fields[current] ? `${fields[current]}\n${value}` : value
    } else if (current) {
      // Wrapped or extra lines stay with the section above so nothing is lost.
      fields[current] = fields[current] ? `${fields[current]}\n${line}` : line
    } else {
      // Text before the first label would be lost in the editors.
      return null
    }
  }
  return current ? fields : null
}

/**
 * Split Structured (`Label: …` lines) or JSON output into section editors.
 * Returns null unless every bit of the text lands in a section, so callers
 * fall back to the raw text instead of silently dropping content.
 */
export function parseStructuredPrompt(text: string): StructuredFields | null {
  const trimmed = text.trim()
  if (!trimmed) return null
  const obj = parseJsonObject(trimmed)
  if (obj) return parseJsonSections(obj)
  return parseLabeledSections(trimmed)
}

/**
 * Section editors for an Image-to-Prompt result, or null to edit the raw text.
 * Only Structured and JSON ask for sections; Graphic design is one prose prompt. A run on
 * several images has one set of sections only for "Common style": "Describe each" writes
 * one per image and "What's different" a list, so those are edited as text.
 */
export function imageToPromptFields(
  text: string,
  format: PromptFormatId,
  imageCount = 1,
  mode: ImageSetModeId = "common"
): StructuredFields | null {
  if (format !== "structured" && format !== "json") return null
  if (imageCount > 1 && mode !== "common") return null
  return parseStructuredPrompt(text)
}

/** Join filled section editors back to `Label: value` lines, in section order. */
export function flattenStructuredFields(fields: StructuredFields): string {
  return STRUCTURED_FIELDS.filter((k) => fields[k].trim())
    .map((k) => `${k}: ${fields[k].trim()}`)
    .join("\n")
}

/**
 * Rebuild prompt text after a section edit, keeping the shape of `previous`.
 * JSON keeps every other key (e.g. `negative_suggestions`), leaves sections that
 * weren't changed as they were, and list values stay lists; labeled text is
 * re-flattened.
 */
export function renderStructuredFields(
  previous: string,
  fields: StructuredFields
): string {
  const obj = parseJsonObject(previous)
  if (!obj) return flattenStructuredFields(fields)
  const before = parseJsonSections(obj)
  const next: Record<string, unknown> = { ...obj }
  for (const { label, jsonKey } of IMAGE_TO_PROMPT_SECTIONS) {
    const value = fields[label].trim()
    // Untouched sections keep their original value, so a list item that
    // contains a comma isn't split just because another section was edited.
    if (before && before[label] === value) continue
    if (Array.isArray(obj[jsonKey])) {
      next[jsonKey] = value
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean)
    } else if (value || jsonKey in obj) {
      next[jsonKey] = value
    }
  }
  return JSON.stringify(next, null, 2)
}
