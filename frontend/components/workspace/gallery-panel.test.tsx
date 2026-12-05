/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { GalleryItem } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => `asset://${p}`,
  invoke: vi.fn(),
}))

import { GalleryPanel } from "./gallery-panel"
import { SEARCH_DEBOUNCE_MS } from "./gallery-toolbar"

/** Matches the fallback tile edge (9rem) plus the grid gap, used when jsdom measures 0. */
const ROW_PX = 144 + 8

function rows(count: number, from = 0): GalleryItem[] {
  return Array.from({ length: count }, (_, i) => ({
    id: `g${from + i}`,
    jobId: null,
    path: `g${from + i}.png`,
    thumbnailPath: `thumb-g${from + i}.png`,
    thumbnailRev: 0,
    metadataJson: JSON.stringify({ prompt: `p${from + i}` }),
    createdAt: 0,
    favorite: false,
    category: "image",
  }))
}

const noop = () => {}

function panel(items: GalleryItem[], extra: Record<string, unknown> = {}) {
  return (
    <GalleryPanel
      open
      items={items}
      selectedId={null}
      onSelect={noop}
      onDelete={noop}
      onCopy={noop}
      onReveal={noop}
      onReusePrompt={noop}
      onReuseSettings={noop}
      {...extra}
    />
  )
}

/** Ids of the tiles in the DOM, in order. */
function tileIds(container: HTMLElement) {
  return Array.from(container.querySelectorAll("img"))
    .map((img) => img.getAttribute("src")!.match(/thumb-(g\d+)/)?.[1])
    .filter(Boolean)
}

/** Scroll the rail so row `row` sits at the top (jsdom has no layout, so fake it). */
function scrollToRow(container: HTMLElement, row: number) {
  const viewport = container.querySelector<HTMLElement>(
    '[data-slot="scroll-area-viewport"]'
  )!
  const grid = container.querySelector<HTMLElement>(
    '[data-slot="gallery-grid"]'
  )!
  const top = row * ROW_PX
  Object.defineProperty(viewport, "scrollTop", {
    configurable: true,
    value: top,
  })
  grid.getBoundingClientRect = () => ({ top: -top }) as DOMRect
  act(() => {
    fireEvent.scroll(viewport)
  })
}

describe("GalleryPanel tile images", () => {
  it("loads a new image at a deleted one's path from a new URL, not the cached picture", () => {
    const [deleted] = rows(1)
    const { container, rerender } = render(panel([deleted]))
    const before = container.querySelector("img")!.getAttribute("src")
    rerender(panel([{ ...deleted, id: "g-new" }]))
    const after = container.querySelector("img")!.getAttribute("src")
    expect(after).not.toBe(before)
    expect(after).toBe("asset://thumb-g0.png?v=g-new.0")
  })

  it("reloads a tile whose thumbnail the host wrote again", () => {
    const [item] = rows(1)
    const { container, rerender } = render(panel([item]))
    rerender(panel([{ ...item, thumbnailRev: 1 }]))
    expect(container.querySelector("img")!.getAttribute("src")).toBe(
      "asset://thumb-g0.png?v=g0.1"
    )
  })
})

