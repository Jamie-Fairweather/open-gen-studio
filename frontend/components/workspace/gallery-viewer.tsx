"use client"

import { useEffect, useState, type ComponentProps } from "react"
import {
  galleryImageSrc,
  parseGalleryRecipe,
  type GalleryItem,
} from "@/lib/host"
import type { ImageInfo } from "@/lib/image-info"
import type { GalleryMenuActions } from "./gallery-item-menu"
import { ImageLightbox } from "./image-lightbox"

/** The picture a gallery's viewer is on, where it last was in the list, and whether it shows. */
type Viewing = { id: string; at: number; open: boolean }

type GalleryViewerStateOptions = {
  /** The gallery itself is open; closing it closes the viewer too. */
  available: boolean
  /** The gallery's list, in the grid's order and under its filter. */
  items: GalleryItem[]
  /** More (older) rows exist on the host than `items` holds. */
  hasMore: boolean
  /** Fetch the next page; resolve true when one loaded. */
  onLoadMore?: () => Promise<boolean> | void
  /** The image selected in the studio. */
  selectedId: string | null
  /** Select an image in the studio (the image on stage in Image mode). */
  onSelect: (id: string | null) => void
}

/** What `useGalleryViewer` returns. */
export type GalleryViewerState = {
  /**
   * The picture the viewer is on. It stays after the viewer closes (for its closing
   * fade and for where focus goes); null when there is none.
   */
  item: GalleryItem | null
  /** The viewer is showing. */
  open: boolean
  /** Show image `id` in the viewer, opening it if it is closed. */
  show: (id: string) => void
  /** Close the viewer (the gallery stays). */
  close: () => void
  /** Show the picture before this one; missing at the start of the list. */
  previous?: () => void
  /**
   * Show the picture after this one, loading the next page first when this is the last
   * one loaded; missing at the very end.
   */
  next?: () => void
}

/**
 * State of a viewer over a gallery's grid: which picture it shows and stepping through
 * the gallery's own list (its order and filter), paging older rows in at the end. When
 * the picture leaves the list (deleted), the viewer moves to the one that took its
 * place, else the one before, and closes when none is left. While it is open, the
 * picture it shows is the selected one, so in Image mode it is on stage when the
 * gallery closes.
 */
export function useGalleryViewer({
  available,
  items,
  hasMore,
  onLoadMore,
  selectedId,
  onSelect,
}: GalleryViewerStateOptions): GalleryViewerState {
  const [viewing, setViewing] = useState<Viewing | null>(null)
  // Waiting for the next page to step past this picture (the last one loaded).
  const [waitingAfter, setWaitingAfter] = useState<string | null>(null)
  // Pages loaded while waiting: a page may add nothing to this list, so ask again.
  const [pagesLoaded, setPagesLoaded] = useState(0)

  const at = viewing ? items.findIndex((item) => item.id === viewing.id) : -1
  if (viewing?.open && !available) {
    setViewing({ ...viewing, open: false })
  } else if (viewing?.open && at < 0) {
    const nextAt = Math.min(viewing.at, items.length - 1)
    const next = items[nextAt]
    setViewing(
      next
        ? { id: next.id, at: nextAt, open: true }
        : { ...viewing, open: false }
    )
  } else if (viewing && at >= 0 && at !== viewing.at) {
    setViewing({ ...viewing, at })
  } else if (waitingAfter !== null) {
    const after = items[at + 1]
    const stillWanted = viewing?.open && at >= 0 && viewing.id === waitingAfter
    if (stillWanted && after) {
      setViewing({ id: after.id, at: at + 1, open: true })
      setWaitingAfter(null)
    } else if (!stillWanted || !hasMore) {
      setWaitingAfter(null)
    }
  }

  useEffect(() => {
    if (waitingAfter === null || !onLoadMore) return
    let current = true
    Promise.resolve(onLoadMore()).then(
      (loaded) => {
        if (!current) return
        if (loaded) setPagesLoaded((n) => n + 1)
        else setWaitingAfter(null)
      },
      // The store shows a failed page itself and keeps the cursor for a retry.
      () => {
        if (current) setWaitingAfter(null)
      }
    )
    return () => {
      current = false
    }
  }, [waitingAfter, onLoadMore, pagesLoaded])

  const shownId = viewing?.open ? viewing.id : null
  useEffect(() => {
    if (shownId !== null && shownId !== selectedId) onSelect(shownId)
  }, [shownId, selectedId, onSelect])

  const show = (id: string) => {
    const to = items.findIndex((item) => item.id === id)
    if (to < 0) return
    setViewing({ id, at: to, open: true })
    setWaitingAfter(null)
  }
  const open = Boolean(viewing?.open)
  const before = open ? items[at - 1] : undefined
  const after = open ? items[at + 1] : undefined

  return {
    item: at >= 0 ? items[at]! : null,
    open,
    show,
    close: () => {
      setViewing((v) => (v ? { ...v, open: false } : v))
      setWaitingAfter(null)
    },
    previous: before ? () => show(before.id) : undefined,
    next: after
      ? () => show(after.id)
      : open && hasMore && onLoadMore && viewing
        ? () => setWaitingAfter(viewing.id)
        : undefined,
  }
}

