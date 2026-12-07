"use client"

import { ImageOffIcon } from "lucide-react"
import type { ReactNode } from "react"
import { useStudioStore } from "@/components/studio/store"
import { chatPictureElementId } from "@/lib/chat/picture-handles"
import {
  galleryImageSrc,
  gallerySrc,
  type ChatAssetView,
  type ChatMessage,
} from "@/lib/host"
import { cn } from "@/lib/utils"

/**
 * How big a reply's picture shows: at most 45% of the window's height and the width of
 * its column (which {@link REPLY_PICTURES} keeps to 480 px), its shape kept and never
 * cropped. Small enough that a message, the reply's picture and the composer fit on one
 * screen.
 */
export const REPLY_PICTURE = "max-h-[45vh] max-w-full"

/**
 * The column a reply's pictures sit in: at most 480 px wide, so a picture never spans the
 * whole conversation. Two or more pictures share it side by side, two to a row.
 */
export const REPLY_PICTURES = "max-w-120"

/** How big the live preview shows while a picture is made: the size the picture will have. */
export const LIVE_PREVIEW = "max-h-[45vh] max-w-[min(30rem,100%)]"

/** How big a picture the user sent shows, on their side of the conversation. */
export const SENT_PICTURE = "max-h-48 max-w-[min(16rem,100%)]"

/** The full-size URL of a picture a message lists; null when nothing is left to show. */
export function pictureSrc(asset: ChatAssetView): string | null {
  if (asset.deleted) return null
  if (asset.galleryItem) return galleryImageSrc(asset.galleryItem)
  return asset.path ? gallerySrc(asset.path) : null
}

/** Props for {@link ChatPicture}. */
export type ChatPictureProps = {
  /** The message that lists the picture. */
  message: ChatMessage
  /** The picture. */
  asset: ChatAssetView
  /** The user sent it (smaller, on their side); else a turn made it. */
  sent: boolean
  /** What sits over the picture (the Edit pill, the change outline); not for a deleted one. */
  children?: ReactNode
}

/**
 * One picture in the conversation, at its modest size with rounded corners. Clicking it
 * (or Enter on it) shows it large in the viewer. A deleted picture shows a placeholder.
 */
export function ChatPicture({
  message,
  asset,
  sent,
  children,
}: ChatPictureProps) {
  const viewChatPicture = useStudioStore((s) => s.viewChatPicture)
  const src = pictureSrc(asset)
  const id = chatPictureElementId(message.id, asset.idx)
  if (!src) {
    return (
      <div
        id={id}
        className="flex min-h-24 w-full max-w-sm items-center justify-center gap-2 rounded-xl border border-dashed border-border px-4 text-sm text-muted-foreground"
      >
        <ImageOffIcon aria-hidden className="size-4" />
        This picture was deleted.
      </div>
    )
  }
  return (
    <div
      id={id}
      data-slot="chat-picture"
      className="group/picture relative w-fit max-w-full scroll-mt-6"
    >
      {/* eslint-disable-next-line @next/next/no-img-element -- a local library picture */}
      <img
        src={src}
        alt={sent ? "Sent by you" : "Made in this chat"}
        className={cn(
          "block h-auto w-auto rounded-xl bg-muted object-contain",
          sent ? SENT_PICTURE : REPLY_PICTURE
        )}
      />
      {/* The picture's own button, over it, so the picture stays an image to screen readers. */}
      <button
        type="button"
        aria-label="Show this picture large"
        className="absolute inset-0 cursor-zoom-in rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
        onClick={() =>
          viewChatPicture({ messageId: message.id, idx: asset.idx })
        }
      />
      {children}
    </div>
  )
}