describe("GalleryPanel virtualisation", () => {
  it("mounts only the rows near the viewport, however many images there are", () => {
    const { container } = render(panel(rows(5000)))
    const ids = tileIds(container)
    expect(ids.length).toBeGreaterThan(0)
    expect(ids.length).toBeLessThan(60)
    expect(ids[0]).toBe("g0")
    // The spacer still spans every row, so the scrollbar is right.
    const grid = container.querySelector<HTMLElement>(
      '[data-slot="gallery-grid"]'
    )!
    expect(grid.style.height).toBe(`${2500 * ROW_PX - 8}px`)
  })

  it("swaps in the rows under the viewport as it scrolls", () => {
    const { container } = render(panel(rows(5000)))
    scrollToRow(container, 1000)
    const ids = tileIds(container)
    expect(ids).toContain("g2000")
    expect(ids).not.toContain("g0")
    expect(ids.length).toBeLessThan(60)
    const inner = container.querySelector<HTMLElement>(
      '[data-slot="gallery-grid"] > div'
    )!
    // Overscan rows above the viewport are drawn too.
    expect(inner.style.transform).toBe(`translateY(${(1000 - 4) * ROW_PX}px)`)
  })

  it("puts the Live tile first and still windows the rest", () => {
    const { container } = render(
      panel(rows(100), {
        showLive: true,
        onSelectLive: noop,
        livePreviewSrc: "/live.png",
      })
    )
    expect(screen.getByLabelText("Follow live preview")).toBeInTheDocument()
    expect(tileIds(container)[0]).toBe("g0")
    scrollToRow(container, 30)
    expect(screen.queryByLabelText("Follow live preview")).toBeNull()
  })

  it("loads older pages as the end comes into view, and keeps going when a page adds nothing here", async () => {
    let calls = 0
    const onLoadMore = vi.fn(async () => {
      calls += 1
      return true
    })
    const { rerender } = render(panel(rows(4), { hasMore: true, onLoadMore }))
    // A page of other-tab images: same items, still more pages.
    await waitFor(() => expect(calls).toBeGreaterThanOrEqual(2))
    rerender(panel(rows(4), { hasMore: false, onLoadMore }))
    const settled = calls
    await new Promise((r) => setTimeout(r, 20))
    expect(calls).toBe(settled)
  })

  it("does not load more while the end is out of view", async () => {
    const onLoadMore = vi.fn(async () => true)
    render(panel(rows(5000), { hasMore: true, onLoadMore }))
    await new Promise((r) => setTimeout(r, 20))
    expect(onLoadMore).not.toHaveBeenCalled()
  })

  it("stops retrying a failed page until the view changes", async () => {
    const onLoadMore = vi.fn(async () => false)
    render(panel(rows(4), { hasMore: true, onLoadMore }))
    await waitFor(() => expect(onLoadMore).toHaveBeenCalledTimes(1))
    await new Promise((r) => setTimeout(r, 20))
    expect(onLoadMore).toHaveBeenCalledTimes(1)
  })

  it("marks the count as partial while older pages remain", () => {
    const { rerender } = render(panel(rows(3), { hasMore: true }))
    expect(screen.getByText("Gallery • 3+")).toBeInTheDocument()
    rerender(panel(rows(3)))
    expect(screen.getByText("Gallery • 3")).toBeInTheDocument()
  })

  it("shows the exact count when the tab's total is known", () => {
    render(panel(rows(3), { hasMore: true, total: 412 }))
    expect(screen.getByText("Gallery • 412")).toBeInTheDocument()
  })
})

/** The main (select) button of every rendered tile, in grid order. */
function tileButtons(container: HTMLElement) {
  return Array.from(
    container.querySelectorAll<HTMLButtonElement>("button[data-cell-index]")
  )
}

