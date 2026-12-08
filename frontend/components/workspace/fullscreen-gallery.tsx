"use client"

import { Dialog as DialogPrimitive } from "@base-ui/react/dialog"
import { ImageIcon, XIcon } from "lucide-react"
import { useRef } from "react"
import { Button } from "@/components/ui/button"
import { Slider } from "@/components/ui/slider"
import { WithTooltip } from "@/components/ui/tooltip"
import { closeAfterHandOff } from "@/lib/gallery-hand-off"
import type { GalleryItem } from "@/lib/host"
import type { ImageInfo } from "@/lib/image-info"
import {
  FULLSCREEN_GALLERY_KEYS,
  GalleryBrowser,
  RevealInExplorerButton,
  galleryCount,
  galleryTile,
  type GalleryViewProps,
} from "./gallery-panel"
import { GalleryViewer, useGalleryViewer } from "./gallery-viewer"

/** Smallest tile edge the size slider allows, in px. */
export const FULLSCREEN_TILE_MIN = 96
/** Largest tile edge the size slider allows, in px. */
export const FULLSCREEN_TILE_MAX = 320
/** Tile edge the full-screen gallery starts with, in px. */
export const FULLSCREEN_TILE_DEFAULT = 176
/** How far one slider step (an arrow key) changes the tile edge, in px. */
const TILE_STEP = 8
/** Space between tiles, in px. */
const TILE_GAP = 12

type FullscreenGalleryProps = Omit<GalleryViewProps, "onOpenViewer"> & {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** Smallest tile edge in px: the grid fits as many columns as the window holds. */
  tileSize: number
  onTileSizeChange: (size: number) => void
  /**
   * What made a picture, for the viewer's info panel. Omit to leave the panel out
   * (Chat keeps to the picture; how it was made is Image mode's).
   */
  viewerInfo?: (item: GalleryItem) => ImageInfo | null
}

/**
 * The gallery over the whole studio (below the titlebar, inside the app window): the
 * rail's search, filters, Select mode and tile menu, with a tile size slider and a
 * responsive grid that pages back to the very first image. It takes the rail's store
 * bindings, so filters and the image on stage match. Actions that hand the image to
 * the studio (Vary, Edit, Inpaint, reuse…) close it; the rest keep it open.
 * A click on a picture (or Enter) selects it and opens it large in the image viewer on
 * top, which steps through this grid's pictures (Left and Right) and offers the tile's
 * actions. Esc closes the viewer and comes back to the grid on that picture's tile;
 * Esc again closes the gallery. Focus stays inside while it is open and goes back
 * where it was on close.
 */
export function FullscreenGallery({
  open,
  onOpenChange,
  tileSize,
  onTileSizeChange,
  total,
  viewerInfo,
  ...props
}: FullscreenGalleryProps) {
  const {
    title = "Gallery",
    items,
    hasMore = false,
    onLoadMore,
    onReveal,
    selectedId,
    onSelect,
  } = props
  const popupRef = useRef<HTMLDivElement>(null)
  const actions = closeAfterHandOff(props, () => onOpenChange(false))
  const viewer = useGalleryViewer({
    available: open,
    items,
    hasMore,
    onLoadMore,
    selectedId,
    onSelect,
  })
  const viewed = viewer.item

  return (
    <DialogPrimitive.Root open={open} onOpenChange={onOpenChange}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Popup
          ref={popupRef}
          data-slot="fullscreen-gallery"
          // Start on the grid (the image on stage), so arrows work at once.
          initialFocus={() =>
            popupRef.current?.querySelector<HTMLElement>(
              '[data-slot="gallery-grid"] [data-cell-index][tabindex="0"]'
            ) ?? true
          }
          className="fixed inset-x-0 top-(--titlebar-height) bottom-0 z-40 flex flex-col bg-popover text-popover-foreground transition-opacity duration-200 outline-none data-ending-style:opacity-0 data-starting-style:opacity-0 motion-reduce:transition-none"
        >
          <div className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 border-b border-border px-4 py-3 sm:px-6">
            <DialogPrimitive.Title className="min-w-0 flex-1 truncate text-sm font-medium tracking-tight text-foreground">
              {`${title} • ${galleryCount(total, hasMore, items.length)}`}
            </DialogPrimitive.Title>
            <DialogPrimitive.Description className="sr-only">
              Every image in this gallery. Click one or press Enter to open it
              large. Use the slider to make the tiles smaller or larger. Escape
              closes it.
            </DialogPrimitive.Description>
            <div className="flex items-center gap-2 text-muted-foreground">
              <ImageIcon aria-hidden className="size-3" />
              <Slider
                className="w-36 sm:w-48"
                min={FULLSCREEN_TILE_MIN}
                max={FULLSCREEN_TILE_MAX}
                step={TILE_STEP}
                value={tileSize}
                onValueChange={(value) =>
                  onTileSizeChange(Array.isArray(value) ? value[0]! : value)
                }
                aria-label="Tile size"
              />
              <ImageIcon aria-hidden className="size-5" />
            </div>
            <div className="flex items-center gap-1.5">
              <RevealInExplorerButton onReveal={onReveal} />
              <WithTooltip label="Close (Esc)">
                <DialogPrimitive.Close
                  render={
                    <Button
                      type="button"
                      size="icon-sm"
                      variant="ghost"
                      aria-label="Close full-screen gallery"
                      aria-keyshortcuts={`Escape ${FULLSCREEN_GALLERY_KEYS}`}
                    />
                  }
                >
                  <XIcon />
                </DialogPrimitive.Close>
              </WithTooltip>
            </div>
          </div>
          <GalleryBrowser
            {...actions}
            tileSize={tileSize}
            gap={TILE_GAP}
            toolbarLayout="inline"
            contentClassName="px-4 pb-6 sm:px-6"
            onOpen={viewer.show}
            revealId={viewer.open ? (viewed?.id ?? null) : null}
          />
          {viewed ? (
            <GalleryViewer
              item={viewed}
              open={viewer.open}
              onOpenChange={(next) => {
                if (!next) viewer.close()
              }}
              onPrevious={viewer.previous}
              onNext={viewer.next}
              actions={actions}
              info={viewerInfo?.(viewed) ?? null}
              // Back to the grid on the picture last shown (the grid keeps it in view).
              finalFocus={() =>
                galleryTile(popupRef.current, viewed.id) ?? true
              }
            />
          ) : null}
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}
