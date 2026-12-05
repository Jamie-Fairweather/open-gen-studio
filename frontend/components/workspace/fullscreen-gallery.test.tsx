/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { useState } from "react"
import type { GalleryItem } from "@/lib/host"
import { NO_GALLERY_FILTER, type GalleryView } from "@/lib/gallery-filter"
import { expectNoAxeViolations } from "@/test/axe"

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => `asset://${p}`,
  invoke: vi.fn(),
}))

// The lightbox's ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

import {
  FULLSCREEN_TILE_DEFAULT,
  FULLSCREEN_TILE_MAX,
  FullscreenGallery,
} from "./fullscreen-gallery"
import { SEARCH_DEBOUNCE_MS } from "./gallery-toolbar"
import { ImageLightbox } from "./image-lightbox"

/** jsdom measures no width, so the grid lays out for a 1280 px window. */
const FALLBACK_WIDTH = 1280
const GAP = 12

/** Columns the default tile size fits in the fallback width. */
const columnsFor = (tile: number) =>
  Math.floor((FALLBACK_WIDTH + GAP) / (tile + GAP))

function rows(count: number): GalleryItem[] {
  return Array.from({ length: count }, (_, i) => ({
    id: `g${i}`,
    jobId: null,
    path: `g${i}.png`,
    thumbnailPath: `thumb-g${i}.png`,
    thumbnailRev: 0,
    metadataJson: JSON.stringify({ prompt: `p${i}` }),
    createdAt: 0,
    favorite: false,
    category: "image",
  }))
}

function menuActions() {
  return {
    onDelete: vi.fn(),
    onCopy: vi.fn(),
    onReveal: vi.fn(),
    onReusePrompt: vi.fn(),
    onReuseSettings: vi.fn(),
    onImageToPrompt: vi.fn(),
    onUpscale: vi.fn(),
    onRemoveBackground: vi.fn(),
    onVary: vi.fn(),
    onEdit: vi.fn(),
    onInpaint: vi.fn(),
    onUseAsControl: vi.fn(),
    onSaveAs: vi.fn(),
    onFavorite: vi.fn(),
    onDeleteMany: vi.fn(),
    onExport: vi.fn(),
  }
}

type HarnessProps = {
  items: GalleryItem[]
  actions?: ReturnType<typeof menuActions>
  onOpenChange?: (open: boolean) => void
  onFilterChange?: (filter: GalleryView) => void
  onLoadMore?: () => Promise<boolean>
  hasMore?: boolean
  startOpen?: boolean
}

/**
 * The full-screen gallery wired the way the studio wires it: an opener button, the
 * shared selection, and the image viewer over it, stepping through the same list.
 */
function Harness({
  items,
  actions = menuActions(),
  onOpenChange,
  onFilterChange,
  onLoadMore,
  hasMore = false,
  startOpen = false,
}: HarnessProps) {
  const [open, setOpen] = useState(startOpen)
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [viewer, setViewer] = useState(false)
  const [tileSize, setTileSize] = useState(FULLSCREEN_TILE_DEFAULT)
  const [filter, setFilter] = useState<GalleryView>(NO_GALLERY_FILTER)
  const at = items.findIndex((item) => item.id === selectedId)
  return (
    <>
      <button type="button" onClick={() => setOpen(true)}>
        Open gallery
      </button>
      <p data-testid="stage">{selectedId ?? "nothing"}</p>
      <p data-testid="viewer">{viewer ? "open" : "closed"}</p>
      <FullscreenGallery
        open={open}
        onOpenChange={(next) => {
          onOpenChange?.(next)
          setOpen(next)
        }}
        title="Image Gallery"
        items={items}
        total={hasMore ? undefined : items.length}
        hasMore={hasMore}
        onLoadMore={onLoadMore}
        selectedId={selectedId}
        onSelect={setSelectedId}
        onOpenViewer={() => setViewer(true)}
        filter={filter}
        onFilterChange={(next) => {
          onFilterChange?.(next)
          setFilter(next)
        }}
        tileSize={tileSize}
        onTileSizeChange={setTileSize}
        {...actions}
      />
      <ImageLightbox
        open={viewer}
        onOpenChange={setViewer}
        src={selectedId ? `asset://${selectedId}.png` : null}
        viewKey={selectedId}
        onPrevious={at > 0 ? () => setSelectedId(items[at - 1]!.id) : undefined}
        onNext={
          at >= 0 && at < items.length - 1
            ? () => setSelectedId(items[at + 1]!.id)
            : undefined
        }
      />
    </>
  )
}