describe("GalleryPanel keyboard and focus", () => {
  it("is one Tab stop: the image on stage, and only its actions join it", () => {
    const { container } = render(panel(rows(6), { selectedId: "g3" }))
    const tabbable = tileButtons(container).filter((b) => b.tabIndex === 0)
    expect(tabbable).toHaveLength(1)
    expect(tabbable[0]).toHaveAccessibleName("Image: p3")
    expect(tabbable[0]).toHaveAttribute("aria-current", "true")
    // Other tiles' action buttons stay out of the Tab order.
    const deletes = screen.getAllByRole("button", { name: "Delete" })
    expect(deletes.filter((b) => b.tabIndex !== -1)).toHaveLength(1)
  })

  it("starts the Tab stop on the first tile when nothing is on stage", () => {
    const { container } = render(panel(rows(4)))
    expect(tileButtons(container).map((b) => b.tabIndex)).toEqual([
      0, -1, -1, -1,
    ])
  })

  it("names each tile from its prompt, cut short when long", () => {
    const long = "word ".repeat(40).trim()
    const items = rows(2)
    items[1] = { ...items[1]!, metadataJson: JSON.stringify({ prompt: long }) }
    const { container } = render(panel(items))
    const [first, second] = tileButtons(container)
    expect(first).toHaveAccessibleName("Image: p0")
    const name = second!.getAttribute("aria-label")!
    expect(name.startsWith("Image: word word")).toBe(true)
    expect(name.endsWith("…")).toBe(true)
    expect(name.length).toBeLessThan(100)
  })

  it("moves focus and the stage with the arrow keys, two to a row", () => {
    const onSelect = vi.fn()
    const { container } = render(panel(rows(6), { selectedId: "g0", onSelect }))
    const tiles = () => tileButtons(container)
    act(() => tiles()[0]!.focus())

    fireEvent.keyDown(tiles()[0]!, { key: "ArrowRight" })
    expect(onSelect).toHaveBeenLastCalledWith("g1")
    expect(document.activeElement).toBe(tiles()[1])

    fireEvent.keyDown(tiles()[1]!, { key: "ArrowDown" })
    expect(onSelect).toHaveBeenLastCalledWith("g3")
    expect(document.activeElement).toBe(tiles()[3])

    fireEvent.keyDown(tiles()[3]!, { key: "ArrowLeft" })
    fireEvent.keyDown(tiles()[2]!, { key: "ArrowUp" })
    expect(onSelect).toHaveBeenLastCalledWith("g0")
    expect(document.activeElement).toBe(tiles()[0])
    // The focused tile is the Tab stop now.
    expect(tiles()[0]!.tabIndex).toBe(0)

    // At an edge nothing moves.
    onSelect.mockClear()
    fireEvent.keyDown(tiles()[0]!, { key: "ArrowUp" })
    fireEvent.keyDown(tiles()[0]!, { key: "ArrowLeft" })
    expect(onSelect).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(tiles()[0])
  })

  it("steps from the Live tile to the images, following live only on arrival", () => {
    const onSelect = vi.fn()
    const onSelectLive = vi.fn()
    const { container } = render(
      panel(rows(3), {
        onSelect,
        onSelectLive,
        showLive: true,
        livePreviewSrc: "/live.png",
        followLive: false,
        selectedId: "g0",
      })
    )
    const tiles = () => tileButtons(container)
    act(() => tiles()[1]!.focus())
    fireEvent.keyDown(tiles()[1]!, { key: "ArrowLeft" })
    expect(onSelectLive).toHaveBeenCalledTimes(1)
    expect(document.activeElement).toBe(tiles()[0])
    fireEvent.keyDown(tiles()[0]!, { key: "ArrowRight" })
    expect(onSelect).toHaveBeenLastCalledWith("g0")
    // Delete on Live does nothing: it is not an image yet.
    fireEvent.keyDown(tiles()[0]!, { key: "Delete" })
  })

  it("deletes the focused image with Delete and keeps focus in the grid", () => {
    const onDelete = vi.fn()
    const items = rows(4)
    const { container, rerender } = render(
      panel(items, { selectedId: "g1", onDelete })
    )
    act(() => tileButtons(container)[1]!.focus())
    fireEvent.keyDown(tileButtons(container)[1]!, { key: "Delete" })
    expect(onDelete).toHaveBeenCalledWith("g1")

    // The store hides it at once (Undo comes from the store's toast).
    rerender(
      panel(
        items.filter((x) => x.id !== "g1"),
        { selectedId: "g2", onDelete }
      )
    )
    expect(document.activeElement).toHaveAccessibleName("Image: p2")

    // Backspace too, and the last tile hands focus to the one before it.
    const left = items.filter((x) => x.id !== "g1")
    act(() => tileButtons(container)[2]!.focus())
    fireEvent.keyDown(tileButtons(container)[2]!, { key: "Backspace" })
    expect(onDelete).toHaveBeenLastCalledWith("g3")
    rerender(
      panel(
        left.filter((x) => x.id !== "g3"),
        { selectedId: "g2", onDelete }
      )
    )
    expect(document.activeElement).toHaveAccessibleName("Image: p2")
  })

  it("ignores keys from the action buttons and with modifiers", () => {
    const onSelect = vi.fn()
    const onDelete = vi.fn()
    const { container } = render(
      panel(rows(4), { selectedId: "g0", onSelect, onDelete })
    )
    const copy = screen.getAllByRole("button", {
      name: "Copy to clipboard",
    })[0]!
    fireEvent.keyDown(copy, { key: "ArrowRight" })
    fireEvent.keyDown(copy, { key: "Delete" })
    fireEvent.keyDown(tileButtons(container)[0]!, {
      key: "ArrowRight",
      ctrlKey: true,
    })
    expect(onSelect).not.toHaveBeenCalled()
    expect(onDelete).not.toHaveBeenCalled()
  })
})

