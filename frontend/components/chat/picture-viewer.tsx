"use client"

import { useStudioStore } from "@/components/studio/store"
import { ImageLightbox } from "@/components/workspace"
import { isConversationPicture } from "@/lib/chat/picture-handles"
import type { ChatAssetView, ChatPictureRef, ChatThreadView } from "@/lib/host"
import { pictureSrc } from "./chat-picture"

/** A picture of the branch on screen that the viewer can show. */
type Viewable = { ref: ChatPictureRef; asset: ChatAssetView; src: string }

/**
 * The pictures of the branch on screen the viewer steps through, first message first:
 * the ones the user sent and the ones turns made, leaving out deleted ones.
 */
export function viewablePictures(view: ChatThreadView | null): Viewable[] {
  return (view?.messages ?? []).flatMap((m) =>
    m.assets.filter(isConversationPicture).flatMap((asset) => {
      const src = pictureSrc(asset)
      return src
        ? [{ ref: { messageId: m.message.id, idx: asset.idx }, asset, src }]
        : []
    })
  )
}

/**
 * A chat picture shown large: the same viewer as Image mode, with zoom and pan, the
 * arrows (and Left and Right) stepping through the conversation's pictures, and copy,
 * save and show in Explorer for a Gallery picture. Nothing about how it was made: that
 * is Image mode's.
 */
export function ChatPictureViewer() {
  const viewing = useStudioStore((s) => s.chatViewing)
  const view = useStudioStore((s) => s.chatThreadView)
  const viewChatPicture = useStudioStore((s) => s.viewChatPicture)
  const copy = useStudioStore((s) => s.handleCopyGalleryImage)
  const saveAs = useStudioStore((s) => s.handleSaveGalleryItemAs)
  const reveal = useStudioStore((s) => s.handleRevealGalleryItem)
  const pictures = viewablePictures(view)
  const at = viewing
    ? pictures.findIndex(
        (p) =>
          p.ref.messageId === viewing.messageId && p.ref.idx === viewing.idx
      )
    : -1
  const shown = pictures[at]
  if (!shown) return null
  const before = pictures[at - 1]
  const after = pictures[at + 1]
  const item = shown.asset.galleryItem

  return (
    <ImageLightbox
      open
      onOpenChange={(open) => {
        if (!open) viewChatPicture(null)
      }}
      src={shown.src}
      alt={shown.asset.role === "input" ? "Sent by you" : "Made in this chat"}
      viewKey={`${shown.ref.messageId}:${shown.ref.idx}`}
      onPrevious={before ? () => viewChatPicture(before.ref) : undefined}
      onNext={after ? () => viewChatPicture(after.ref) : undefined}
      onCopy={
        item
          ? () => {
              // The store shows its own failure.
              copy(item.id).catch(() => {})
            }
          : undefined
      }
      onSaveAs={
        item
          ? () => {
              // The store shows its own failure.
              saveAs(item.id).catch(() => {})
            }
          : undefined
      }
      onReveal={
        item
          ? () => {
              // The store shows its own failure.
              reveal(item.id).catch(() => {})
            }
          : undefined
      }
    />
  )
}