/**
 * The full-screen gallery. Found by its slot, not its role: while the viewer is over
 * it, it is hidden from the accessibility tree.
 */
function gallery() {
  const el = document.querySelector<HTMLElement>(
    '[data-slot="fullscreen-gallery"]'
  )
  if (!el) throw new Error("The full-screen gallery is not open")
  return el
}

/**
 * Wait for focus to be in the gallery. A Tab can land on Base UI's focus guard, which
 * hands focus back in on the next animation frame. Tabbing again before that frame
 * leaves from the guard and out of the gallery, so each Tab waits here first.
 */
async function focusSettlesInGallery() {
  await waitFor(() => {
    expect(gallery().contains(document.activeElement)).toBe(true)
  })
}

/** The tile buttons of the full-screen grid, in order. */
function tiles() {
  return Array.from(
    gallery().querySelectorAll<HTMLButtonElement>("button[data-cell-index]")
  )
}

/** The grid's scroll viewport. */
const viewport = () =>
  gallery().querySelector<HTMLElement>('[data-slot="scroll-area-viewport"]')!

/** Scroll the grid so row `row` sits at the top (jsdom has no layout, so fake it). */
function scrollToRow(row: number, tile = FULLSCREEN_TILE_DEFAULT) {
  const grid = gallery().querySelector<HTMLElement>(
    '[data-slot="gallery-grid"]'
  )!
  const top = row * (tile + GAP)
  Object.defineProperty(viewport(), "scrollTop", {
    configurable: true,
    writable: true,
    value: top,
  })
  grid.getBoundingClientRect = () => ({ top: -top }) as DOMRect
  act(() => {
    fireEvent.scroll(viewport())
  })
}

async function openFromButton() {
  await userEvent.click(screen.getByRole("button", { name: "Open gallery" }))
  return gallery()
}

describe("FullscreenGallery open and close", () => {
  it("opens over the studio with its title and count, and closes with Esc", async () => {
    const onOpenChange = vi.fn()
    render(<Harness items={rows(12)} onOpenChange={onOpenChange} />)
    expect(screen.queryByRole("dialog")).toBeNull()
    const dialog = await openFromButton()
    expect(dialog).toHaveAccessibleName("Image Gallery • 12")
    expect(dialog).toHaveAttribute("data-slot", "fullscreen-gallery")
    await userEvent.keyboard("{Escape}")
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
    expect(onOpenChange).toHaveBeenLastCalledWith(false)
  })

  it("closes with its Close button, and focus goes back to what opened it", async () => {
    render(<Harness items={rows(12)} />)
    const opener = screen.getByRole("button", { name: "Open gallery" })
    await openFromButton()
    const close = within(gallery()).getByRole("button", {
      name: "Close full-screen gallery",
    })
    expect(close).toHaveAttribute("aria-keyshortcuts", "Escape Control+Shift+G")
    await userEvent.click(close)
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
    expect(opener).toHaveFocus()
  })

  it("starts focus on the grid and keeps Tab inside while open", async () => {
    render(<Harness items={rows(12)} />)
    const opener = screen.getByRole("button", { name: "Open gallery" })
    await openFromButton()
    await waitFor(() => expect(tiles()[0]).toHaveFocus())
    // Many more Tabs than there are controls: focus never leaves the gallery.
    for (let i = 0; i < 16; i++) {
      await userEvent.tab()
      await focusSettlesInGallery()
      expect(opener).not.toHaveFocus()
    }
    for (let i = 0; i < 16; i++) {
      await userEvent.tab({ shift: true })
      await focusSettlesInGallery()
      expect(opener).not.toHaveFocus()
    }
    // Each Tab re-renders a whole dialog: slow when the suite runs in parallel.
  }, 20_000)

  it("leaves picks with Escape before it closes", async () => {
    const actions = menuActions()
    render(<Harness items={rows(6)} actions={actions} startOpen />)
    await userEvent.click(
      within(gallery()).getByRole("button", { name: "Select images" })
    )
    await userEvent.click(
      within(gallery()).getAllByRole("checkbox", { name: "Select image" })[0]!
    )
    tiles()[0]!.focus()
    await userEvent.keyboard("{Escape}")
    // The picks went; the gallery stays.
    expect(within(gallery()).queryByRole("checkbox")).toBeNull()
    await userEvent.keyboard("{Escape}")
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
  })

  it("has no axe violations", async () => {
    render(<Harness items={rows(12)} startOpen />)
    await expectNoAxeViolations()
  })
})