describe("GalleryPanel highlight", () => {
  it("highlights the image a finished generate left on stage, though Live is still followed", () => {
    const { container } = render(
      panel(rows(3), { selectedId: "g0", followLive: true, showLive: false })
    )
    expect(tileButtons(container)[0]).toHaveAttribute("aria-current", "true")
  })

  it("highlights Live, not the selected image, while the live preview is on stage", () => {
    const { container } = render(
      panel(rows(3), {
        selectedId: "g0",
        followLive: true,
        showLive: true,
        livePreviewSrc: "/live.png",
        onSelectLive: noop,
      })
    )
    expect(
      screen.getByLabelText("Stop following live preview")
    ).toHaveAttribute("aria-pressed", "true")
    expect(container.querySelector('[aria-current="true"]')).toBeNull()
  })

  it("keeps the image on stage when its tile is clicked again", () => {
    const onSelect = vi.fn()
    const { container } = render(panel(rows(2), { selectedId: "g0", onSelect }))
    fireEvent.click(tileButtons(container)[0]!)
    expect(onSelect).toHaveBeenCalledWith("g0")
    expect(onSelect).not.toHaveBeenCalledWith(null)
  })

  it("has no axe violations, open or closed", async () => {
    const { rerender } = render(panel(rows(6), { selectedId: "g1" }))
    await expectNoAxeViolations()
    rerender(panel(rows(6), { open: false }))
    await expectNoAxeViolations()
  })
})

/** Bulk actions, so the rail offers multi-select. */
function bulk(extra: Record<string, unknown> = {}) {
  return {
    onFavorite: vi.fn(),
    onDeleteMany: vi.fn(),
    onExport: vi.fn(),
    ...extra,
  }
}

const pickBoxes = () =>
  screen.getAllByRole("checkbox", { name: "Select image" })

