"use client"

import type { Menu as MenuPrimitive } from "@base-ui/react/menu"
import {
  CheckIcon,
  EllipsisIcon,
  FolderDownIcon,
  FolderOpenIcon,
  ImageIcon,
  ListChecksIcon,
  Maximize2Icon,
  StarIcon,
  Trash2Icon,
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
import { SideRail, SideRailHeader, SIDE_RAIL_WIDTH } from "@/components/shell"
import { Button } from "@/components/ui/button"
import { MenuCreateHandle, MenuTrigger } from "@/components/ui/menu"
import { ScrollArea } from "@/components/ui/scroll-area"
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
import { FromChatTag } from "./from-chat-tag"
import {
  GalleryItemMenu,
  type GalleryMenuActions,
  type MenuPoint,
} from "./gallery-item-menu"
import { GalleryToolbar } from "./gallery-toolbar"

/** How a tile click acts: show it on stage, add or drop it from the picks, or pick a run. */
type TileClick = "select" | "toggle" | "range"

/**
 * What a gallery view (the side rail or the full-screen gallery) shows and can do.
 * Both views take the same store bindings, so their filters and selection match.
 */
export type GalleryViewProps = GalleryMenuActions & {
  title?: string
  items: GalleryItem[]
  selectedId: string | null
  onSelect: (id: string | null) => void
  /** Open the image viewer (a tile's double-click); the tile is put on stage first. */
  onOpenViewer?: () => void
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
  /**
   * Drag images out of the app as files. Called from the tile's `dragstart` (the webview's
   * own drag is cancelled) with the picked images when the dragged tile is one of them,
   * else just that image. Pass a stable function.
   */
  onDragOut?: (ids: string[]) => void | Promise<void>
}

type GalleryPanelProps = GalleryViewProps & {
  open: boolean
  /** Open the full-screen gallery (the button at the start of the title row). */
  onOpenFullscreen?: () => void
}

/**
 * A gallery view's body, without its title row (which shows the count). The grid has
 * the rail's two columns, or as many as the width fits.
 */
export type GalleryBrowserProps = Omit<GalleryViewProps, "total"> & {
  /**
   * Smallest tile edge in px: the grid fits as many columns as its width holds. Omit
   * for the rail's two columns.
   */
  tileSize?: number
  /** Space between tiles in px. */
  gap?: number
  /** The search and filters on two rows (the rail) or one that wraps (full screen). */
  toolbarLayout?: "stacked" | "inline"
  /** Padding around the grid inside its scroll area. */
  contentClassName?: string
  /**
   * Open image `id` large (the full-screen gallery's viewer) on a plain click or Enter.
   * The tile is selected first, as any click selects it.
   */
  onOpen?: (id: string) => void
  /** Keep this image's tile scrolled into view (the one a viewer over the grid shows). */
  revealId?: string | null
}

type GalleryTileProps = {
  item: GalleryItem
  /** Position in the grid (Live counts), for arrow-key moves. */
  index: number
  /** Accessible name, from the image's prompt. */
  label: string
  /** Made in Chat mode: shows the "From chat" tag. */
  fromChat: boolean
  selected: boolean
  /** In the multi-select picks. */
  picked: boolean
  /** Multi-select is on: clicks pick instead of showing on stage, and the pick circle shows. */
  picking: boolean
  /** The grid's one tab stop; its action buttons are tabbable too. */
  tabbable: boolean
  /** The rail's shared image menu, which the ⋯ button opens with this image. */
  menu: MenuPrimitive.Handle<string>
  onClick: (id: string, how: TileClick) => void
  onFocusCell: (id: string) => void
  /** Open image `id` in the viewer (double-click). */
  onOpenViewer?: (id: string) => void
  /**
   * Open the shared menu for this tile from its ⋯ button (`triggerId`): at `point` for a
   * right-click, else under the button (Shift+F10 or the Menu key).
   */
  onOpenMenu: (triggerId: string, point: MenuPoint | null) => void
  onFavorite?: (ids: string[], favorite: boolean) => void | Promise<void>
  onDelete: (id: string) => void
  /** Start dragging this tile (and the picks with it) out of the app. */
  onDragOut?: (id: string) => void
}

/** The rail's grid columns. */
const RAIL_COLUMNS = 2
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
 * lime for primary actions and selection.
 */
const TILE_ACTION =
  "rounded-md bg-popover shadow-md before:hidden dark:bg-popover dark:hover:bg-muted"

/**
 * Actions show on hover, while keyboard focus is on the tile or in them, and while the
 * tile's menu is open.
 */
const TILE_ACTIONS_VISIBLE =
  "opacity-0 transition-opacity group-hover:opacity-100 group-has-focus-visible:opacity-100 group-has-data-popup-open:opacity-100"

/**
 * A tag on the tile (From chat) hides while the actions show, so a narrow tile never
 * stacks it under Delete and More.
 */
const TILE_TAG_YIELDS =
  "transition-opacity group-hover:opacity-0 group-has-focus-visible:opacity-0 group-has-data-popup-open:opacity-0"

/** Shift+F10 or the Menu key: the keyboard's right-click. */
function isMenuKey(e: KeyboardEvent): boolean {
  return e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")
}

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

/** The main button of image `id`'s tile under `root`, while its row is rendered. */
export function galleryTile(
  root: ParentNode | null,
  id: string
): HTMLElement | null {
  const tiles = root?.querySelectorAll<HTMLElement>("[data-gallery-id]") ?? []
  return Array.from(tiles).find((tile) => tile.dataset.galleryId === id) ?? null
}

/**
 * A tile's name: its prompt (cut at a word), else a plain fallback. A chat picture says so
 * at the end, as its "From chat" tag does.
 */
function tileLabel(prompt: string | undefined, fromChat: boolean): string {
  const name = promptLabel(prompt)
  return fromChat ? `${name} (from chat)` : name
}

function promptLabel(prompt: string | undefined): string {
  const text = prompt?.replace(/\s+/g, " ").trim()
  if (!text) return "Image with no prompt"
  if (text.length <= LABEL_MAX) return `Image: ${text}`
  const cut = text.slice(0, LABEL_MAX)
  const space = cut.lastIndexOf(" ")
  return `Image: ${(space > LABEL_MAX / 2 ? cut.slice(0, space) : cut).trimEnd()}…`
}

/**
 * One gallery image. On hover (or keyboard focus) it shows only Favourite, Delete and
 * ⋯ More, so the picture stays clickable; every other action is in the ⋯ / right-click
 * menu. The pick circle shows only while multi-select is on.
 */
const GalleryTile = memo(function GalleryTile({
  item,
  index,
  label,
  fromChat,
  selected,
  picked,
  picking,
  tabbable,
  menu,
  onClick,
  onFocusCell,
  onOpenViewer,
  onOpenMenu,
  onFavorite,
  onDelete,
  onDragOut,
}: GalleryTileProps) {
  const src = galleryThumbSrc(item)
  const moreId = useId()
  const moreRef = useRef<HTMLButtonElement>(null)
  // Only the roving tile's actions take Tab stops; the rest stay one click away.
  const actionTabIndex = tabbable ? undefined : -1

  return (
    // Right-click anywhere on the tile opens its menu at the pointer.
    <div
      className={cn(
        "group relative aspect-square overflow-hidden rounded-lg bg-muted/80",
        TILE_FOCUS_RING,
        !selected && "hover:brightness-110"
      )}
      onContextMenu={(e) => {
        e.preventDefault()
        // The Menu key also fires this after its keydown opened the menu.
        if (moreRef.current?.hasAttribute("data-popup-open")) return
        onOpenMenu(moreId, { x: e.clientX, y: e.clientY })
      }}
    >
      <button
        type="button"
        data-cell-index={index}
        data-gallery-id={item.id}
        tabIndex={tabbable ? 0 : -1}
        // Selecting again keeps it on stage; a second click used to empty the stage.
        onClick={(e) => onClick(item.id, clickKind(e))}
        onDoubleClick={(e) => {
          if (picking || e.shiftKey || e.ctrlKey || e.metaKey) return
          onOpenViewer?.(item.id)
        }}
        onKeyDown={(e) => {
          if (!isMenuKey(e)) return
          e.preventDefault()
          e.stopPropagation()
          onOpenMenu(moreId, null)
        }}
        onFocus={() => onFocusCell(item.id)}
        className="absolute inset-0 outline-none"
        aria-label={label}
        aria-current={selected ? "true" : undefined}
        aria-keyshortcuts="Delete Shift+F10"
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
      {fromChat ? (
        // The tile's name says it too, so screen readers skip the tag.
        <span
          aria-hidden
          className={cn(
            "pointer-events-none absolute start-1.5 bottom-1.5 z-20",
            TILE_TAG_YIELDS
          )}
        >
          <FromChatTag />
        </span>
      ) : null}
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
      {picking ? (
        <button
          type="button"
          role="checkbox"
          aria-checked={picked}
          aria-label="Select image"
          tabIndex={actionTabIndex}
          onClick={(e) => onClick(item.id, e.shiftKey ? "range" : "toggle")}
          className={cn(
            "absolute start-1.5 top-1.5 z-20 flex size-5 items-center justify-center rounded-full border-2 shadow-md outline-none focus-visible:ring-2 focus-visible:ring-ring",
            picked
              ? "border-primary bg-primary text-primary-foreground"
              : "border-foreground/90 bg-background/35 text-transparent"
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
            onClick={() => {
              // The store shows its own failure.
              Promise.resolve(onFavorite([item.id], !item.favorite)).catch(
                () => {}
              )
            }}
            aria-label="Favourite"
            aria-pressed={item.favorite}
          >
            <StarIcon
              className={cn(item.favorite && "fill-warning text-warning")}
            />
          </Button>
        </WithTooltip>
      ) : null}
      <div
        className={cn(
          "absolute end-1.5 bottom-1.5 z-20 flex gap-1",
          TILE_ACTIONS_VISIBLE
        )}
      >
        <WithTooltip label="Delete (Delete key)">
          <Button
            type="button"
            size="icon-xs"
            variant="destructive"
            className="rounded-md shadow-md"
            tabIndex={actionTabIndex}
            onClick={() => onDelete(item.id)}
            aria-label="Delete"
          >
            <Trash2Icon />
          </Button>
        </WithTooltip>
        <WithTooltip label="More (Shift+F10 or right-click)">
          <MenuTrigger
            handle={menu}
            payload={item.id}
            id={moreId}
            ref={moreRef}
            render={
              <Button
                type="button"
                size="icon-xs"
                variant="outline"
                className={TILE_ACTION}
                tabIndex={actionTabIndex}
                aria-label="More actions"
              />
            }
          >
            <EllipsisIcon />
          </MenuTrigger>
        </WithTooltip>
      </div>
    </div>
  )
})

/** Keys that open (and close) the full-screen gallery, as `aria-keyshortcuts` says them. */
export const FULLSCREEN_GALLERY_KEYS = "Control+Shift+G"

/** The same keys as the tooltip shows them. */
export const FULLSCREEN_GALLERY_KEYS_LABEL = "Ctrl+Shift+G"

/** The title row's Open full-screen gallery button (its start; Reveal sits at the end). */
function OpenFullscreenButton({ onOpen }: { onOpen: () => void }) {
  return (
    <WithTooltip
      label={`Open full-screen gallery (${FULLSCREEN_GALLERY_KEYS_LABEL})`}
    >
      <Button
        type="button"
        variant="outline"
        size="icon-sm"
        className="bg-popover shadow-md before:hidden dark:bg-popover"
        onClick={onOpen}
        aria-label="Open full-screen gallery"
        aria-keyshortcuts={FULLSCREEN_GALLERY_KEYS}
        data-slot="open-fullscreen-gallery"
      >
        <Maximize2Icon />
      </Button>
    </WithTooltip>
  )
}

/** Show the gallery folder in the file manager (the title row's end button). */
export function RevealInExplorerButton({
  onReveal,
  className,
}: {
  onReveal: (id?: string) => void | Promise<void>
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
        onClick={() => {
          // The store shows its own failure.
          Promise.resolve(onReveal()).catch(() => {})
        }}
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

/** The header count: every image the view can page to, else the loaded ones ("+" while more remain). */
export function galleryCount(
  total: number | undefined,
  hasMore: boolean,
  loaded: number
): number | string {
  return total ?? (hasMore ? `${loaded}+` : loaded)
}

/**
 * Right-rail gallery: an Open full-screen button and the title, then the gallery
 * itself (see `GalleryBrowser`). It stays mounted while closed, and is inert then.
 */
export function GalleryPanel({
  open,
  onOpenFullscreen,
  total,
  ...props
}: GalleryPanelProps) {
  const { title = "Gallery", items, hasMore = false, onReveal } = props
  return (
    <SideRail open={open} side="right" width={SIDE_RAIL_WIDTH}>
      <SideRailHeader
        title={title}
        count={galleryCount(total, hasMore, items.length)}
        leading={
          onOpenFullscreen ? (
            <OpenFullscreenButton onOpen={onOpenFullscreen} />
          ) : undefined
        }
        action={<RevealInExplorerButton onReveal={onReveal} />}
      />
      <GalleryBrowser {...props} contentClassName="px-3.5 pb-5" />
    </SideRail>
  )
}

/**
 * A gallery view's body, shared by the rail and the full-screen gallery: search and
 * filters, select, favourite, delete, and an optional Live follow tile. A tile shows only
 * Favourite, Delete and ⋯ on hover; ⋯ and right-click open one grouped menu with every
 * other action (Vary, Edit, Inpaint, reuse, copy, save as…). A double-click opens the
 * viewer, or with `onOpen` a plain click (or Enter) does. Tiles drag out to Explorer
 * and other apps as files. Several images can be picked (the Select button, Ctrl/Cmd
 * or Shift click, Ctrl+A) for a bulk favourite, export, drag-out or delete.
 * Only the rows near the viewport mount, and older pages load as the end comes into view.
 * The grid is one Tab stop (roving focus): arrows move through it, Delete deletes.
 * Render it inside a flex column with a bounded height: the grid scrolls on its own.
 */
export function GalleryBrowser({
  title = "Gallery",
  items,
  selectedId,
  onSelect,
  onOpenViewer,
  hasMore = false,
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
  onDragOut,
  tileSize,
  gap = GRID_GAP_PX,
  toolbarLayout = "stacked",
  contentClassName,
  onOpen,
  revealId = null,
  ...menuActions
}: GalleryBrowserProps) {
  const { onDelete } = menuActions
  const live = showLive && onSelectLive ? 1 : 0
  const cellCount = items.length + live
  const {
    attach,
    columns,
    start,
    end,
    firstVisible,
    offsetTop,
    height,
    nearEnd,
    scrollToCell,
  } = useVirtualGrid({
    count: cellCount,
    columns: tileSize === undefined ? RAIL_COLUMNS : undefined,
    tileSize,
    gap,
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

  // Read from a ref, so a new opener each render doesn't re-render every tile.
  const openRef = useRef(onOpen)
  useEffect(() => {
    openRef.current = onOpen
  }, [onOpen])

  // One stable handler for every tile (memoised tiles skip re-rendering). It changes
  // only when picking starts or stops, or the list itself changes.
  const onTileClick = useCallback(
    (id: string, how: TileClick) => {
      if (how === "select" && !picking) {
        anchor.current = id
        onSelect(id)
        openRef.current?.(id)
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

  // A double-click shows the image on stage (as a click does) and opens the viewer.
  // The caller's opener is read from a ref, so a new one each render (the stage
  // re-renders on every live frame) doesn't re-render every tile.
  const openViewerRef = useRef(onOpenViewer)
  useEffect(() => {
    openViewerRef.current = onOpenViewer
  }, [onOpenViewer])
  const onTileOpenViewer = useCallback(
    (id: string) => {
      anchor.current = id
      onSelect(id)
      openViewerRef.current?.()
    },
    [onSelect]
  )

  // One image menu for the whole rail: each tile's ⋯ button opens it with its image.
  const [menu] = useState(() => MenuCreateHandle<string>())
  // Where a right-click opened it; null opens it under the ⋯ button.
  const [menuPoint, setMenuPoint] = useState<MenuPoint | null>(null)
  const onOpenTileMenu = useCallback(
    (triggerId: string, point: MenuPoint | null) => {
      setMenuPoint(point)
      menu.open(triggerId)
    },
    [menu]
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
  const revealAt = revealId === null ? -1 : cellIndex(revealId)
  useEffect(() => {
    if (revealAt >= 0) scrollToCell(revealAt)
  }, [revealAt, scrollToCell])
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
            ? columns
            : e.key === "ArrowUp"
              ? -columns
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
    const fromChat = Boolean(recipe?.chat)
    cells.push(
      <GalleryTile
        key={item.id}
        item={item}
        index={i}
        label={tileLabel(recipe?.prompt, fromChat)}
        fromChat={fromChat}
        selected={!liveOnStage && selectedId === item.id}
        picked={picks.has(item.id)}
        picking={picking}
        tabbable={i === tabStop}
        menu={menu}
        onClick={onTileClick}
        onFocusCell={setRovingId}
        onOpenViewer={onOpenViewer ? onTileOpenViewer : undefined}
        onOpenMenu={onOpenTileMenu}
        onFavorite={onFavorite}
        onDelete={onDelete}
        onDragOut={onDragOut ? onTileDragOut : undefined}
      />
    )
  }

  return (
    <>
      <GalleryItemMenu
        handle={menu}
        items={items}
        point={menuPoint}
        onClosed={() => setMenuPoint(null)}
        actions={menuActions}
      />
      {onFilterChange ? (
        <GalleryToolbar
          filter={filter}
          onChange={onFilterChange}
          loadBlueprints={loadBlueprints}
          category={category}
          layout={toolbarLayout}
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
      <div className="relative min-h-0 flex-1">
        <ScrollArea className="h-full">
          <div className={cn("flex flex-col", contentClassName)}>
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
                  Arrow keys move between images.
                  {onOpen ? " Enter opens one large." : ""} Delete deletes one.
                  Shift+F10 or the Menu key opens its menu.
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
                    className="grid"
                    style={{
                      gap,
                      gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
                      transform: `translateY(${offsetTop}px)`,
                    }}
                    onKeyDown={onGridKeyDown}
                  >
                    {cells}
                  </div>
                </div>
              </div>
            )}
          </div>
        </ScrollArea>
      </div>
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
              onClick={() => {
                // The store shows its own failure.
                Promise.resolve(onFavorite(picked, !allFavorite)).catch(
                  () => {}
                )
              }}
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
              onClick={() => {
                // The store shows its own failure.
                Promise.resolve(onExport(picked)).catch(() => {})
              }}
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
    </>
  )
}
