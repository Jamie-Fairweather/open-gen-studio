import type {
  ChatAssetView,
  ChatPart,
  ConfirmPart,
  GalleryItem,
  KeepUntouchedRecord,
  ToolCall,
  ToolResultPart,
} from "@/lib/host"

/**
 * A message's parts (`ChatMessage.partsJson`), as the host wrote them. Text that can't be
 * read, or that isn't a list, gives none, so an old or broken row never breaks the
 * conversation. Entries without a known `type` are dropped.
 */
export function parseChatParts(json: string): ChatPart[] {
  let raw: unknown
  try {
    raw = JSON.parse(json)
  } catch {
    return []
  }
  if (!Array.isArray(raw)) return []
  return raw.filter(
    (part): part is ChatPart =>
      Boolean(part) &&
      typeof part === "object" &&
      ["approval", "reply", "toolResult", "confirm"].includes(
        (part as { type?: unknown }).type as string
      )
  )
}

/** One tool call a turn made, with what came of it: one fold of "What I did". */
export type ToolStep = {
  /** The tool, as the model called it. */
  tool: string
  /** The call's arguments; null when only its result is known. */
  call: ToolCall | null
  /** What came of it; null while it still runs, or when the turn ended before it did. */
  result: ToolResultPart | null
}

/**
 * The tool calls a message's `parts` record, in order, each with its result. A result for
 * an answer that couldn't be read at all (`tool: null`) is not a tool call, so it has no
 * step.
 */
export function toolSteps(parts: ChatPart[]): ToolStep[] {
  const steps: ToolStep[] = []
  let open: ToolStep | null = null
  for (const part of parts) {
    if (part.type === "reply" && part.call) {
      open = { tool: part.call.name, call: part.call, result: null }
      steps.push(open)
    } else if (part.type === "toolResult" && part.tool) {
      if (open && open.result === null && open.tool === part.tool) {
        open.result = part
      } else {
        steps.push({ tool: part.tool, call: null, result: part })
      }
      open = null
    }
  }
  return steps
}

/** Every reasoning the model wrote in a message's `parts`, one per answer; null for none. */
export function partsReasoning(parts: ChatPart[]): string | null {
  const thoughts = parts.flatMap((part) =>
    part.type === "reply" && part.reasoning?.trim()
      ? [part.reasoning.trim()]
      : []
  )
  return thoughts.length > 0 ? thoughts.join("\n\n") : null
}

/** The licence question a message's `parts` end on, if any. */
export function partsConfirm(parts: ChatPart[]): ConfirmPart | null {
  for (let i = parts.length - 1; i >= 0; i--) {
    const part = parts[i]
    if (part.type === "confirm") return part
  }
  return null
}

/** What each tool is called on screen. */
const TOOL_LABELS: Record<string, string> = {
  generate_image: "Generate",
  edit_image: "Edit",
  inpaint: "Inpaint",
  remove_background: "Remove background",
  upscale: "Upscale",
}

/** A tool's name on screen; a name the app doesn't know shows as the model wrote it. */
export function toolLabel(tool: string): string {
  return TOOL_LABELS[tool] ?? tool
}

/** The value of argument `key` in `call`, trimmed; null when it is missing or blank. */
export function callArgument(
  call: ToolCall | null,
  key: string
): string | null {
  const value = call?.arguments.find(([k]) => k === key)?.[1]?.trim()
  return value ? value : null
}

/** The prompt a tool call sent: an Edit's instruction, else its prompt. */
export function sentPrompt(call: ToolCall | null): string | null {
  return callArgument(call, "instruction") ?? callArgument(call, "prompt")
}

/** "1 picture", "3 pictures". */
function pictures(n: number): string {
  return n === 1 ? "1 picture" : `${n} pictures`
}

/** A tool result's JSON, or an empty object when it can't be read. */
function readResponse(response: string): Record<string, unknown> {
  try {
    const value: unknown = JSON.parse(response)
    return value && typeof value === "object" && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : {}
  } catch {
    return {}
  }
}

/** What came of a tool call, in plain words: what it made, or why it didn't work. */
export function resultLine(result: ToolResultPart | null): string {
  if (!result) return "Didn't finish."
  const response = readResponse(result.response)
  if (result.ok) {
    return result.images.length > 0
      ? `Made ${pictures(result.images.length)}.`
      : "Done."
  }
  const why =
    typeof response.error === "string"
      ? response.error
      : typeof response.needs_confirmation === "string"
        ? response.needs_confirmation
        : null
  return why ?? "It didn't work."
}

/** The "keep untouched areas" note a tool result carries, if any. */
export function keptNote(result: ToolResultPart | null): string | null {
  if (!result) return null
  const note = readResponse(result.response).kept_untouched
  return typeof note === "string" && note.trim() ? note : null
}

/**
 * How the "keep untouched areas" pass went on a gallery picture (its metadata's
 * `keepUntouched`); null for a picture no pass ran on, or a record that can't be read.
 */
export function keepUntouchedOf(
  item: GalleryItem | null
): KeepUntouchedRecord | null {
  if (!item) return null
  let raw: unknown
  try {
    raw = (JSON.parse(item.metadataJson) as Record<string, unknown> | null)
      ?.keepUntouched
  } catch {
    return null
  }
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null
  const record = raw as Record<string, unknown>
  if (typeof record.applied !== "boolean") return null
  return {
    applied: record.applied,
    skippedReason:
      typeof record.skippedReason === "string" && record.skippedReason.trim()
        ? record.skippedReason
        : null,
    changedFraction:
      typeof record.changedFraction === "number" &&
      Number.isFinite(record.changedFraction)
        ? record.changedFraction
        : null,
  }
}

/**
 * The chip under an Edit's picture: "Kept untouched areas · 14% changed" when the pass
 * blended the original back in, or why it skipped. Null when no pass ran.
 */
export function keepUntouchedChip(
  record: KeepUntouchedRecord | null
): string | null {
  if (!record) return null
  if (!record.applied) {
    return record.skippedReason
      ? `Didn't keep untouched areas · ${record.skippedReason}`
      : "Didn't keep untouched areas"
  }
  const fraction = record.changedFraction
  if (fraction == null) return "Kept untouched areas"
  const percent = Math.round(fraction * 100)
  return percent < 1
    ? "Kept untouched areas · under 1% changed"
    : `Kept untouched areas · ${Math.min(percent, 100)}% changed`
}

/** The gallery row a change mask belongs to (its `metaJson.galleryItemId`), if it says. */
function maskGalleryId(asset: ChatAssetView): string | null {
  try {
    const id = (JSON.parse(asset.metaJson) as Record<string, unknown> | null)
      ?.galleryItemId
    return typeof id === "string" && id ? id : null
  } catch {
    return null
  }
}

/**
 * The file of the change mask "keep untouched areas" saved for `picture`, among the
 * pictures its message lists; null when there is none, or its file is gone.
 */
export function changeMaskPath(
  assets: ChatAssetView[],
  picture: ChatAssetView
): string | null {
  const id = picture.galleryItem?.id
  if (!id) return null
  const mask = assets.find(
    (a) =>
      a.role === "change_mask" &&
      !a.deleted &&
      a.path &&
      maskGalleryId(a) === id
  )
  return mask?.path ?? null
}