describe("FullscreenGallery grid", () => {
  it("fills the window with as many columns as the tile size fits, and resizes them", async () => {
    render(<Harness items={rows(200)} startOpen />)
    const grid = gallery().querySelector<HTMLElement>(
      '[data-slot="gallery-grid"] > div'
    )!
    const cols = columnsFor(FULLSCREEN_TILE_DEFAULT)
    expect(grid.style.gridTemplateColumns).toBe(
      `repeat(${cols}, minmax(0, 1fr))`
    )
    // Base UI's range input is visually hidden: the thumb is what shows.
    const slider = gallery().querySelector<HTMLInputElement>(
      'input[aria-label="Tile size"]'
    )!
    expect(slider).toHaveAttribute("aria-valuenow", "176")
    fireEvent.keyDown(slider, { key: "End" })
    await waitFor(() =>
      expect(grid.style.gridTemplateColumns).toBe(
        `repeat(${columnsFor(FULLSCREEN_TILE_MAX)}, minmax(0, 1fr))`
      )
    )
  })

  it("keeps the first image in view at the top when the tile size changes", async () => {
    render(<Harness items={rows(2000)} startOpen />)
    const before = columnsFor(FULLSCREEN_TILE_DEFAULT)
    scrollToRow(30)
    const firstInView = 30 * before
    const slider = gallery().querySelector<HTMLInputElement>(
      'input[aria-label="Tile size"]'
    )!
    fireEvent.keyDown(slider, { key: "End" })
    const after = columnsFor(FULLSCREEN_TILE_MAX)
    await waitFor(() =>
      expect(viewport().scrollTop).toBe(
        Math.floor(firstInView / after) * (FULLSCREEN_TILE_MAX + GAP)
      )
    )
    expect(tiles().map((t) => t.getAttribute("aria-label"))).toContain(
      `Image: p${firstInView}`
    )
  })

  it("arrows move by a whole row of this grid", async () => {
    render(<Harness items={rows(60)} startOpen />)
    await waitFor(() => expect(tiles()[0]).toHaveFocus())
    const cols = columnsFor(FULLSCREEN_TILE_DEFAULT)
    await userEvent.keyboard("{ArrowDown}")
    expect(tiles()[cols]).toHaveFocus()
    // The image on stage follows, as in the rail.
    expect(screen.getByTestId("stage")).toHaveTextContent(`g${cols}`)
  })

  it("mounts only the rows in view, and loads older pages as the end scrolls in", async () => {
    const onLoadMore = vi.fn(async () => true)
    render(
      <Harness items={rows(5000)} hasMore onLoadMore={onLoadMore} startOpen />
    )
    expect(gallery()).toHaveAccessibleName("Image Gallery • 5000+")
    const cols = columnsFor(FULLSCREEN_TILE_DEFAULT)
    expect(tiles().length).toBeLessThan(cols * 20)
    expect(onLoadMore).not.toHaveBeenCalled()
    const lastRow = Math.ceil(5000 / cols) - 1
    scrollToRow(lastRow)
    await waitFor(() => expect(onLoadMore).toHaveBeenCalled())
    expect(tiles().at(-1)).toHaveAccessibleName("Image: p4999")
    expect(tiles().length).toBeLessThan(cols * 20)
    // And back up to the very first one.
    scrollToRow(0)
    expect(tiles()[0]).toHaveAccessibleName("Image: p0")
  })
})

describe("FullscreenGallery filters", () => {
  it("shares the rail's search, favourites and filters through the same filter state", async () => {
    vi.useFakeTimers()
    try {
      const onFilterChange = vi.fn()
      render(
        <Harness items={rows(6)} onFilterChange={onFilterChange} startOpen />
      )
      const search = within(gallery()).getByRole("searchbox", {
        name: "Search prompts",
      })
      fireEvent.change(search, { target: { value: "fox" } })
      act(() => {
        vi.advanceTimersByTime(SEARCH_DEBOUNCE_MS)
      })
      expect(onFilterChange).toHaveBeenLastCalledWith(
        expect.objectContaining({ query: "fox" })
      )
      fireEvent.click(
        within(gallery()).getByRole("button", { name: "Favourites only" })
      )
      expect(onFilterChange).toHaveBeenLastCalledWith(
        expect.objectContaining({ query: "fox", favoritesOnly: true })
      )
      expect(
        within(gallery()).getByRole("combobox", { name: "Filter by Blueprint" })
      ).toBeInTheDocument()
      expect(
        within(gallery()).getByRole("combobox", { name: "Filter by date" })
      ).toBeInTheDocument()
      fireEvent.click(
        within(gallery()).getByRole("button", { name: "Clear filters" })
      )
      expect(onFilterChange).toHaveBeenLastCalledWith(NO_GALLERY_FILTER)
    } finally {
      vi.useRealTimers()
    }
  })
})

