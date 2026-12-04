"use client"

import {
  ClipboardIcon,
  FolderOpenIcon,
  ImageIcon,
  SlidersHorizontalIcon,
  Trash2Icon,
  TypeIcon,
} from "lucide-react"
import { memo, useEffect, useState, type ReactNode } from "react"
import {
  SideRail,
  SideRailBody,
  SideRailHeader,
  SIDE_RAIL_WIDTH,
} from "@/components/shell"
import { Button } from "@/components/ui/button"
import { WithTooltip } from "@/components/ui/tooltip"
import { gallerySrc, parseGalleryRecipe, type GalleryItem } from "@/lib/host"
import { useVirtualGrid } from "@/hooks/use-virtual-grid"
import { cn } from "@/lib/utils"

type GalleryPanelProps = {
  open: boolean
  title?: string
  items: GalleryItem[]
  selectedId: string | null
  onSelect: (id: string | null) => void
  /** Hides the image at once; the store owns the Undo toast and the real delete. */
  onDelete: (id: string) => void
  onCopy: (id: string) => void | Promise<void>
  onReveal: () => void | Promise<void>
  onReusePrompt: (item: GalleryItem) => void
  onReuseSettings: (item: GalleryItem) => void
  /** Pass a stable function: a new one each render re-renders every tile. */
  onImageToPrompt?: (item: GalleryItem) => void
  /** More (older) rows exist on the host than `items` holds. */
  hasMore?: boolean
  /** Fetch the next page; resolve true when one loaded. Called as the end scrolls into view. */
  onLoadMore?: () => Promise<boolean> | void
  /** Show the Live ghost tile while a generate job can be followed. */
  showLive?: boolean
  livePreviewSrc?: string | null
  followLive?: boolean
  onSelectLive?: () => void
}

type GalleryTileProps = {
  item: GalleryItem
  selected: boolean
  canReusePrompt: boolean
  canReuseSettings: boolean
  onSelect: (id: string | null) => void
  onDelete: (id: string) => void
  onCopy: (id: string) => void | Promise<void>
  onReusePrompt: (item: GalleryItem) => void
  onReuseSettings: (item: GalleryItem) => void
  onImageToPrompt?: (item: GalleryItem) => void
}

const GalleryTile = memo(function GalleryTile({
  item,
  selected,
  canReusePrompt,
  canReuseSettings,
  onSelect,
  onDelete,
  onCopy,
  onReusePrompt,
  onReuseSettings,
  onImageToPrompt,
}: GalleryTileProps) {
  const src = gallerySrc(item.thumbnailPath || item.path)

  return (
    <div
      className={cn(
        "group relative aspect-square overflow-hidden rounded-lg bg-muted/80",
        !selected && "hover:brightness-110"
      )}
    >
      <button
        type="button"
        onClick={() => onSelect(selected ? null : item.id)}
        className="absolute inset-0 outline-none"
        aria-label={selected ? "Deselect image" : "Select image"}
        aria-pressed={selected}
      >
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img
          src={src}
          alt=""
          loading="lazy"
          decoding="async"
          draggable={false}
          className="size-full object-cover"
        />
      </button>
      {selected ? (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-0 z-10 rounded-lg border-2 border-primary shadow-[inset_0_0_0_1px_rgba(0,0,0,0.35)]"
        />
      ) : null}
      <div className="absolute start-1.5 bottom-1.5 z-20 flex gap-1 opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
        <WithTooltip label="Copy to clipboard">
          <Button
            type="button"
            size="icon-xs"
            variant="default"
            className="rounded-md shadow-md"
            onClick={() => void onCopy(item.id)}
            aria-label="Copy to clipboard"
          >
            <ClipboardIcon />
          </Button>
        </WithTooltip>
        {onImageToPrompt ? (
          <WithTooltip label="Image to Prompt">
            <Button
              type="button"
              size="icon-xs"
              variant="default"
              className="rounded-md shadow-md"
              onClick={() => onImageToPrompt(item)}
              aria-label="Image to Prompt"
            >
              <ImageIcon />
            </Button>
          </WithTooltip>
        ) : null}
        {canReusePrompt ? (
          <WithTooltip label="Reuse prompt">
            <Button
              type="button"
              size="icon-xs"
              variant="default"
              className="rounded-md shadow-md"
              onClick={() => onReusePrompt(item)}
              aria-label="Reuse prompt"
            >
              <TypeIcon />
            </Button>
          </WithTooltip>
        ) : null}
        {canReuseSettings ? (
          <WithTooltip label="Reuse all settings">
            <Button
              type="button"
              size="icon-xs"
              variant="default"
              className="rounded-md shadow-md"
              onClick={() => onReuseSettings(item)}
              aria-label="Reuse all settings"
            >
              <SlidersHorizontalIcon />
            </Button>
          </WithTooltip>
        ) : null}
      </div>
      <WithTooltip label="Delete">
        <Button
          type="button"
          size="icon-xs"
          variant="destructive"
          className="absolute end-1.5 top-1.5 z-20 rounded-md opacity-0 shadow-md transition-opacity group-hover:opacity-100 focus-visible:opacity-100"
          onClick={() => onDelete(item.id)}
          aria-label="Delete"
        >
          <Trash2Icon />
        </Button>
      </WithTooltip>
    </div>
  )
})