describe("GalleryPanel multi-select", () => {
  it("has no pick boxes or selection bar without bulk actions", () => {
    render(panel(rows(3)))
    expect(screen.queryByRole("checkbox")).toBeNull()
    expect(screen.queryByRole("toolbar")).toBeNull()
  })

  it("picks with the tile box, then plain clicks pick instead of selecting", () => {
    const onSelect = vi.fn()
    const actions = bulk()
    const { container } = render(panel(rows(4), { onSelect, ...actions }))

    fireEvent.click(pickBoxes()[1]!)
    expect(pickBoxes()[1]).toHaveAttribute("aria-checked", "true")
    expect(screen.getByText("1 selected")).toBeInTheDocument()

    fireEvent.click(tileButtons(container)[3]!)
    expect(onSelect).not.toHaveBeenCalled()
    expect(screen.getByText("2 selected")).toBeInTheDocument()
    // Clicking a picked tile drops it.
    fireEvent.click(tileButtons(container)[3]!)
    expect(screen.getByText("1 selected")).toBeInTheDocument()

    fireEvent.click(screen.getByRole("button", { name: "Done selecting" }))
    expect(screen.queryByRole("toolbar")).toBeNull()
    fireEvent.click(tileButtons(container)[0]!)
    expect(onSelect).toHaveBeenCalledWith("g0")
  })

  it("Ctrl-click picks one more; Shift-click picks the run from the last click", () => {
    const actions = bulk()
    const { container } = render(panel(rows(6), actions))
    const tiles = () => tileButtons(container)

    fireEvent.click(tiles()[1]!, { ctrlKey: true })
    fireEvent.click(tiles()[4]!, { shiftKey: true })
    expect(screen.getByText("4 selected")).toBeInTheDocument()

    fireEvent.click(screen.getByRole("button", { name: "Delete selected" }))
    expect(actions.onDeleteMany).toHaveBeenCalledWith(["g1", "g2", "g3", "g4"])
    // The picks are spent once the delete is sent.
    expect(screen.queryByRole("toolbar")).toBeNull()
  })

  it("Shift-click runs from the image last shown on stage", () => {
    const actions = bulk()
    const onSelect = vi.fn()
    const { container } = render(panel(rows(5), { onSelect, ...actions }))
    fireEvent.click(tileButtons(container)[3]!)
    fireEvent.click(tileButtons(container)[1]!, { shiftKey: true })
    fireEvent.click(screen.getByRole("button", { name: "Export to folder" }))
    expect(actions.onExport).toHaveBeenCalledWith(["g1", "g2", "g3"])
  })

  it("stars every pick, or unstars them when all are favourites", () => {
    const actions = bulk()
    const items = rows(3)
    items[0] = { ...items[0]!, favorite: true }
    const { container } = render(panel(items, actions))
    fireEvent.click(tileButtons(container)[0]!, { ctrlKey: true })
    fireEvent.click(
      screen.getByRole("button", { name: "Remove from favourites" })
    )
    expect(actions.onFavorite).toHaveBeenLastCalledWith(["g0"], false)

    fireEvent.click(tileButtons(container)[1]!, { ctrlKey: true })
    fireEvent.click(screen.getByRole("button", { name: "Add to favourites" }))
    expect(actions.onFavorite).toHaveBeenLastCalledWith(["g0", "g1"], true)
  })

  it("Ctrl+A picks every image, Delete takes them all, Escape clears", () => {
    const actions = bulk()
    const onDelete = vi.fn()
    const { container } = render(panel(rows(3), { onDelete, ...actions }))
    const first = tileButtons(container)[0]!
    act(() => first.focus())

    fireEvent.keyDown(first, { key: "a", ctrlKey: true })
    expect(screen.getByText("3 selected")).toBeInTheDocument()
    fireEvent.keyDown(first, { key: "Escape" })
    expect(screen.queryByRole("toolbar")).toBeNull()

    fireEvent.keyDown(first, { key: "a", metaKey: true })
    fireEvent.keyDown(first, { key: "Delete" })
    expect(actions.onDeleteMany).toHaveBeenCalledWith(["g0", "g1", "g2"])
    expect(onDelete).not.toHaveBeenCalled()
  })

  it("drops picks whose images leave the list", () => {
    const actions = bulk()
    const items = rows(3)
    const { container, rerender } = render(panel(items, actions))
    fireEvent.click(tileButtons(container)[0]!, { ctrlKey: true })
    fireEvent.click(tileButtons(container)[1]!, { ctrlKey: true })
    rerender(panel(items.slice(1), actions))
    expect(screen.getByText("1 selected")).toBeInTheDocument()
  })

  it("stars one image from its tile", () => {
    const actions = bulk()
    const items = rows(2)
    items[1] = { ...items[1]!, favorite: true }
    render(panel(items, actions))
    const stars = screen.getAllByRole("button", { name: "Favourite" })
    expect(stars.map((s) => s.getAttribute("aria-pressed"))).toEqual([
      "false",
      "true",
    ])
    fireEvent.click(stars[0]!)
    expect(actions.onFavorite).toHaveBeenCalledWith(["g0"], true)
    fireEvent.click(stars[1]!)
    expect(actions.onFavorite).toHaveBeenLastCalledWith(["g1"], false)
  })

  it("keeps the tile buttons neutral, not lime", () => {
    // DESIGN.md: lime is for primary actions and selection. A hovered tile shows up to
    // eight buttons; in lime they lit up every tile under the pointer.
    render(panel(rows(1), { ...bulk(), onUpscale: vi.fn() }))
    for (const name of [
      "Copy to clipboard",
      "Upscale or refine",
      "Reuse prompt",
      "Favourite",
    ]) {
      const button = screen.getAllByRole("button", { name })[0]!
      expect(button).not.toHaveClass("bg-primary")
      expect(button).toHaveClass("bg-popover")
    }
  })

  it("offers Upscale on each tile when the rail can upscale", () => {
    const items = rows(2)
    const { rerender } = render(panel(items))
    expect(screen.queryByRole("button", { name: "Upscale or refine" })).toBe(
      null
    )

    const onUpscale = vi.fn()
    rerender(panel(items, { onUpscale }))
    const buttons = screen.getAllByRole("button", { name: "Upscale or refine" })
    expect(buttons).toHaveLength(2)
    fireEvent.click(buttons[1]!)
    expect(onUpscale).toHaveBeenCalledWith(items[1])
  })

  it("offers Remove background on each tile when the rail can remove it", () => {
    const items = rows(2)
    const { rerender } = render(panel(items))
    expect(screen.queryByRole("button", { name: "Remove background" })).toBe(
      null
    )

    const onRemoveBackground = vi.fn()
    rerender(panel(items, { onRemoveBackground }))
    const buttons = screen.getAllByRole("button", { name: "Remove background" })
    expect(buttons).toHaveLength(2)
    expect(buttons[0]).toHaveClass("bg-popover")
    fireEvent.click(buttons[0]!)
    expect(onRemoveBackground).toHaveBeenCalledWith(items[0])
  })

  it("offers Vary on each tile when the rail can vary", () => {
    const items = rows(2)
    const { rerender } = render(panel(items))
    expect(screen.queryByRole("button", { name: "Vary" })).toBe(null)

    const onVary = vi.fn()
    rerender(panel(items, { onVary }))
    const buttons = screen.getAllByRole("button", { name: "Vary" })
    expect(buttons).toHaveLength(2)
    fireEvent.click(buttons[0]!)
    expect(onVary).toHaveBeenCalledWith(items[0])
  })

  it("offers Use as control image on each tile when the rail can steer", () => {
    const items = rows(2)
    const { rerender } = render(panel(items))
    expect(screen.queryByRole("button", { name: "Use as control image" })).toBe(
      null
    )

    const onUseAsControl = vi.fn()
    rerender(panel(items, { onUseAsControl }))
    const buttons = screen.getAllByRole("button", {
      name: "Use as control image",
    })
    expect(buttons).toHaveLength(2)
    fireEvent.click(buttons[1]!)
    expect(onUseAsControl).toHaveBeenCalledWith(items[1])
  })
})

