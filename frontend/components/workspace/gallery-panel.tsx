"use client"

import {
  CheckIcon,
  ClipboardIcon,
  DownloadIcon,
  FolderDownIcon,
  FolderOpenIcon,
  ImageIcon,
  ListChecksIcon,
  ScalingIcon,
  ScissorsIcon,
  ScanIcon,
  ShuffleIcon,
  SlidersHorizontalIcon,
  StarIcon,
  Trash2Icon,
  TypeIcon,
  XIcon,
} from "lucide-react"
import {
  memo,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react"
import {
  SideRail,
  SideRailBody,
  SideRailHeader,
  SIDE_RAIL_WIDTH,
} from "@/components/shell"
import { Button } from "@/components/ui/button"
import { Toggle } from "@/components/ui/toggle"
import { WithTooltip } from "@/components/ui/tooltip"
import {
  NO_GALLERY_FILTER,
  isGalleryFiltered,
  type GalleryView,
} from "@/lib/gallery-filter"
import {
  galleryThumbSrc,
  parseGalleryRecipe,
  type GalleryBlueprint,
  type GalleryItem,
  type MediaCategory,
} from "@/lib/host"
import { useVirtualGrid } from "@/hooks/use-virtual-grid"
import { cn } from "@/lib/utils"
import { GalleryToolbar } from "./gallery-toolbar"

/** How a tile click acts: show it on stage, add or drop it from the picks, or pick a run. */
type TileClick = "select" | "toggle" | "range"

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
  /** Upscale or refine an image without generating it again. Pass a stable function. */
  onUpscale?: (item: GalleryItem) => void
  /**
   * Save a copy with only the subject kept (a see-through background). Pass a
   * stable function.
   */
  onRemoveBackground?: (item: GalleryItem) => void
  /** Start the next Generate from an image (Vary). Pass a stable function. */
  onVary?: (item: GalleryItem) => void
  /** Steer the next Generate with an image (ControlNet). Pass a stable function. */
  onUseAsControl?: (item: GalleryItem) => void
  /** More (older) rows exist on the host than `items` holds. */
  hasMore?: boolean
  /**
   * Every image the rail can page to, loaded or not, for the header count. Without
   * it the count is the loaded rows, with a "+" while more remain.
   */
  total?: number
  /** Fetch the next page; resolve true when one loaded. Called as the end scrolls into view. */
  onLoadMore?: () => Promise<boolean> | void
  /** Show the Live ghost tile while a generate job can be followed. */
  showLive?: boolean
  livePreviewSrc?: string | null
  followLive?: boolean
  onSelectLive?: () => void
  /** What the list is narrowed to. The search and filter bar shows with `onFilterChange`. */
  filter?: GalleryView
  onFilterChange?: (filter: GalleryView) => void
  /** Blueprints the gallery holds images from, for the Blueprint filter. */
  loadBlueprints?: () => Promise<GalleryBlueprint[]>
  /** The tab's category: the Blueprint filter offers only its own. */
  category?: MediaCategory
  /** Star or unstar images. Pass a stable function (a store action). */
  onFavorite?: (ids: string[], favorite: boolean) => void | Promise<void>
  /** Delete the picked images together; the store owns the Undo toast. */
  onDeleteMany?: (ids: string[]) => void
  /** Copy the picked images to a folder the user chooses. */
  onExport?: (ids: string[]) => void | Promise<void>
  /** Save one image under a name and folder the user chooses. Pass a stable function. */
  onSaveAs?: (id: string) => void | Promise<void>
  /**
   * Drag images out of the app as files. Called from the tile's `dragstart` (the webview's
   * own drag is cancelled) with the picked images when the dragged tile is one of them,
   * else just that image. Pass a stable function.
   */
  onDragOut?: (ids: string[]) => void | Promise<void>
}

