"use client"

import {
  ClipboardIcon,
  FolderOpenIcon,
  ImageIcon,
  SlidersHorizontalIcon,
  Trash2Icon,
  TypeIcon,
} from "lucide-react"
import {
  memo,
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react"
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
  /** Position in the grid (Live counts), for arrow-key moves. */
  index: number
  /** Accessible name, from the image's prompt. */
  label: string
  selected: boolean
  /** The grid's one tab stop; its action buttons are tabbable too. */
  tabbable: boolean
  canReusePrompt: boolean
  canReuseSettings: boolean
  onSelect: (id: string | null) => void
  onFocusCell: (id: string) => void
  onDelete: (id: string) => void
  onCopy: (id: string) => void | Promise<void>
  onReusePrompt: (item: GalleryItem) => void
  onReuseSettings: (item: GalleryItem) => void
  onImageToPrompt?: (item: GalleryItem) => void
}

/** Grid columns; arrow Up and Down move by this many cells. */
const COLUMNS = 2
/** Roving-focus id of the Live tile (gallery ids are UUIDs, never this). */
const LIVE_CELL = ":live"
/** Longest prompt read out as a tile's name. */
const LABEL_MAX = 80

/**
 * A ring outside the tile while its main button has keyboard focus. The tile
 * clips its image, but not its own box shadow, so the ring shows in full.
 */
const TILE_FOCUS_RING =
  "has-[[data-cell-index]:focus-visible]:ring-2 has-[[data-cell-index]:focus-visible]:ring-ring has-[[data-cell-index]:focus-visible]:ring-offset-2 has-[[data-cell-index]:focus-visible]:ring-offset-popover"

/** Actions show on hover, and while keyboard focus is on the tile or in them. */
const TILE_ACTIONS_VISIBLE =
  "opacity-0 transition-opacity group-hover:opacity-100 group-has-focus-visible:opacity-100"

/** Focus the main button of the tile at grid position `index`, if it is rendered. */
function focusCell(grid: HTMLElement | null, index: number) {
  grid?.querySelector<HTMLElement>(`[data-cell-index="${index}"]`)?.focus()
}

/** A tile's name: its prompt (cut at a word), else a plain fallback. */
function tileLabel(prompt: string | undefined): string {
  const text = prompt?.replace(/\s+/g, " ").trim()
  if (!text) return "Image with no prompt"
  if (text.length <= LABEL_MAX) return `Image: ${text}`
  const cut = text.slice(0, LABEL_MAX)
  const space = cut.lastIndexOf(" ")
  return `Image: ${(space > LABEL_MAX / 2 ? cut.slice(0, space) : cut).trimEnd()}…`
}