function RevealInExplorerButton({
  onReveal,
  className,
}: {
  onReveal: () => void | Promise<void>
  className?: string
}) {
  return (
    <WithTooltip label="Reveal in Explorer">
      <Button
        type="button"
        variant="outline"
        size="icon-sm"
        className={cn(
          "bg-popover shadow-md before:hidden dark:bg-popover",
          className
        )}
        onClick={() => void onReveal()}
        aria-label="Reveal in Explorer"
      >
        <FolderOpenIcon />
      </Button>
    </WithTooltip>
  )
}

const LiveGalleryTile = memo(function LiveGalleryTile({
  previewSrc,
  selected,
  onSelect,
}: {
  previewSrc: string | null
  selected: boolean
  onSelect: () => void
}) {
  return (
    <div
      className={cn(
        "group relative aspect-square overflow-hidden rounded-lg bg-muted/80",
        !selected && "hover:brightness-110"
      )}
    >
      <button
        type="button"
        onClick={onSelect}
        className="absolute inset-0 outline-none"
        aria-label={
          selected ? "Stop following live preview" : "Follow live preview"
        }
        aria-pressed={selected}
      >
        {previewSrc ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={previewSrc}
            alt=""
            decoding="async"
            draggable={false}
            className="size-full object-cover"
          />
        ) : (
          <span className="flex size-full items-center justify-center bg-primary/10">
            <ImageIcon className="size-6 text-primary/80" />
          </span>
        )}
      </button>
      <span
        aria-hidden
        className="pointer-events-none absolute start-1.5 top-1.5 z-20 rounded bg-primary px-1.5 py-0.5 font-mono text-[10px] font-semibold tracking-wider text-primary-foreground uppercase"
      >
        Live
      </span>
      {selected ? (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-0 z-10 rounded-lg border-2 border-primary shadow-[inset_0_0_0_1px_rgba(0,0,0,0.35)]"
        />
      ) : null}
    </div>
  )
})

/** Matches the grid's `gap-2`. */
const GRID_GAP_PX = 8

/**
 * Keep asking for older pages while the rendered rows reach the end of the list.
 * Re-checks after every page that loaded, since a page may add nothing to this tab.
 */
function useLoadMoreAtEnd(
  nearEnd: boolean,
  hasMore: boolean,
  cellCount: number,
  onLoadMore: (() => Promise<boolean> | void) | undefined
) {
  const [loadedPages, setLoadedPages] = useState(0)
  useEffect(() => {
    if (!nearEnd || !hasMore || !onLoadMore) return
    let current = true
    void Promise.resolve(onLoadMore()).then((loaded) => {
      if (current && loaded) setLoadedPages((n) => n + 1)
    })
    return () => {
      current = false
    }
  }, [nearEnd, hasMore, cellCount, onLoadMore, loadedPages])
}

/**
 * Right-rail gallery: select, reuse, copy, delete, and optional Live follow tile.
 * Only the rows near the viewport mount, and older pages load as the end comes into view.
 */
export function GalleryPanel({
  open,
  title = "Gallery",
  items,
  selectedId,
  onSelect,
  onDelete,
  onCopy,
  onReveal,
  onReusePrompt,
  onReuseSettings,
  onImageToPrompt,
  hasMore = false,
  onLoadMore,
  showLive = false,
  livePreviewSrc = null,
  followLive = false,
  onSelectLive,
}: GalleryPanelProps) {
  const live = showLive && onSelectLive ? 1 : 0
  const cellCount = items.length + live
  const { attach, start, end, offsetTop, height, nearEnd } = useVirtualGrid({
    count: cellCount,
    columns: 2,
    gap: GRID_GAP_PX,
  })
  useLoadMoreAtEnd(nearEnd, hasMore, cellCount, onLoadMore)

  const empty = items.length === 0 && !showLive

  const cells: ReactNode[] = []
  for (let i = start; i < end; i++) {
    if (i < live) {
      cells.push(
        <LiveGalleryTile
          key="live"
          previewSrc={livePreviewSrc}
          selected={followLive}
          onSelect={onSelectLive!}
        />
      )
      continue
    }
    const item = items[i - live]!
    const recipe = parseGalleryRecipe(item)
    cells.push(
      <GalleryTile
        key={item.id}
        item={item}
        selected={!followLive && selectedId === item.id}
        canReusePrompt={Boolean(recipe?.prompt)}
        canReuseSettings={recipe != null}
        onSelect={onSelect}
        onDelete={onDelete}
        onCopy={onCopy}
        onReusePrompt={onReusePrompt}
        onReuseSettings={onReuseSettings}
        onImageToPrompt={onImageToPrompt}
      />
    )
  }

  return (
    <SideRail open={open} side="right" width={SIDE_RAIL_WIDTH}>
      <SideRailHeader
        title={title}
        count={hasMore ? `${items.length}+` : items.length}
        action={<RevealInExplorerButton onReveal={onReveal} />}
      />
      <SideRailBody>
        {empty ? (
          <p className="px-1 py-16 text-center text-sm text-muted-foreground">
            Generate something to fill this shelf.
          </p>
        ) : (
          <div
            ref={attach}
            data-slot="gallery-grid"
            className="relative"
            style={{ height }}
          >
            <div
              className="grid grid-cols-2 gap-2"
              style={{ transform: `translateY(${offsetTop}px)` }}
            >
              {cells}
            </div>
          </div>
        )}
      </SideRailBody>
    </SideRail>
  )
}