type GalleryTileProps = {
  item: GalleryItem
  /** Position in the grid (Live counts), for arrow-key moves. */
  index: number
  /** Accessible name, from the image's prompt. */
  label: string
  selected: boolean
  /** In the multi-select picks. */
  picked: boolean
  /** The rail offers multi-select (it has bulk actions): show the pick box. */
  pickable: boolean
  /** Multi-select is on: clicks pick instead of showing on stage. */
  picking: boolean
  /** The grid's one tab stop; its action buttons are tabbable too. */
  tabbable: boolean
  canReusePrompt: boolean
  canReuseSettings: boolean
  onClick: (id: string, how: TileClick) => void
  onFocusCell: (id: string) => void
  onFavorite?: (ids: string[], favorite: boolean) => void | Promise<void>
  onDelete: (id: string) => void
  onCopy: (id: string) => void | Promise<void>
  onReusePrompt: (item: GalleryItem) => void
  onReuseSettings: (item: GalleryItem) => void
  onImageToPrompt?: (item: GalleryItem) => void
  onUpscale?: (item: GalleryItem) => void
  onRemoveBackground?: (item: GalleryItem) => void
  onVary?: (item: GalleryItem) => void
  onUseAsControl?: (item: GalleryItem) => void
  onSaveAs?: (id: string) => void | Promise<void>
  /** Start dragging this tile (and the picks with it) out of the app. */
  onDragOut?: (id: string) => void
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

/**
 * Look of the small buttons over a tile: an opaque popover chip, not lime. DESIGN.md keeps
 * lime for primary actions and selection, and a hovered tile shows up to eight of these.
 */
const TILE_ACTION =
  "rounded-md bg-popover shadow-md before:hidden dark:bg-popover dark:hover:bg-muted"

/** Actions show on hover, and while keyboard focus is on the tile or in them. */
const TILE_ACTIONS_VISIBLE =
  "opacity-0 transition-opacity group-hover:opacity-100 group-has-focus-visible:opacity-100"

/** How a click with these keys acts on a tile: Shift picks a run, Ctrl/Cmd one more. */
function clickKind(e: MouseEvent): TileClick {
  if (e.shiftKey) return "range"
  if (e.ctrlKey || e.metaKey) return "toggle"
  return "select"
}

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
  picked,
  pickable,
  picking,
  tabbable,
  canReusePrompt,
  canReuseSettings,
  onClick,
  onFocusCell,
  onFavorite,
  onDelete,
  onCopy,
  onReusePrompt,
  onReuseSettings,
  onImageToPrompt,
  onUpscale,
  onRemoveBackground,
  onVary,
  onUseAsControl,
  onSaveAs,
  onDragOut,
}: GalleryTileProps) {
  const src = galleryThumbSrc(item)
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
        onClick={(e) => onClick(item.id, clickKind(e))}
        onFocus={() => onFocusCell(item.id)}
        className="absolute inset-0 outline-none"
        aria-label={label}
        aria-current={selected ? "true" : undefined}
        aria-keyshortcuts="Delete"
        // The OS drag (files, for Explorer and other apps) replaces the webview's own.
        draggable={onDragOut ? true : undefined}
        onDragStart={
          onDragOut
            ? (e) => {
                e.preventDefault()
                onDragOut(item.id)
              }
            : undefined
        }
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
          className="pointer-events-none absolute inset-0 z-10 rounded-lg border-2 border-primary shadow-[inset_0_0_0_1px] shadow-background/35"
        />
      ) : null}
      {picked ? (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-0 z-10 rounded-lg bg-background/25 ring-2 ring-primary ring-inset"
        />
      ) : null}
      {pickable ? (
        <button
          type="button"
          role="checkbox"
          aria-checked={picked}
          aria-label="Select image"
          tabIndex={actionTabIndex}
          onClick={(e) => onClick(item.id, e.shiftKey ? "range" : "toggle")}
          className={cn(
            "absolute start-1.5 top-1.5 z-20 flex size-5 items-center justify-center rounded-md border-2 shadow-md outline-none focus-visible:ring-2 focus-visible:ring-ring",
            picked
              ? "border-primary bg-primary text-primary-foreground"
              : "border-foreground/90 bg-background/35 text-transparent",
            !picking && !picked && TILE_ACTIONS_VISIBLE
          )}
        >
          <CheckIcon className="size-3.5" strokeWidth={3} />
        </button>
      ) : null}
      {onFavorite ? (
        <WithTooltip
          label={item.favorite ? "Remove from favourites" : "Add to favourites"}
        >
          <Button
            type="button"
            size="icon-xs"
            variant="outline"
            className={cn(
              TILE_ACTION,
              "absolute end-1.5 top-1.5 z-20",
              !item.favorite && TILE_ACTIONS_VISIBLE
            )}
            tabIndex={actionTabIndex}
            onClick={() => void onFavorite([item.id], !item.favorite)}
            aria-label="Favourite"
            aria-pressed={item.favorite}
          >
            <StarIcon
              className={cn(item.favorite && "fill-warning text-warning")}
            />
          </Button>
        </WithTooltip>
      ) : null}
      {/* Wraps upward on a narrow tile instead of running off its edge. */}
      <div
        className={cn(
          "absolute start-1.5 bottom-1.5 z-20 flex max-w-[calc(100%-0.75rem)] flex-wrap-reverse gap-1",
          TILE_ACTIONS_VISIBLE
        )}
      >
        <WithTooltip label="Copy to clipboard">
          <Button
            type="button"
            size="icon-xs"
            variant="outline"
            className={TILE_ACTION}
            tabIndex={actionTabIndex}
            onClick={() => void onCopy(item.id)}
            aria-label="Copy to clipboard"
          >
            <ClipboardIcon />
          </Button>
        </WithTooltip>
        {onSaveAs ? (
          <WithTooltip label="Save as…">
            <Button
              type="button"
              size="icon-xs"
              variant="outline"
              className={TILE_ACTION}
              tabIndex={actionTabIndex}
              onClick={() => void onSaveAs(item.id)}
              aria-label="Save as"
            >
              <DownloadIcon />
            </Button>
          </WithTooltip>
        ) : null}
        {onImageToPrompt ? (
          <WithTooltip label="Image to Prompt">
            <Button
              type="button"
              size="icon-xs"
              variant="outline"
              className={TILE_ACTION}
              tabIndex={actionTabIndex}
              onClick={() => onImageToPrompt(item)}
              aria-label="Image to Prompt"
            >
              <ImageIcon />
            </Button>
          </WithTooltip>
        ) : null}
        {onUpscale ? (
          <WithTooltip label="Upscale or refine">
            <Button
              type="button"
              size="icon-xs"
              variant="outline"
              className={TILE_ACTION}
              tabIndex={actionTabIndex}
              onClick={() => onUpscale(item)}
              aria-label="Upscale or refine"
            >
              <ScalingIcon />
            </Button>
          </WithTooltip>
        ) : null}
        {onRemoveBackground ? (
          <WithTooltip label="Remove background">
            <Button
              type="button"
              size="icon-xs"
              variant="outline"
              className={TILE_ACTION}
              tabIndex={actionTabIndex}
              onClick={() => onRemoveBackground(item)}
              aria-label="Remove background"
            >
              <ScissorsIcon />
            </Button>
          </WithTooltip>
        ) : null}
        {onVary ? (
          <WithTooltip label="Vary: start from this image">
            <Button
              type="button"
              size="icon-xs"
              variant="default"
              className="rounded-md shadow-md"
              tabIndex={actionTabIndex}
              onClick={() => onVary(item)}
              aria-label="Vary"
            >
              <ShuffleIcon />
            </Button>
          </WithTooltip>
        ) : null}
        {onUseAsControl ? (
          <WithTooltip label="Use as control image (ControlNet)">
            <Button
              type="button"
              size="icon-xs"
              variant="outline"
              className={TILE_ACTION}
              tabIndex={actionTabIndex}
              onClick={() => onUseAsControl(item)}
              aria-label="Use as control image"
            >
              <ScanIcon />
            </Button>
          </WithTooltip>
        ) : null}
        {canReusePrompt ? (
          <WithTooltip label="Reuse prompt">
            <Button
              type="button"
              size="icon-xs"
              variant="outline"
              className={TILE_ACTION}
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
              variant="outline"
              className={TILE_ACTION}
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
            "absolute end-1.5 z-20 rounded-md shadow-md",
            // Under the star when there is one.
            onFavorite ? "top-9 sm:top-8.5" : "top-1.5",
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
          <span className="flex size-full items-center justify-center bg-muted">
            <ImageIcon className="size-6 text-muted-foreground" />
          </span>
        )}
      </button>
      <span
        aria-hidden
        className="pointer-events-none absolute start-1.5 top-1.5 z-20 rounded bg-primary px-1.5 py-0.5 font-mono text-3xs font-semibold tracking-label text-primary-foreground uppercase"
      >
        Live
      </span>
      {selected ? (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-0 z-10 rounded-lg border-2 border-primary shadow-[inset_0_0_0_1px] shadow-background/35"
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
    Promise.resolve(onLoadMore()).then(
      (loaded) => {
        if (current && loaded) setLoadedPages((n) => n + 1)
      },
      // The store shows a failed page itself and keeps the cursor for a retry.
      () => {}
    )
    return () => {
      current = false
    }
  }, [nearEnd, hasMore, cellCount, onLoadMore, loadedPages])
}