const GalleryTile = memo(function GalleryTile({
  item,
  index,
  label,
  selected,
  tabbable,
  canReusePrompt,
  canReuseSettings,
  onSelect,
  onFocusCell,
  onDelete,
  onCopy,
  onReusePrompt,
  onReuseSettings,
  onImageToPrompt,
}: GalleryTileProps) {
  const src = gallerySrc(item.thumbnailPath || item.path)
  // Only the roving tile's actions take Tab stops; the rest stay one click away.
  const actionTabIndex = tabbable ? undefined : -1

  return (
    <div
      className={cn(
        "group relative aspect-square overflow-hidden rounded-lg bg-muted/80",
        TILE_FOCUS_RING,
        !selected && "hover:brightness-110"
      )}
    >
      <button
        type="button"
        data-cell-index={index}
        tabIndex={tabbable ? 0 : -1}
        // Selecting again keeps it on stage; a second click used to empty the stage.
        onClick={() => onSelect(item.id)}
        onFocus={() => onFocusCell(item.id)}
        className="absolute inset-0 outline-none"
        aria-label={label}
        aria-current={selected ? "true" : undefined}
        aria-keyshortcuts="Delete"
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
      <div
        className={cn(
          "absolute start-1.5 bottom-1.5 z-20 flex gap-1",
          TILE_ACTIONS_VISIBLE
        )}
      >
        <WithTooltip label="Copy to clipboard">
          <Button
            type="button"
            size="icon-xs"
            variant="default"
            className="rounded-md shadow-md"
            tabIndex={actionTabIndex}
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
              tabIndex={actionTabIndex}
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
              tabIndex={actionTabIndex}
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
              tabIndex={actionTabIndex}
              onClick={() => onReuseSettings(item)}
              aria-label="Reuse all settings"
            >
              <SlidersHorizontalIcon />
            </Button>
          </WithTooltip>
        ) : null}
      </div>
      <WithTooltip label="Delete (Delete key)">
        <Button
          type="button"
          size="icon-xs"
          variant="destructive"
          className={cn(
            "absolute end-1.5 top-1.5 z-20 rounded-md shadow-md",
            TILE_ACTIONS_VISIBLE
          )}
          tabIndex={actionTabIndex}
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
  tabbable,
  onSelect,
  onFocusCell,
}: {
  previewSrc: string | null
  selected: boolean
  tabbable: boolean
  onSelect: () => void
  onFocusCell: (id: string) => void
}) {
  return (
    <div
      className={cn(
        "group relative aspect-square overflow-hidden rounded-lg bg-muted/80",
        TILE_FOCUS_RING,
        !selected && "hover:brightness-110"
      )}
    >
      <button
        type="button"
        data-cell-index={0}
        tabIndex={tabbable ? 0 : -1}
        onClick={onSelect}
        onFocus={() => onFocusCell(LIVE_CELL)}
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
 * The grid is one Tab stop (roving focus): arrows move through it, Delete deletes.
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
  const { attach, start, end, firstVisible, offsetTop, height, nearEnd } =
    useVirtualGrid({
      count: cellCount,
      columns: COLUMNS,
      gap: GRID_GAP_PX,
    })
  useLoadMoreAtEnd(nearEnd, hasMore, cellCount, onLoadMore)
  const gridRef = useRef<HTMLDivElement>(null)
  const hintId = useId()
  // The last tile that had focus: the grid's one tab stop while it is rendered.
  const [rovingId, setRovingId] = useState<string | null>(null)
  // The tile deleted from the keyboard: focus takes its place once it has left the list.
  const focusAfterDelete = useRef<{ id: string; at: number } | null>(null)

  const empty = items.length === 0 && !showLive
  // The stage shows Live while following it; otherwise the selected image, even
  // when following a generate that has finished (its image is now on stage).
  const liveOnStage = followLive && live === 1

  const cellId = (index: number) =>
    index < live ? LIVE_CELL : items[index - live]!.id
  const cellIndex = (id: string | null) => {
    if (id === null) return -1
    if (id === LIVE_CELL) return live - 1
    const at = items.findIndex((item) => item.id === id)
    return at < 0 ? -1 : at + live
  }
  const rendered = (index: number) => index >= start && index < end
  const rovingAt = cellIndex(rovingId)
  const stageAt = cellIndex(liveOnStage ? LIVE_CELL : selectedId)
  const tabStop = rendered(rovingAt)
    ? rovingAt
    : rendered(stageAt)
      ? stageAt
      : Math.min(Math.max(firstVisible, start), end - 1)

  useEffect(() => {
    const deleted = focusAfterDelete.current
    if (!deleted) return
    focusAfterDelete.current = null
    // Still listed (the delete didn't happen): leave focus where it is.
    if (items.some((item) => item.id === deleted.id)) return
    // The neighbour slid into the deleted tile's place (or it was the last one).
    const next = Math.min(deleted.at, cellCount - 1)
    if (next >= 0) focusCell(gridRef.current, next)
  }, [items, cellCount])

  // Arrows move focus and what the stage shows; Delete deletes (the store owns Undo).
  const onGridKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const raw = (e.target as HTMLElement).dataset.cellIndex
    if (raw === undefined || e.altKey || e.ctrlKey || e.metaKey) return
    const at = Number(raw)
    const delta =
      e.key === "ArrowRight"
        ? 1
        : e.key === "ArrowLeft"
          ? -1
          : e.key === "ArrowDown"
            ? COLUMNS
            : e.key === "ArrowUp"
              ? -COLUMNS
              : 0
    if (delta !== 0) {
      e.preventDefault()
      const next = at + delta
      if (next < 0 || next >= cellCount) return
      const id = cellId(next)
      if (id !== LIVE_CELL) onSelect(id)
      else if (!followLive) onSelectLive?.()
      // One row away at most, so it is rendered (overscan keeps rows around).
      focusCell(gridRef.current, next)
      return
    }
    if ((e.key === "Delete" || e.key === "Backspace") && at >= live) {
      e.preventDefault()
      const id = cellId(at)
      focusAfterDelete.current = { id, at }
      onDelete(id)
    }
  }

  const cells: ReactNode[] = []
  for (let i = start; i < end; i++) {
    if (i < live) {
      cells.push(
        <LiveGalleryTile
          key="live"
          previewSrc={livePreviewSrc}
          selected={followLive}
          tabbable={i === tabStop}
          onSelect={onSelectLive!}
          onFocusCell={setRovingId}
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
        index={i}
        label={tileLabel(recipe?.prompt)}
        selected={!liveOnStage && selectedId === item.id}
        tabbable={i === tabStop}
        canReusePrompt={Boolean(recipe?.prompt)}
        canReuseSettings={recipe != null}
        onSelect={onSelect}
        onFocusCell={setRovingId}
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
          // Room for the focus ring of the first and last rows.
          <div className="py-1">
            <p id={hintId} className="sr-only">
              Arrow keys move between images. Delete deletes one.
            </p>
            <div
              ref={attach}
              data-slot="gallery-grid"
              className="relative"
              style={{ height }}
            >
              <div
                ref={gridRef}
                role="group"
                aria-label={title}
                aria-describedby={hintId}
                className="grid grid-cols-2 gap-2"
                style={{ transform: `translateY(${offsetTop}px)` }}
                onKeyDown={onGridKeyDown}
              >
                {cells}
              </div>
            </div>
          </div>
        )}
      </SideRailBody>
    </SideRail>
  )
}
