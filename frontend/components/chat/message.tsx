"use client"

import { ImageOffIcon } from "lucide-react"
import {
  chatPictureElementId,
  isConversationPicture,
  splitReplyHandles,
  type HandlePicture,
} from "@/lib/chat/picture-handles"
import { isTurnActive } from "@/lib/chat/turn-state"
import {
  galleryImageSrc,
  gallerySrc,
  galleryThumbSrc,
  type ChatAssetView,
  type ChatMessage,
  type ChatMessageView,
} from "@/lib/host"
import { cn } from "@/lib/utils"
import { MessageFooter } from "./message-footer"
import { PictureActions } from "./picture-actions"
import { ResultCard } from "./result-card"
import { StatusLine } from "./status-line"

/** What a stopped turn's message says. */
export const STOPPED_LINE = "Stopped."
/** What an interrupted turn says when the host gave no reason. */
export const INTERRUPTED_FALLBACK = "This turn was interrupted."
/** What a failed turn says when the host gave no reason. */
export const FAILED_FALLBACK = "Something went wrong, so I stopped."

/** The full-size URL of a picture a message lists; null when nothing is left to show. */
function pictureSrc(asset: ChatAssetView): string | null {
  if (asset.deleted) return null
  if (asset.galleryItem) return galleryImageSrc(asset.galleryItem)
  return asset.path ? gallerySrc(asset.path) : null
}

/** A small URL of a picture, for a handle named in reply text; null when nothing is left. */
export function pictureThumbSrc(asset: ChatAssetView): string | null {
  if (asset.deleted) return null
  if (asset.galleryItem) return galleryThumbSrc(asset.galleryItem)
  return asset.path ? gallerySrc(asset.path) : null
}

/** The number in a handle (`img_2` → 2), for words a screen reader says. */
function handleNumber(handle: string): string {
  return handle.replace(/^img_/, "")
}

/**
 * One picture in the conversation. Under the Stage Center Rule a picture is the artwork,
 * so a reply's pictures fill the centre column; pictures the user sent show smaller, on
 * their side.
 */
function ChatPicture({
  message,
  asset,
  sent,
}: {
  message: ChatMessage
  asset: ChatAssetView
  sent: boolean
}) {
  const src = pictureSrc(asset)
  const id = chatPictureElementId(message.id, asset.idx)
  if (!src) {
    return (
      <div
        id={id}
        className="flex min-h-24 w-full max-w-sm items-center justify-center gap-2 rounded-lg border border-dashed border-border px-4 text-sm text-muted-foreground"
      >
        <ImageOffIcon aria-hidden className="size-4" />
        This picture was deleted.
      </div>
    )
  }
  return (
    // eslint-disable-next-line @next/next/no-img-element -- a local library picture
    <img
      id={id}
      src={src}
      alt={sent ? "Sent by you" : "Made in this chat"}
      className={cn(
        "scroll-mt-6 rounded-lg bg-muted object-contain",
        sent ? "max-h-64 max-w-[min(20rem,100%)]" : "max-h-[75vh] w-full"
      )}
    />
  )
}

/**
 * Reply text, small beside the pictures. A picture handle the model let slip (`img_2`)
 * shows as a thumbnail of that picture that jumps to it, never as the raw name.
 */
function ReplyText({
  text,
  handles,
}: {
  text: string
  handles: Map<string, HandlePicture>
}) {
  return (
    <p className="text-sm leading-relaxed break-words whitespace-pre-wrap text-foreground">
      {splitReplyHandles(text).map((segment, i) => {
        if (segment.kind === "text") return segment.text
        const picture = handles.get(segment.handle)
        const thumb = picture ? pictureThumbSrc(picture.asset) : null
        if (!picture || !thumb) {
          return (
            <span key={i} className="text-muted-foreground">
              a picture
            </span>
          )
        }
        const target = chatPictureElementId(
          picture.messageId,
          picture.asset.idx
        )
        return (
          <button
            key={i}
            type="button"
            aria-label={`Show picture ${handleNumber(segment.handle)}`}
            className="mx-0.5 inline-flex size-6 overflow-hidden rounded align-middle ring-1 ring-border outline-none hover:ring-ring focus-visible:ring-2 focus-visible:ring-ring"
            onClick={() =>
              document
                .getElementById(target)
                ?.scrollIntoView({ block: "center" })
            }
          >
            {/* eslint-disable-next-line @next/next/no-img-element -- a local library picture */}
            <img src={thumb} alt="" className="size-full object-cover" />
          </button>
        )
      })}
    </p>
  )
}

/** The plain line a turn that didn't finish ends with; null for one that did. */
export function endLine(message: ChatMessage): string | null {
  switch (message.status) {
    case "cancelled":
      return STOPPED_LINE
    case "interrupted":
      return message.error || INTERRUPTED_FALLBACK
    case "failed":
      return message.error || FAILED_FALLBACK
    case "pending":
    case "running":
    case "done":
      return null
  }
}

/** Props for {@link Message}. */
export type MessageProps = {
  /** The message, with its place among its versions and its pictures. */
  view: ChatMessageView
  /** The branch's picture handles, so a handle in reply text shows its picture. */
  handles: Map<string, HandlePicture>
}

/**
 * One message of the conversation. Yours: your words, with the pictures you sent. A
 * reply: its words, its pictures large, and while its turn runs the status line; a turn
 * that failed, stopped or was interrupted ends with its plain line. The footer and each
 * picture's actions are slots that result cards and branching fill.
 */
export function Message({ view, handles }: MessageProps) {
  const { message } = view
  const pictures = view.assets.filter(isConversationPicture)

  if (message.role === "user") {
    return (
      <article
        aria-label="Your message"
        className="group/message flex flex-col items-end gap-2"
      >
        {pictures.length > 0 ? (
          <div className="flex flex-wrap justify-end gap-2">
            {pictures.map((asset) => (
              <ChatPicture
                key={asset.idx}
                message={message}
                asset={asset}
                sent
              />
            ))}
          </div>
        ) : null}
        {message.content.trim() ? (
          <p className="max-w-[80%] rounded-2xl bg-accent px-3.5 py-2 text-sm leading-relaxed break-words whitespace-pre-wrap text-foreground">
            {message.content}
          </p>
        ) : null}
        <MessageFooter view={view} />
      </article>
    )
  }

  const running = isTurnActive(message.status)
  const ended = endLine(message)
  return (
    <article aria-label="Reply" className="group/message flex flex-col gap-3">
      {message.content.trim() ? (
        <ReplyText text={message.content} handles={handles} />
      ) : null}
      {pictures.map((asset) => (
        <figure key={asset.idx} className="flex flex-col gap-2">
          <ResultCard view={view} asset={asset}>
            <ChatPicture message={message} asset={asset} sent={false} />
          </ResultCard>
          <PictureActions message={message} asset={asset} />
        </figure>
      ))}
      {running ? <StatusLine messageId={message.id} /> : null}
      {ended ? (
        <p
          className={cn(
            "text-sm",
            message.status === "failed"
              ? "text-destructive"
              : "text-muted-foreground"
          )}
        >
          {ended}
        </p>
      ) : null}
      <MessageFooter view={view} />
    </article>
  )
}