describe("GalleryPanel search and filters", () => {
  it("searches once typing pauses, and Enter searches at once", () => {
    vi.useFakeTimers()
    try {
      const onFilterChange = vi.fn()
      render(
        panel(rows(2), { onFilterChange, filter: { favoritesOnly: true } })
      )
      const box = screen.getByRole("searchbox", { name: "Search prompts" })
      fireEvent.change(box, { target: { value: "ca" } })
      fireEvent.change(box, { target: { value: "cat" } })
      expect(onFilterChange).not.toHaveBeenCalled()
      act(() => {
        vi.advanceTimersByTime(SEARCH_DEBOUNCE_MS)
      })
      // One search, keeping the other filters.
      expect(onFilterChange).toHaveBeenCalledTimes(1)
      expect(onFilterChange).toHaveBeenCalledWith({
        favoritesOnly: true,
        query: "cat",
      })

      fireEvent.change(box, { target: { value: "dog" } })
      fireEvent.keyDown(box, { key: "Enter" })
      expect(onFilterChange).toHaveBeenLastCalledWith({
        favoritesOnly: true,
        query: "dog",
      })
    } finally {
      vi.useRealTimers()
    }
  })

  it("empties the search box when the filters are cleared, without searching again", () => {
    vi.useFakeTimers()
    try {
      const onFilterChange = vi.fn()
      const { rerender } = render(
        panel([], { onFilterChange, filter: { query: "zzz" } })
      )
      const box = screen.getByRole("searchbox", { name: "Search prompts" })
      expect(box).toHaveValue("zzz")
      // "Clear filters" in the empty state goes straight to the store.
      rerender(panel([], { onFilterChange, filter: {} }))
      expect(box).toHaveValue("")
      act(() => {
        vi.advanceTimersByTime(SEARCH_DEBOUNCE_MS * 2)
      })
      expect(onFilterChange).not.toHaveBeenCalled()
    } finally {
      vi.useRealTimers()
    }
  })

  it("toggles favourites only", () => {
    const onFilterChange = vi.fn()
    render(panel(rows(2), { onFilterChange }))
    fireEvent.click(screen.getByRole("button", { name: "Favourites only" }))
    expect(onFilterChange).toHaveBeenCalledWith({ favoritesOnly: true })
  })

  it("says when nothing matches and clears every filter", () => {
    const onFilterChange = vi.fn()
    render(panel([], { onFilterChange, filter: { query: "zzz" } }))
    expect(screen.getByText("No images match.")).toBeInTheDocument()
    const clears = screen.getAllByRole("button", { name: "Clear filters" })
    fireEvent.click(clears.at(-1)!)
    expect(onFilterChange).toHaveBeenCalledWith({})
  })

  it("shows the plain empty shelf when nothing is filtered", () => {
    render(panel([], { onFilterChange: vi.fn() }))
    expect(screen.getByText(/Generate something/)).toBeInTheDocument()
    expect(screen.queryByRole("button", { name: "Clear filters" })).toBeNull()
  })

  it("loads the gallery's Blueprints for this tab when the menu opens", async () => {
    const onFilterChange = vi.fn()
    const loadBlueprints = vi.fn(async () => [
      { id: "flux", name: "Flux", category: "image", count: 3 },
      { id: "wan", name: "Wan", category: "video", count: 1 },
    ])
    const user = userEvent.setup()
    render(
      panel(rows(2), { onFilterChange, loadBlueprints, category: "image" })
    )
    await user.click(
      screen.getByRole("combobox", { name: "Filter by Blueprint" })
    )
    await waitFor(() => expect(loadBlueprints).toHaveBeenCalled())
    const option = await screen.findByRole("option", { name: "Flux (3)" })
    expect(screen.queryByRole("option", { name: "Wan (1)" })).toBeNull()
    await user.click(option)
    expect(onFilterChange).toHaveBeenCalledWith({ blueprintId: "flux" })
  })

  it("filters by a date range from the menu", async () => {
    const user = userEvent.setup()
    const onFilterChange = vi.fn()
    render(panel(rows(2), { onFilterChange }))
    await user.click(screen.getByRole("combobox", { name: "Filter by date" }))
    await user.click(await screen.findByRole("option", { name: "Today" }))
    const midnight = new Date()
    midnight.setHours(0, 0, 0, 0)
    expect(onFilterChange).toHaveBeenCalledWith({
      range: "today",
      since: midnight.getTime() / 1000,
      until: null,
    })
  })
})

