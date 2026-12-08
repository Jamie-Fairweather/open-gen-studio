"use client"

import {
  chatPictureElementId,
  isConversationPicture,
  splitReplyHandles,
  type HandlePicture,
} from "@/lib/chat/picture-handles"
import { isTurnActive } from "@/lib/chat/turn-state"
import {
  gallerySrc,
  galleryThumbSrc,
  type ChatAssetView,
  type ChatMessage,
  type ChatMessageView,
} from "@/lib/host"
import { cn } from "@/lib/utils"
import { ChatPicture, REPLY_PICTURES } from "./chat-picture"
import { InstallUpscaler } from "./install-upscaler"
import { LicenseQuestion } from "./license-question"
import { MessageActions } from "./message-actions"
import { ResultCard } from "./result-card"
import { StatusLine } from "./status-line"

/** What a stopped turn's message says. */
export const STOPPED_LINE = "Stopped."
/** What an interrupted turn says when the host gave no reason. */
export const INTERRUPTED_FALLBACK = "This turn was interrupted."
/** What a failed turn says when the host gave no reason. */
export const FAILED_FALLBACK = "Something went wrong, so I stopped."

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

/** The picture a handle in reply text shows as, with its thumbnail; null for "a picture". */
function handleThumb(
  handle: string,
  handles: Map<string, HandlePicture>
): { picture: HandlePicture; thumb: string } | null {
  const picture = handles.get(handle)
  const thumb = picture ? pictureThumbSrc(picture.asset) : null
  return picture && thumb ? { picture, thumb } : null
}

/**
 * The plain text the Copy button puts on the clipboard: the reply's words, with each
 * picture handle (`img_2`) said the way the screen shows it ("picture 2", or "a picture"
 * when nothing is left to show), never as the raw name.
 */
export function replyCopyText(
  text: string,
  handles: Map<string, HandlePicture>
): string {
  return splitReplyHandles(text)
    .map((segment) => {
      if (segment.kind === "text") return segment.text
      return handleThumb(segment.handle, handles)
        ? `picture ${handleNumber(segment.handle)}`
        : "a picture"
    })
    .join("")
    .trim()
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
    <p className="text-sm leading-relaxed break-words whitespace-pre-wrap text-foreground select-text">
      {splitReplyHandles(text).map((segment, i) => {
        if (segment.kind === "text") return segment.text
        const shown = handleThumb(segment.handle, handles)
        if (!shown) {
          return (
            <span key={i} className="text-muted-foreground">
              a picture
            </span>
          )
        }
        const { picture, thumb } = shown
        const target = chatPictureElementId(
          picture.messageId,
          picture.asset.idx
        )
        return (
          <button
            key={i}
            type="button"
            aria-label={`Show picture ${handleNumber(segment.handle)}`}
            className="mx-0.5 inline-flex size-6 overflow-hidden rounded align-middle ring-1 ring-border outline-none select-none hover:ring-ring focus-visible:ring-2 focus-visible:ring-ring"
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
 * One message of the conversation, read like a chat. Yours: a bubble on the right with
 * your words, and the pictures you sent above it. A reply, on the left: its words, then
 * its pictures at a modest size (side by side when there are several), each with its
 * Edit pill and its row of icon buttons; the license question when an Edit waits for a
 * yes; and while its turn runs, one quiet status line. A turn that failed, stopped or was
 * interrupted ends with its plain line. The words of both can be selected and copied (the
 * rest of the app can't), and a finished reply with words has a Copy button for all of
 * them. How the agent worked (its steps, prompts and reasoning) never shows here: that
 * is what Image mode is for.
 */
export function Message({ view, handles }: MessageProps) {
  const { message } = view
  const pictures = view.assets.filter(isConversationPicture)

  if (message.role === "user") {
    return (
      <article
        aria-label="Your message"
        className="group/message flex flex-col items-end gap-1.5"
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
          <p className="max-w-[80%] rounded-2xl bg-accent px-3.5 py-2 text-sm leading-relaxed break-words whitespace-pre-wrap text-foreground select-text">
            {message.content}
          </p>
        ) : null}
        <MessageActions view={view} />
      </article>
    )
  }

  const running = isTurnActive(message.status)
  const ended = endLine(message)
  return (
    <article
      aria-label="Reply"
      className="group/message flex flex-col items-start gap-2"
    >
      {message.content.trim() ? (
        <ReplyText text={message.content} handles={handles} />
      ) : null}
      {pictures.length > 0 ? (
        <div
          data-slot="reply-pictures"
          className={cn(
            "w-full",
            REPLY_PICTURES,
            pictures.length > 1 ? "grid grid-cols-2 gap-2" : "flex flex-col"
          )}
        >
          {pictures.map((asset, i) => (
            <ResultCard
              key={asset.idx}
              view={view}
              asset={asset}
              // Retry redoes the whole reply, so it sits once, under its last picture.
              retry={!running && i === pictures.length - 1}
            />
          ))}
        </div>
      ) : null}
      <LicenseQuestion message={message} />
      <InstallUpscaler message={message} />
      {running ? <StatusLine messageId={message.id} /> : null}
      {ended ? (
        <p
          className={cn(
            "text-sm select-text",
            message.status === "failed"
              ? "text-destructive"
              : "text-muted-foreground"
          )}
        >
          {ended}
        </p>
      ) : null}
      <MessageActions
        view={view}
        copyText={
          !running && message.content.trim()
            ? replyCopyText(message.content, handles)
            : null
        }
      />
    </article>
  )
}
