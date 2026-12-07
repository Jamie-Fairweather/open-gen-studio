"use client"

import { PencilIcon } from "lucide-react"
import { useEffect, useRef, useState } from "react"
import { useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import { paintChangeOverlay, traceSize } from "@/lib/chat/change-overlay"
import { changeMaskPath, keepUntouchedOf } from "@/lib/chat/result"
import {
  gallerySrc,
  type ChatAssetView,
  type ChatMessage,
  type ChatMessageView,
} from "@/lib/host"
import { ChatPicture } from "./chat-picture"
import { PictureActions } from "./picture-actions"

/** What "Show what changed" says when the saved change mask can't be drawn. */
export const CHANGE_LOST = "Couldn't show what changed."

/**
 * "Show what changed": the change mask "keep untouched areas" saved, drawn over the
 * picture as a lime outline with a faint fill. It is traced from the mask file on a canvas
 * stretched over the picture the same way (`object-contain`), so no new picture is made.
 */
function ChangeOverlay({
  path,
  onLost,
}: {
  path: string
  /** Called with true when the mask can't be read or drawn. */
  onLost: (lost: boolean) => void
}) {
  const ref = useRef<HTMLCanvasElement>(null)

  useEffect(() => {
    const canvas = ref.current
    if (!canvas) return
    let cancelled = false
    const img = new Image()
    // The asset protocol allows the app's origin, so the canvas stays readable.
    img.crossOrigin = "anonymous"
    img.onload = () => {
      if (cancelled) return
      const { width, height } = traceSize(img.naturalWidth, img.naturalHeight)
      canvas.width = width
      canvas.height = height
      const ctx = canvas.getContext("2d")
      try {
        if (!ctx) throw new Error("no canvas")
        ctx.drawImage(img, 0, 0, width, height)
        const data = ctx.getImageData(0, 0, width, height)
        paintChangeOverlay(data.data, width, height)
        ctx.putImageData(data, 0, 0)
      } catch {
        ctx?.clearRect(0, 0, width, height)
        onLost(true)
      }
    }
    img.onerror = () => {
      if (!cancelled) onLost(true)
    }
    img.src = gallerySrc(path)
    return () => {
      cancelled = true
    }
  }, [path, onLost])

  return (
    <canvas
      ref={ref}
      aria-hidden
      data-testid="change-overlay"
      className="pointer-events-none absolute inset-0 size-full rounded-xl object-contain"
    />
  )
}

/**
 * The Edit pill on a picture's bottom-left corner, shown while the pointer is over the
 * picture or the keyboard is on it or on the pill: the next message continues from this
 * picture, and the composer gets "Edit this picture: " for the user to say what to change.
 */
function EditPill({
  message,
  asset,
}: {
  message: ChatMessage
  asset: ChatAssetView
}) {
  const editChatPicture = useStudioStore((s) => s.editChatPicture)
  return (
    <Button
      type="button"
      size="xs"
      variant="secondary"
      className="absolute bottom-2 left-2 rounded-full opacity-0 shadow-md transition-opacity group-focus-within/picture:opacity-100 group-hover/picture:opacity-100 focus-visible:opacity-100 motion-reduce:transition-none"
      onClick={() => editChatPicture({ messageId: message.id, idx: asset.idx })}
    >
      <PencilIcon aria-hidden />
      Edit
    </Button>
  )
}

/** Props for {@link ResultCard}. */
export type ResultCardProps = {
  /** The reply that lists the picture, with the rest of its pictures (its change masks). */
  view: ChatMessageView
  /** The picture. */
  asset: ChatAssetView
  /** Offer Retry for the reply under this picture (its last one). */
  retry: boolean
}

/**
 * One picture of a reply: the picture at its modest size with the Edit pill over it, and
 * under it one row of small icon buttons (see {@link PictureActions}). On an Edit that
 * kept the untouched areas, the row's ⋯ menu can outline what the Edit changed.
 */
export function ResultCard({ view, asset, retry }: ResultCardProps) {
  const [showChange, setShowChange] = useState(false)
  const [changeLost, setChangeLost] = useState(false)
  const record = asset.deleted ? null : keepUntouchedOf(asset.galleryItem)
  const maskPath = record?.applied ? changeMaskPath(view.assets, asset) : null
  const overlay = showChange && maskPath !== null && !changeLost

  return (
    <figure className="flex min-w-0 flex-col items-start gap-1">
      <ChatPicture message={view.message} asset={asset} sent={false}>
        {overlay ? (
          <ChangeOverlay path={maskPath} onLost={setChangeLost} />
        ) : null}
        <EditPill message={view.message} asset={asset} />
      </ChatPicture>
      <PictureActions
        message={view.message}
        asset={asset}
        retry={retry}
        change={
          maskPath
            ? {
                shown: showChange,
                onShownChange: (shown) => {
                  setShowChange(shown)
                  if (shown) setChangeLost(false)
                },
              }
            : null
        }
      />
      {showChange && changeLost ? (
        <span role="status" className="text-xs text-muted-foreground">
          {CHANGE_LOST}
        </span>
      ) : null}
    </figure>
  )
}