const NO_PICKS: ReadonlySet<string> = new Set()

/** A labelled icon button for the selection bar. */
function PickAction({
  label,
  onClick,
  disabled,
  destructive,
  children,
}: {
  label: string
  onClick: () => void
  disabled?: boolean
  destructive?: boolean
  children: ReactNode
}) {
  return (
    <WithTooltip label={label}>
      <Button
        type="button"
        size="icon-sm"
        variant={destructive ? "destructive-outline" : "ghost"}
        disabled={disabled}
        onClick={onClick}
        aria-label={label}
      >
        {children}
      </Button>
    </WithTooltip>
  )
}

/**
 * Right-rail gallery: search and filters, select, reuse, copy, save as, favourite, delete,
 * and an optional Live follow tile. Tiles drag out to Explorer and other apps as files.
 * Several images can be picked (the Select button, Ctrl/Cmd or Shift click, Ctrl+A) for a
 * bulk favourite, export, drag-out or delete.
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
  onUpscale,
  onRemoveBackground,
  onVary,
  onUseAsControl,
  hasMore = false,
  total,
  onLoadMore,
  showLive = false,
  livePreviewSrc = null,
  followLive = false,
  onSelectLive,
  filter = NO_GALLERY_FILTER,
  onFilterChange,
  loadBlueprints,
  category,
  onFavorite,
  onDeleteMany,
  onExport,
  onSaveAs,
  onDragOut,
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

  // Multi-select. Picks of images no longer listed (deleted, filtered out) drop away.
  const canPick = Boolean(onDeleteMany || onExport || onFavorite)
  const [picks, setPicks] = useState<ReadonlySet<string>>(NO_PICKS)
  const [selectMode, setSelectMode] = useState(false)
  // Shift-click picks the run from the last tile clicked.
  const anchor = useRef<string | null>(null)
  const pickedItems =
    picks.size === 0 ? [] : items.filter((item) => picks.has(item.id))
  const picked = pickedItems.map((item) => item.id)
  const picking = canPick && (selectMode || picked.length > 0)
  const allFavorite =
    pickedItems.length > 0 && pickedItems.every((item) => item.favorite)

  const clearPicks = () => {
    setPicks(NO_PICKS)
    setSelectMode(false)
    anchor.current = null
  }
  const pickAll = () => setPicks(new Set(items.map((item) => item.id)))

  // One stable handler for every tile (memoised tiles skip re-rendering). It changes
  // only when picking starts or stops, or the list itself changes.
  const onTileClick = useCallback(
    (id: string, how: TileClick) => {
      if (how === "select" && !picking) {
        anchor.current = id
        onSelect(id)
        return
      }
      if (!canPick) return
      const from = anchor.current
      const a = from === null ? -1 : items.findIndex((x) => x.id === from)
      const b = items.findIndex((x) => x.id === id)
      if (how === "range" && a >= 0 && b >= 0) {
        const run = items.slice(Math.min(a, b), Math.max(a, b) + 1)
        setPicks((prev) => new Set([...prev, ...run.map((x) => x.id)]))
        return
      }
      anchor.current = id
      setPicks((prev) => {
        const next = new Set(prev)
        if (next.has(id)) next.delete(id)
        else next.add(id)
        return next
      })
    },
    [picking, canPick, items, onSelect]
  )

  // Dragging a picked tile takes every pick along; any other tile goes alone.
  const onTileDragOut = useCallback(
    (id: string) => {
      if (!onDragOut) return
      const ids = picks.has(id)
        ? items.filter((item) => picks.has(item.id)).map((item) => item.id)
        : [id]
      // The store shows a failed drag itself.
      Promise.resolve(onDragOut(ids)).catch(() => {})
    },
    [onDragOut, picks, items]
  )

  const filtered = isGalleryFiltered(filter)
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
  // Ctrl/Cmd+A picks every loaded image; Escape drops the picks.
  const onGridKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (
      canPick &&
      (e.ctrlKey || e.metaKey) &&
      !e.altKey &&
      e.key.toLowerCase() === "a"
    ) {
      e.preventDefault()
      pickAll()
      return
    }
    if (e.key === "Escape" && picking) {
      e.preventDefault()
      e.stopPropagation()
      clearPicks()
      return
    }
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
      if (id !== LIVE_CELL) {
        anchor.current = id
        onSelect(id)
      } else if (!followLive) onSelectLive?.()
      // One row away at most, so it is rendered (overscan keeps rows around).
      focusCell(gridRef.current, next)
      return
    }
    if ((e.key === "Delete" || e.key === "Backspace") && at >= live) {
      e.preventDefault()
      const id = cellId(at)
      focusAfterDelete.current = { id, at }
      // With images picked, Delete takes all of them.
      if (picking && picked.length > 0 && onDeleteMany) {
        onDeleteMany(picked)
        clearPicks()
      } else {
        onDelete(id)
      }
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
        picked={picks.has(item.id)}
        pickable={canPick}
        picking={picking}
        tabbable={i === tabStop}
        canReusePrompt={Boolean(recipe?.prompt)}
        canReuseSettings={recipe != null}
        onClick={onTileClick}
        onFocusCell={setRovingId}
        onFavorite={onFavorite}
        onDelete={onDelete}
        onCopy={onCopy}
        onReusePrompt={onReusePrompt}
        onReuseSettings={onReuseSettings}
        onImageToPrompt={onImageToPrompt}
        onUpscale={onUpscale}
        onRemoveBackground={onRemoveBackground}
        onVary={onVary}
        onUseAsControl={onUseAsControl}
        onSaveAs={onSaveAs}
        onDragOut={onDragOut ? onTileDragOut : undefined}
      />
    )
  }

  return (
    <SideRail open={open} side="right" width={SIDE_RAIL_WIDTH}>
      <SideRailHeader
        title={title}
        count={total ?? (hasMore ? `${items.length}+` : items.length)}
        action={<RevealInExplorerButton onReveal={onReveal} />}
      />
      {onFilterChange ? (
        <GalleryToolbar
          filter={filter}
          onChange={onFilterChange}
          loadBlueprints={loadBlueprints}
          category={category}
          trailing={
            canPick ? (
              <WithTooltip label="Select images">
                <Toggle
                  size="sm"
                  variant="outline"
                  aria-label="Select images"
                  pressed={picking}
                  onPressedChange={(pressed) => {
                    if (pressed) setSelectMode(true)
                    else clearPicks()
                  }}
                >
                  <ListChecksIcon />
                </Toggle>
              </WithTooltip>
            ) : null
          }
        />
      ) : null}
      <SideRailBody>
        {empty && filtered ? (
          <div className="flex flex-col items-center gap-2 px-1 py-16 text-center text-sm text-muted-foreground">
            <p>No images match.</p>
            {onFilterChange ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => onFilterChange(NO_GALLERY_FILTER)}
              >
                Clear filters
              </Button>
            ) : null}
          </div>
        ) : empty ? (
          <p className="px-1 py-16 text-center text-sm text-muted-foreground">
            Generate something to fill this shelf.
          </p>
        ) : (
          // Room for the focus ring of the first and last rows.
          <div className="py-1">
            <p id={hintId} className="sr-only">
              Arrow keys move between images. Delete deletes one.
              {canPick
                ? " Ctrl+A selects them all; Escape clears the selection."
                : ""}
            </p>
            <div
              ref={attach}
              data-slot="gallery-grid"
              className="relative"
              style={{ height }}
            >
              {/* eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- catches arrow / Delete keys bubbling up from the focused tile buttons */}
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
      {picking ? (
        <div
          role="toolbar"
          aria-label="Selected images"
          className="flex shrink-0 items-center gap-1 border-t border-border px-3 py-2"
        >
          <p
            aria-live="polite"
            className="min-w-0 flex-1 truncate text-sm text-foreground"
          >
            {picked.length === 0 ? "Pick images" : `${picked.length} selected`}
          </p>
          <PickAction label="Select all" onClick={pickAll}>
            <ListChecksIcon />
          </PickAction>
          {onFavorite ? (
            <PickAction
              label={
                allFavorite ? "Remove from favourites" : "Add to favourites"
              }
              disabled={picked.length === 0}
              onClick={() => void onFavorite(picked, !allFavorite)}
            >
              <StarIcon
                className={cn(allFavorite && "fill-warning text-warning")}
              />
            </PickAction>
          ) : null}
          {onExport ? (
            <PickAction
              label="Export to folder"
              disabled={picked.length === 0}
              onClick={() => void onExport(picked)}
            >
              <FolderDownIcon />
            </PickAction>
          ) : null}
          {onDeleteMany ? (
            <PickAction
              label="Delete selected"
              destructive
              disabled={picked.length === 0}
              onClick={() => {
                onDeleteMany(picked)
                clearPicks()
              }}
            >
              <Trash2Icon />
            </PickAction>
          ) : null}
          <PickAction label="Done selecting" onClick={clearPicks}>
            <XIcon />
          </PickAction>
        </div>
      ) : null}
    </SideRail>
  )
}