describe("GalleryPanel save as and drag-out", () => {
  /** Fire `dragstart` on a tile; returns whether the webview's own drag was cancelled. */
  function dragTile(tile: HTMLElement) {
    const drag = new Event("dragstart", { bubbles: true, cancelable: true })
    act(() => {
      tile.dispatchEvent(drag)
    })
    return drag.defaultPrevented
  }

  it("saves one image from its tile", () => {
    const onSaveAs = vi.fn()
    render(panel(rows(2), { onSaveAs }))
    fireEvent.click(screen.getAllByRole("button", { name: "Save as" })[1]!)
    expect(onSaveAs).toHaveBeenCalledWith("g1")
  })

  it("has no Save as button without the action", () => {
    render(panel(rows(2)))
    expect(screen.queryByRole("button", { name: "Save as" })).toBeNull()
  })

  it("drags a tile out alone, cancelling the webview's own drag", () => {
    const onDragOut = vi.fn()
    const { container } = render(panel(rows(3), { onDragOut }))
    const tile = tileButtons(container)[2]!
    expect(tile).toHaveAttribute("draggable", "true")
    expect(dragTile(tile)).toBe(true)
    expect(onDragOut).toHaveBeenCalledWith(["g2"])
  })

  it("drags every pick along when a picked tile is dragged", () => {
    const onDragOut = vi.fn()
    const { container } = render(panel(rows(4), bulk({ onDragOut })))
    fireEvent.click(tileButtons(container)[3]!, { ctrlKey: true })
    fireEvent.click(tileButtons(container)[1]!, { ctrlKey: true })

    dragTile(tileButtons(container)[3]!)
    expect(onDragOut).toHaveBeenLastCalledWith(["g1", "g3"])
    // A tile outside the picks still goes alone.
    dragTile(tileButtons(container)[0]!)
    expect(onDragOut).toHaveBeenLastCalledWith(["g0"])
  })

  it("tiles are not draggable without drag-out", () => {
    const { container } = render(panel(rows(2)))
    const tile = tileButtons(container)[0]!
    expect(tile).not.toHaveAttribute("draggable")
    expect(dragTile(tile)).toBe(false)
  })
})
