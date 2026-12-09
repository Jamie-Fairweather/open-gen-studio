import type {
  ChatAssetView,
  ChatPart,
  ConfirmPart,
  GalleryItem,
  InstallModelPart,
  KeepUntouchedRecord,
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
      [
        "approval",
        "reply",
        "toolResult",
        "confirm",
        "installUpscaler",
        "installModel",
      ].includes((part as { type?: unknown }).type as string)
  )
}

/** The licence question a message's `parts` end on, if any. */
export function partsConfirm(parts: ChatPart[]): ConfirmPart | null {
  for (let i = parts.length - 1; i >= 0; i--) {
    const part = parts[i]
    if (part.type === "confirm") return part
  }
  return null
}

/**
 * The model a message's `parts` asked the user to install (a tool found it missing), if
 * any: the chat shows it as an Install card. A message saved before #476 names an
 * upscaler as `installUpscaler`; it reads as the same card, for an upscale.
 */
export function partsInstallModel(parts: ChatPart[]): InstallModelPart | null {
  for (let i = parts.length - 1; i >= 0; i--) {
    const part = parts[i]
    if (part.type === "installModel") {
      return {
        kind: part.kind,
        id: part.id,
        name: part.name,
        sizeBytes: part.sizeBytes,
        purpose: part.purpose,
      }
    }
    if (part.type === "installUpscaler") {
      return {
        kind: "upscale",
        id: part.modelId,
        name: part.name,
        sizeBytes: null,
        purpose: "upscale",
      }
    }
  }
  return null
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