describe("FullscreenGallery actions", () => {
  async function menuItem(name: string) {
    await userEvent.click(
      within(gallery()).getAllByRole("button", { name: "More actions" })[1]!
    )
    const menu = await screen.findByRole("menu")
    return within(menu).getByRole("menuitem", { name })
  }

  it.each([
    ["Vary", "onVary"],
    ["Edit", "onEdit"],
    ["Inpaint", "onInpaint"],
    ["Use as control image", "onUseAsControl"],
    ["Reuse prompt", "onReusePrompt"],
    ["Reuse all settings", "onReuseSettings"],
    ["Image to Prompt", "onImageToPrompt"],
  ] as const)(
    "%s goes back to the studio with the image",
    async (name, handler) => {
      const items = rows(3)
      const actions = menuActions()
      render(<Harness items={items} actions={actions} startOpen />)
      await userEvent.click(await menuItem(name))
      expect(actions[handler]).toHaveBeenCalledWith(items[1])
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
    }
  )

  it.each([
    ["Copy to clipboard", "onCopy"],
    ["Save as…", "onSaveAs"],
    ["Show in Explorer", "onReveal"],
    ["Remove background", "onRemoveBackground"],
    ["Upscale or refine", "onUpscale"],
    ["Delete", "onDelete"],
  ] as const)("%s keeps the gallery open", async (name, handler) => {
    const actions = menuActions()
    render(<Harness items={rows(3)} actions={actions} startOpen />)
    await userEvent.click(await menuItem(name))
    expect(actions[handler]).toHaveBeenCalledTimes(1)
    await waitFor(() => expect(screen.queryByRole("menu")).toBeNull())
    expect(gallery()).toBeInTheDocument()
  })

  it("stars and deletes from a tile without leaving", async () => {
    const actions = menuActions()
    render(<Harness items={rows(3)} actions={actions} startOpen />)
    await userEvent.click(
      within(gallery()).getAllByRole("button", { name: "Favourite" })[0]!
    )
    expect(actions.onFavorite).toHaveBeenCalledWith(["g0"], true)
    await userEvent.click(
      within(gallery()).getAllByRole("button", { name: "Delete" })[0]!
    )
    expect(actions.onDelete).toHaveBeenCalledWith("g0")
    expect(gallery()).toBeInTheDocument()
  })
})

describe("FullscreenGallery and the image viewer", () => {
  it("opens the viewer on top, steps through this view's list, and comes back where it was", async () => {
    render(<Harness items={rows(400)} startOpen />)
    const cols = columnsFor(FULLSCREEN_TILE_DEFAULT)
    scrollToRow(30)
    const first = 30 * cols
    const tile = tiles().find(
      (t) => t.getAttribute("aria-label") === `Image: p${first}`
    )!
    tile.focus()
    await userEvent.dblClick(tile)
    const viewer = await screen.findByRole("dialog", { name: "Image viewer" })
    expect(screen.getByTestId("viewer")).toHaveTextContent("open")
    expect(screen.getByTestId("stage")).toHaveTextContent(`g${first}`)

    // Next and back walk the gallery's own order.
    fireEvent.keyDown(viewer, { key: "ArrowRight" })
    expect(screen.getByTestId("stage")).toHaveTextContent(`g${first + 1}`)
    fireEvent.keyDown(viewer, { key: "ArrowRight" })
    fireEvent.keyDown(viewer, { key: "ArrowLeft" })
    expect(screen.getByTestId("stage")).toHaveTextContent(`g${first + 1}`)

    // Esc closes only the viewer: the gallery is still there, scrolled as it was,
    // and shows the image the viewer stopped on.
    // (From the viewer itself: on its Close button, the first Esc shuts the tooltip.)
    act(() => viewer.focus())
    await userEvent.keyboard("{Escape}")
    await waitFor(() =>
      expect(screen.getByTestId("viewer")).toHaveTextContent("closed")
    )
    expect(gallery()).toBeInTheDocument()
    expect(viewport().scrollTop).toBe(30 * (FULLSCREEN_TILE_DEFAULT + GAP))
    const shown = tiles().find(
      (t) => t.getAttribute("aria-label") === `Image: p${first + 1}`
    )!
    expect(shown).toHaveAttribute("aria-current", "true")
  })
})
