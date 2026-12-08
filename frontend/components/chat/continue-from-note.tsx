"use client"

import { CornerDownRightIcon, XIcon } from "lucide-react"
import { selectChatContinueFrom } from "@/components/studio/slices/chat"
import { useStudioStore } from "@/components/studio/store"
import { pictureThumbSrc } from "./message"

/**
 * The composer's note while a picture is picked with Continue from here: which picture the
 * next message branches from, and a button to follow the branch on screen instead. Nothing
 * shows when no picture is picked.
 */
export function ContinueFromNote() {
  const picked = useStudioStore(selectChatContinueFrom)
  const view = useStudioStore((s) => s.chatThreadView)
  const continueChatFrom = useStudioStore((s) => s.continueChatFrom)
  if (!picked) return null
  const asset = view?.messages
    .find((m) => m.message.id === picked.messageId)
    ?.assets.find((a) => a.idx === picked.idx)
  const src = asset ? pictureThumbSrc(asset) : null

  return (
    <div className="flex items-center gap-2 px-4 pt-3 text-xs text-muted-foreground">
      {src ? (
        // eslint-disable-next-line @next/next/no-img-element -- a local library picture
        <img
          src={src}
          alt=""
          className="size-8 shrink-0 rounded-md bg-muted object-cover"
        />
      ) : (
        <CornerDownRightIcon aria-hidden className="size-4 shrink-0" />
      )}
      <p className="min-w-0 flex-1">
        Your next message continues from this picture.
      </p>
      <button
        type="button"
        aria-label="Don't continue from this picture"
        className="inline-flex size-6 shrink-0 items-center justify-center rounded-md text-foreground outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
        onClick={() => continueChatFrom(null)}
      >
        <XIcon className="size-3.5" />
      </button>
    </div>
  )
}