type GalleryViewerProps = {
  /** The picture shown. */
  item: GalleryItem
  open: boolean
  onOpenChange: (open: boolean) => void
  /** Show the picture before; omit at the start of the list. */
  onPrevious?: () => void
  /** Show the picture after; omit at the end. */
  onNext?: () => void
  /** The gallery's own image actions: the tile menu's, so both offer the same. */
  actions: GalleryMenuActions
  /** What made the picture, for the info panel; omit to leave the panel out. */
  info?: ImageInfo | null
  /** Where focus goes when the viewer closes. */
  finalFocus?: ComponentProps<typeof ImageLightbox>["finalFocus"]
}

/**
 * A gallery picture shown large: the studio's image viewer with the gallery tile's own
 * actions for it (the Create and Prompt hand-offs the gallery offers, copy, save as,
 * Show in Explorer and Delete, whose Undo toast the store owns).
 */
export function GalleryViewer({
  item,
  open,
  onOpenChange,
  onPrevious,
  onNext,
  actions,
  info = null,
  finalFocus,
}: GalleryViewerProps) {
  const recipe = parseGalleryRecipe(item)
  const {
    onVary,
    onEdit,
    onInpaint,
    onUpscale,
    onRemoveBackground,
    onUseAsControl,
    onImageToPrompt,
    onSaveAs,
  } = actions

  return (
    <ImageLightbox
      open={open}
      onOpenChange={onOpenChange}
      src={galleryImageSrc(item)}
      alt={recipe?.prompt?.trim() || "Gallery image"}
      viewKey={item.id}
      finalFocus={finalFocus}
      onPrevious={onPrevious}
      onNext={onNext}
      onDelete={() => actions.onDelete(item.id)}
      info={info}
      onVary={onVary ? () => onVary(item) : undefined}
      onEdit={onEdit ? (blueprintId) => onEdit(item, blueprintId) : undefined}
      onInstallEditBlueprint={actions.onInstallEditBlueprint}
      onInpaint={onInpaint ? () => onInpaint(item) : undefined}
      onUpscale={onUpscale ? () => onUpscale(item) : undefined}
      onRemoveBackground={
        onRemoveBackground ? () => onRemoveBackground(item) : undefined
      }
      onUseAsControl={onUseAsControl ? () => onUseAsControl(item) : undefined}
      imageActions={actions.imageActions}
      onReusePrompt={
        recipe?.prompt ? () => actions.onReusePrompt(item) : undefined
      }
      onReuseSettings={recipe ? () => actions.onReuseSettings(item) : undefined}
      onImageToPrompt={
        onImageToPrompt ? () => onImageToPrompt(item) : undefined
      }
      onCopy={() => {
        // The store shows its own failure.
        Promise.resolve(actions.onCopy(item.id)).catch(() => {})
      }}
      onSaveAs={
        onSaveAs
          ? () => {
              // The store shows its own failure.
              Promise.resolve(onSaveAs(item.id)).catch(() => {})
            }
          : undefined
      }
      onReveal={() => {
        // The store shows its own failure.
        Promise.resolve(actions.onReveal(item.id)).catch(() => {})
      }}
    />
  )
}
