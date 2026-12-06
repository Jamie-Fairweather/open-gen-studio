"use client"

import {
  BrushIcon,
  PencilIcon,
  ShuffleIcon,
  SlidersHorizontalIcon,
} from "lucide-react"
import { useEffect, useRef, useState, type ReactNode } from "react"
import {
  computeActiveSelectedId,
  computeTabBlueprints,
} from "@/components/studio/slices/tab-compute"
import { useStudioStore } from "@/components/studio/store"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Toggle } from "@/components/ui/toggle"
import { paintChangeOverlay, traceSize } from "@/lib/chat/change-overlay"
import {
  changeMaskPath,
  keepUntouchedChip,
  keepUntouchedOf,
} from "@/lib/chat/result"
import {
  gallerySrc,
  type Blueprint,
  type ChatAssetView,
  type ChatMessageView,
  type GalleryItem,
} from "@/lib/host"
import { inpaintSupported } from "@/lib/inpaint"
import { editBlueprints } from "@/lib/vary"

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
      className="pointer-events-none absolute inset-0 size-full rounded-lg object-contain"
    />
  )
}

/** Props for {@link ResultCard}. */
export type ResultCardProps = {
  /** The reply that lists the picture, with the rest of its pictures (its change masks). */
  view: ChatMessageView
  /** The picture. */
  asset: ChatAssetView
  /** The picture itself, large, or the "This picture was deleted" placeholder. */
  children: ReactNode
}

/**
 * One picture of a reply as a result card: the picture large (or its placeholder), and
 * under an Edit's picture the "keep untouched areas" chip ("Kept untouched areas · 14%
 * changed", or why it skipped) with a **Show what changed** toggle that outlines what the
 * Edit changed.
 */
export function ResultCard({ view, asset, children }: ResultCardProps) {
  const [showChange, setShowChange] = useState(false)
  const [changeLost, setChangeLost] = useState(false)
  const record = asset.deleted ? null : keepUntouchedOf(asset.galleryItem)
  const chip = keepUntouchedChip(record)
  const maskPath = record?.applied ? changeMaskPath(view.assets, asset) : null
  const overlay = showChange && maskPath !== null && !changeLost

  return (
    <>
      <div className="relative">
        {children}
        {overlay ? (
          <ChangeOverlay path={maskPath} onLost={setChangeLost} />
        ) : null}
      </div>
      {chip ? (
        <div className="flex flex-wrap items-center gap-2">
          <Badge variant="outline" className="rounded-md">
            {chip}
          </Badge>
          {maskPath ? (
            <Toggle
              size="sm"
              variant="outline"
              className="text-xs"
              pressed={showChange}
              onPressedChange={(pressed) => {
                setShowChange(pressed)
                if (pressed) setChangeLost(false)
              }}
            >
              Show what changed
            </Toggle>
          ) : null}
          {showChange && changeLost ? (
            <span role="status" className="text-xs text-muted-foreground">
              {CHANGE_LOST}
            </span>
          ) : null}
        </div>
      ) : null}
    </>
  )
}

/** The Gallery picture an Image-mode hand-off works on; null for one there isn't. */
function handOffItem(asset: ChatAssetView): GalleryItem | null {
  const item = asset.deleted ? null : asset.galleryItem
  return item?.category === "image" ? item : null
}

/** The Blueprint a gallery picture's metadata says made it, if it says. */
function madeWith(item: GalleryItem): string | null {
  try {
    const id = (JSON.parse(item.metadataJson) as Record<string, unknown> | null)
      ?.blueprintId
    return typeof id === "string" && id ? id : null
  } catch {
    return null
  }
}

/** What the Image tab can do with a chat picture, for its hand-offs. */
export type ImageHandOffs = {
  /**
   * How Edit hands off: `{}` keeps the Image tab's Blueprint, which can edit;
   * `{ blueprintId }` picks that edit-capable Blueprint first (the one that made the
   * picture when it can edit). Null when no installed Blueprint can edit.
   */
  edit: { blueprintId?: string } | null
  /** The Image tab's Blueprint can inpaint. */
  canInpaint: boolean
}

/**
 * What the Image tab can do with `item` given the Blueprints and the user's pick, worked
 * out on the Image tab whichever page asks (Chat has its own tab).
 */
export function imageHandOffs(
  blueprints: Blueprint[],
  selectedId: string | null,
  item: GalleryItem
): ImageHandOffs {
  const tab = computeTabBlueprints(blueprints, "image")
  const activeId = computeActiveSelectedId(tab, selectedId)
  const active = tab.find((bp) => bp.id === activeId) ?? null
  const editable = editBlueprints(blueprints)
  const own = madeWith(item)
  const edit = editable.some((bp) => bp.id === activeId)
    ? {}
    : editable.some((bp) => bp.id === own)
      ? { blueprintId: own! }
      : editable[0]
        ? { blueprintId: editable[0].id }
        : null
  return { edit, canInpaint: inpaintSupported(active?.arch) }
}

/** Props for {@link ResultCardActions}. */
export type ResultCardActionsProps = {
  /** The picture. */
  asset: ChatAssetView
}

/**
 * A result card's hand-offs to Image mode, through the same store actions as the Gallery:
 * **Open in Image mode** reuses the picture's Blueprint and settings (Reuse all settings),
 * and **Edit**, **Vary** and **Inpaint** start from it there. Edit is left out when no
 * installed Blueprint can edit, Inpaint when the Image tab's Blueprint can't inpaint.
 * Nothing for a picture that isn't a Gallery picture, or was deleted.
 */
export function ResultCardActions({ asset }: ResultCardActionsProps) {
  const blueprints = useStudioStore((s) => s.blueprints)
  const selectedId = useStudioStore((s) => s.selectedId)
  const reuse = useStudioStore((s) => s.handleReuseGallerySettings)
  const edit = useStudioStore((s) => s.handleEditGalleryImage)
  const vary = useStudioStore((s) => s.handleVaryGalleryImage)
  const inpaint = useStudioStore((s) => s.handleInpaintGalleryImage)
  const item = handOffItem(asset)
  if (!item) return null
  const can = imageHandOffs(blueprints, selectedId, item)

  return (
    <div
      role="group"
      aria-label="Use in Image mode"
      className="flex flex-wrap items-center gap-1"
    >
      <Button variant="ghost" size="xs" onClick={() => reuse(item)}>
        <SlidersHorizontalIcon aria-hidden />
        Open in Image mode
      </Button>
      {can.edit ? (
        <Button
          variant="ghost"
          size="xs"
          onClick={() => edit(item, can.edit?.blueprintId)}
        >
          <PencilIcon aria-hidden />
          Edit
        </Button>
      ) : null}
      <Button variant="ghost" size="xs" onClick={() => vary(item)}>
        <ShuffleIcon aria-hidden />
        Vary
      </Button>
      {can.canInpaint ? (
        <Button variant="ghost" size="xs" onClick={() => inpaint(item)}>
          <BrushIcon aria-hidden />
          Inpaint
        </Button>
      ) : null}
    </div>
  )
}
