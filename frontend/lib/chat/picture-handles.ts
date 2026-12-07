import type { ChatAssetView, ChatMessageView } from "@/lib/host"

/** A picture a handle (`img_2`) names, and the message that lists it. */
export type HandlePicture = {
  /** The message that lists it. */
  messageId: string
  /** The picture. */
  asset: ChatAssetView
}

/** True for a picture the agent gives a handle: one the user sent or a turn made. */
export function isConversationPicture(asset: ChatAssetView): boolean {
  return asset.role === "input" || asset.role === "output"
}

/** The Gallery id an asset row keeps in its `metaJson`, which outlives the picture. */
function metaGalleryId(asset: ChatAssetView): string | null {
  try {
    const id = (JSON.parse(asset.metaJson) as Record<string, unknown> | null)
      ?.galleryItemId
    return typeof id === "string" && id ? id : null
  } catch {
    return null
  }
}

/**
 * The same picture seen twice (a Gallery picture sent again) shares one handle, even once
 * it was deleted: a deleted Gallery picture is known by the id its row keeps in `metaJson`.
 */
function pictureKey(messageId: string, asset: ChatAssetView): string {
  const galleryId = asset.galleryItem?.id ?? metaGalleryId(asset)
  if (galleryId) return `gallery:${galleryId}`
  if (asset.path) return `file:${asset.path}`
  return `asset:${messageId}:${asset.idx}`
}

/**
 * The branch's picture handles, as the host numbers them (`chat/turn/history.rs`): walk
 * the branch from its first message and give each picture the user sent or a turn made
 * the next `img_N`, in listed order. A picture already named keeps its handle. One with
 * nothing left to show (deleted) keeps its handle too, so the handles after it never move.
 * Masks, change masks and raw edits get none.
 */
export function pictureHandles(
  messages: ChatMessageView[]
): Map<string, HandlePicture> {
  const handles = new Map<string, HandlePicture>()
  const seen = new Set<string>()
  for (const view of messages) {
    for (const asset of view.assets) {
      if (!isConversationPicture(asset)) continue
      const key = pictureKey(view.message.id, asset)
      if (seen.has(key)) continue
      seen.add(key)
      handles.set(`img_${handles.size + 1}`, {
        messageId: view.message.id,
        asset,
      })
    }
  }
  return handles
}

/** One run of reply text: plain words, or a picture handle that slipped in. */
export type ReplySegment =
  { kind: "text"; text: string } | { kind: "handle"; handle: string }

const HANDLE = /\bimg_\d+\b/g

/**
 * Split reply text around the picture handles (`img_2`) the model wrote, so the screen
 * can show each as its picture instead of the raw name.
 */
export function splitReplyHandles(text: string): ReplySegment[] {
  const out: ReplySegment[] = []
  let last = 0
  for (const match of text.matchAll(HANDLE)) {
    const at = match.index
    if (at > last) out.push({ kind: "text", text: text.slice(last, at) })
    out.push({ kind: "handle", handle: match[0] })
    last = at + match[0].length
  }
  if (last < text.length) out.push({ kind: "text", text: text.slice(last) })
  return out
}

/** The id of a picture's element in the conversation, so a handle can jump to it. */
export function chatPictureElementId(messageId: string, idx: number): string {
  return `chat-picture-${messageId}-${idx}`
}
