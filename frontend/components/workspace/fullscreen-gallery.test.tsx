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
import { parseGalleryRecipe } from "@/lib/host"
import { imageInfo, type ImageInfo } from "@/lib/image-info"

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
  /** Older rows on the "host": the next page, which `onLoadMore` appends. */
  olderPage?: GalleryItem[]
  viewerInfo?: (item: GalleryItem) => ImageInfo | null
  startOpen?: boolean
}

/**
 * The full-screen gallery wired the way the studio wires it: an opener button, the
 * shared selection (the "stage"), and a list that Delete hides at once, as the store's
 * delete does.
 */
function Harness({
  items,
  actions = menuActions(),
  onOpenChange,
  onFilterChange,
  onLoadMore,
  hasMore = false,
  olderPage,
  viewerInfo,
  startOpen = false,
}: HarnessProps) {
  const [open, setOpen] = useState(startOpen)
  const [list, setList] = useState(items)
  const [older, setOlder] = useState(olderPage ?? null)
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [tileSize, setTileSize] = useState(FULLSCREEN_TILE_DEFAULT)
  const [filter, setFilter] = useState<GalleryView>(NO_GALLERY_FILTER)
  const more = hasMore || older !== null
  return (
    <>
      <button type="button" onClick={() => setOpen(true)}>
        Open gallery
      </button>
      <p data-testid="stage">{selectedId ?? "nothing"}</p>
      <FullscreenGallery
        open={open}
        onOpenChange={(next) => {
          onOpenChange?.(next)
          setOpen(next)
        }}
        title="Image Gallery"
        items={list}
        total={more ? undefined : list.length}
        hasMore={more}
        onLoadMore={
          olderPage
            ? async () => {
                await onLoadMore?.()
                if (!older) return false
                setList((rows) => [...rows, ...older])
                setOlder(null)
                return true
              }
            : onLoadMore
        }
        selectedId={selectedId}
        onSelect={setSelectedId}
        filter={filter}
        onFilterChange={(next) => {
          onFilterChange?.(next)
          setFilter(next)
        }}
        tileSize={tileSize}
        onTileSizeChange={setTileSize}
        viewerInfo={viewerInfo}
        {...actions}
        onDelete={(id) => {
          actions.onDelete(id)
          setList((rows) => rows.filter((row) => row.id !== id))
        }}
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

describe("FullscreenGallery viewer", () => {
  /** The viewer over the gallery, once it is open. */
  const viewer = () => screen.findByRole("dialog", { name: "Image viewer" })
  /** The viewer, if it is open. */
  const queryViewer = () =>
    screen.queryByRole("dialog", { name: "Image viewer" })
  /** The picture the viewer shows: its name is the image's prompt. */
  const shown = (prompt: string) =>
    within(screen.getByRole("dialog", { name: "Image viewer" })).getByRole(
      "img",
      { name: prompt }
    )
  /** The tile of image `prompt`, while its row is rendered. */
  const tileFor = (prompt: string) =>
    tiles().find((t) => t.getAttribute("aria-label") === `Image: ${prompt}`)!

  it("a click opens the picture large over the gallery, and selects it", async () => {
    render(<Harness items={rows(6)} startOpen />)
    await userEvent.click(tiles()[2]!)
    await viewer()
    expect(shown("p2")).toHaveAttribute("src", "asset://g2.png?v=g2")
    // In Image mode the stage shows it too, so it is there when the gallery closes.
    expect(screen.getByTestId("stage")).toHaveTextContent("g2")
    expect(gallery()).toBeInTheDocument()
  })

  it("dims the gallery behind the viewer with its own backdrop", async () => {
    render(<Harness items={rows(6)} startOpen />)
    await userEvent.click(tiles()[2]!)
    await viewer()
    // Nested in the full-screen gallery's dialog, so it only shows when forced.
    expect(
      document.querySelector('[data-slot="image-lightbox-backdrop"]')
    ).toBeInTheDocument()
  })

  it("Enter on a focused tile opens it", async () => {
    render(<Harness items={rows(6)} startOpen />)
    await waitFor(() => expect(tiles()[0]).toHaveFocus())
    await userEvent.keyboard("{ArrowRight}{ArrowRight}{ArrowRight}")
    expect(queryViewer()).toBeNull()
    await userEvent.keyboard("{Enter}")
    await viewer()
    expect(shown("p3")).toBeInTheDocument()
  })

  it("picks instead of opening while images are being selected", async () => {
    render(<Harness items={rows(6)} startOpen />)
    await userEvent.click(
      within(gallery()).getByRole("button", { name: "Select images" })
    )
    await userEvent.click(tiles()[1]!)
    expect(queryViewer()).toBeNull()
    expect(within(gallery()).getByText("1 selected")).toBeInTheDocument()
  })

  it("is a labelled dialog with focus inside it", async () => {
    render(<Harness items={rows(6)} startOpen />)
    await userEvent.click(tiles()[1]!)
    const dialog = await viewer()
    await waitFor(() =>
      expect(dialog.contains(document.activeElement)).toBe(true)
    )
    await expectNoAxeViolations()
  })

  it("Left and Right step in the grid's order, and Esc comes back to the grid on that picture", async () => {
    render(<Harness items={rows(6)} startOpen />)
    await userEvent.click(tiles()[1]!)
    const dialog = await viewer()
    fireEvent.keyDown(dialog, { key: "ArrowRight" })
    fireEvent.keyDown(dialog, { key: "ArrowRight" })
    expect(shown("p3")).toBeInTheDocument()
    expect(screen.getByTestId("stage")).toHaveTextContent("g3")
    fireEvent.keyDown(dialog, { key: "ArrowLeft" })
    expect(shown("p2")).toBeInTheDocument()
    expect(screen.getByTestId("stage")).toHaveTextContent("g2")
    // The on-screen arrows do the same.
    fireEvent.click(within(dialog).getByRole("button", { name: "Next image" }))
    expect(shown("p3")).toBeInTheDocument()

    // Esc closes only the viewer, and focus lands on the tile it was showing.
    act(() => dialog.focus())
    await userEvent.keyboard("{Escape}")
    await waitFor(() => expect(queryViewer()).toBeNull())
    expect(gallery()).toBeInTheDocument()
    await waitFor(() => expect(tileFor("p3")).toHaveFocus())
    expect(tileFor("p3")).toHaveAttribute("aria-current", "true")

    // A second Esc closes the gallery, as before.
    await userEvent.keyboard("{Escape}")
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
  })

  it("offers Previous and Next only where there is a picture to go to", async () => {
    render(<Harness items={rows(3)} startOpen />)
    await userEvent.click(tiles()[0]!)
    const dialog = await viewer()
    expect(
      within(dialog).queryByRole("button", { name: "Previous image" })
    ).toBeNull()
    fireEvent.keyDown(dialog, { key: "ArrowRight" })
    fireEvent.keyDown(dialog, { key: "ArrowRight" })
    expect(shown("p2")).toBeInTheDocument()
    expect(
      within(dialog).queryByRole("button", { name: "Next image" })
    ).toBeNull()
    // Right at the very end stays put.
    fireEvent.keyDown(dialog, { key: "ArrowRight" })
    expect(shown("p2")).toBeInTheDocument()
  })

  it("loads the next page when Right passes the last picture loaded", async () => {
    const all = rows(66)
    const onLoadMore = vi.fn(async () => true)
    render(
      <Harness
        items={all.slice(0, 60)}
        olderPage={all.slice(60)}
        onLoadMore={onLoadMore}
        startOpen
      />
    )
    // The grid's end is not in view, so nothing has asked for it yet.
    expect(onLoadMore).not.toHaveBeenCalled()
    await userEvent.click(tileFor("p53"))
    const dialog = await viewer()
    for (let i = 0; i < 6; i++) fireEvent.keyDown(dialog, { key: "ArrowRight" })
    expect(shown("p59")).toBeInTheDocument()
    fireEvent.click(within(dialog).getByRole("button", { name: "Next image" }))
    await waitFor(() => expect(shown("p60")).toBeInTheDocument())
    expect(onLoadMore).toHaveBeenCalled()
    expect(screen.getByTestId("stage")).toHaveTextContent("g60")
  }, 15_000)

  it("keeps the picture it shows in view in the grid behind it", async () => {
    render(<Harness items={rows(60)} startOpen />)
    // jsdom has no layout: a 400 px tall viewport, and a grid that moves as it scrolls.
    Object.defineProperty(viewport(), "clientHeight", {
      configurable: true,
      value: 400,
    })
    Object.defineProperty(viewport(), "scrollTop", {
      configurable: true,
      writable: true,
      value: 0,
    })
    gallery().querySelector<HTMLElement>(
      '[data-slot="gallery-grid"]'
    )!.getBoundingClientRect = () => ({ top: -viewport().scrollTop }) as DOMRect
    const cols = columnsFor(FULLSCREEN_TILE_DEFAULT)
    const stride = FULLSCREEN_TILE_DEFAULT + GAP

    // Row 2's last picture: its tile runs past the bottom of the viewport.
    const lastOfRow2 = `p${3 * cols - 1}`
    await userEvent.click(tileFor(lastOfRow2))
    const dialog = await viewer()
    // Opening it brings its whole row into view: the row's bottom edge at the bottom.
    expect(viewport().scrollTop).toBe(
      2 * stride + FULLSCREEN_TILE_DEFAULT - 400
    )
    // Stepping on to row 3 scrolls just enough to show it.
    fireEvent.keyDown(dialog, { key: "ArrowRight" })
    expect(shown(`p${3 * cols}`)).toBeInTheDocument()
    expect(viewport().scrollTop).toBe(
      3 * stride + FULLSCREEN_TILE_DEFAULT - 400
    )
    // Back to row 2, already in view: the grid stays where it is.
    fireEvent.keyDown(dialog, { key: "ArrowLeft" })
    expect(shown(lastOfRow2)).toBeInTheDocument()
    expect(viewport().scrollTop).toBe(
      3 * stride + FULLSCREEN_TILE_DEFAULT - 400
    )

    act(() => dialog.focus())
    await userEvent.keyboard("{Escape}")
    await waitFor(() => expect(tileFor(lastOfRow2)).toHaveFocus())
  }, 15_000)

  it("Delete moves to the next picture, or the one before at the end, and closes when none is left", async () => {
    const actions = menuActions()
    render(<Harness items={rows(3)} actions={actions} startOpen />)
    await userEvent.click(tiles()[1]!)
    const dialog = await viewer()
    fireEvent.keyDown(dialog, { key: "Delete" })
    expect(actions.onDelete).toHaveBeenLastCalledWith("g1")
    expect(shown("p2")).toBeInTheDocument()
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Delete image" })
    )
    expect(actions.onDelete).toHaveBeenLastCalledWith("g2")
    expect(shown("p0")).toBeInTheDocument()
    fireEvent.keyDown(dialog, { key: "Delete" })
    expect(actions.onDelete).toHaveBeenLastCalledWith("g0")
    await waitFor(() => expect(queryViewer()).toBeNull())
    // The gallery stays, empty now.
    expect(
      within(gallery()).getByText(/Generate something/)
    ).toBeInTheDocument()
  })

  it.each([
    ["Vary", "onVary"],
    ["Edit", "onEdit"],
    ["Inpaint or outpaint", "onInpaint"],
    ["Use as control image", "onUseAsControl"],
    ["Reuse prompt", "onReusePrompt"],
    ["Reuse all settings", "onReuseSettings"],
    ["Image to Prompt", "onImageToPrompt"],
  ] as const)(
    "%s hands the picture to the studio and closes the viewer and the gallery",
    async (name, handler) => {
      const items = rows(3)
      const actions = menuActions()
      render(<Harness items={items} actions={actions} startOpen />)
      await userEvent.click(tiles()[1]!)
      const dialog = await viewer()
      fireEvent.click(within(dialog).getByRole("button", { name }))
      // Edit passes the Blueprint to switch to as well (none here).
      expect(actions[handler].mock.calls[0]?.[0]).toBe(items[1])
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
    }
  )

  it.each([
    ["Copy to clipboard", "onCopy", "g1"],
    ["Save as", "onSaveAs", "g1"],
    ["Show in Explorer", "onReveal", "g1"],
  ] as const)("%s keeps the viewer open", async (name, handler, arg) => {
    const actions = menuActions()
    render(<Harness items={rows(3)} actions={actions} startOpen />)
    await userEvent.click(tiles()[1]!)
    const dialog = await viewer()
    fireEvent.click(within(dialog).getByRole("button", { name }))
    expect(actions[handler]).toHaveBeenCalledWith(arg)
    expect(queryViewer()).toBeInTheDocument()
  })

  it("shows what made the picture only when the page gives it", async () => {
    const { unmount } = render(
      <Harness
        items={rows(3)}
        viewerInfo={(item) => imageInfo(parseGalleryRecipe(item)!, [])}
        startOpen
      />
    )
    await userEvent.click(tiles()[0]!)
    expect(
      within(await viewer()).getByRole("button", { name: "Image info" })
    ).toBeInTheDocument()
    unmount()

    render(<Harness items={rows(3)} startOpen />)
    await userEvent.click(tiles()[0]!)
    expect(
      within(await viewer()).queryByRole("button", { name: "Image info" })
    ).toBeNull()
  })
})
