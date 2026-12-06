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

  it("tags a picture Chat mode made, and says so in its name", () => {
    const [plain, fromChat] = rows(2)
    const chatItem: GalleryItem = {
      ...fromChat!,
      metadataJson: JSON.stringify({
        prompt: "p1",
        chat: { threadId: "t", messageId: "m" },
      }),
    }
    const { container } = render(panel([plain!, chatItem]))
    const tags = container.querySelectorAll('[data-slot="from-chat-tag"]')
    expect(tags).toHaveLength(1)
    expect(tags[0]).toHaveTextContent("From chat")
    const [plainTile, chatTile] = tileButtons(container)
    expect(chatTile!.parentElement).toContainElement(tags[0] as HTMLElement)
    expect(chatTile).toHaveAccessibleName("Image: p1 (from chat)")
    expect(plainTile).toHaveAccessibleName("Image: p0")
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

describe("GalleryPanel title row", () => {
  it("opens the full-screen gallery from the button before the title; Reveal stays after it", async () => {
    const onOpenFullscreen = vi.fn()
    render(panel(rows(3), { onOpenFullscreen }))
    const open = screen.getByRole("button", {
      name: "Open full-screen gallery",
    })
    expect(open).toHaveAttribute("aria-keyshortcuts", "Control+Shift+G")
    const title = screen.getByText("Gallery • 3")
    const reveal = screen.getByRole("button", { name: "Reveal in Explorer" })
    // Reading order: open, title, reveal.
    expect(
      open.compareDocumentPosition(title) & Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy()
    expect(
      title.compareDocumentPosition(reveal) & Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy()
    await userEvent.click(open)
    expect(onOpenFullscreen).toHaveBeenCalledTimes(1)
  })

  it("has no full-screen button when nothing opens one", () => {
    render(panel(rows(3)))
    expect(
      screen.queryByRole("button", { name: "Open full-screen gallery" })
    ).toBeNull()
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
    const more = screen.getAllByRole("button", { name: "More actions" })[0]!
    fireEvent.keyDown(more, { key: "ArrowRight" })
    fireEvent.keyDown(more, { key: "Delete" })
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
    // The pick circles show only in select mode, or once something is picked.
    expect(screen.queryByRole("checkbox")).toBeNull()
    fireEvent.click(tileButtons(container)[2]!, { ctrlKey: true })
    expect(pickBoxes()).toHaveLength(4)
    expect(pickBoxes()[2]).toHaveAttribute("aria-checked", "true")
    // Unpicking the last one leaves select mode.
    fireEvent.click(pickBoxes()[2]!)
    expect(screen.queryByRole("checkbox")).toBeNull()

    fireEvent.click(tileButtons(container)[1]!, { ctrlKey: true })
    fireEvent.click(pickBoxes()[0]!)
    fireEvent.click(pickBoxes()[0]!)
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
    // DESIGN.md: lime is for primary actions and selection; in lime the hover
    // buttons lit up every tile under the pointer.
    render(panel(rows(1), { ...bulk(), onUpscale: vi.fn() }))
    for (const name of ["More actions", "Favourite"]) {
      const button = screen.getAllByRole("button", { name })[0]!
      expect(button).not.toHaveClass("bg-primary")
      expect(button).toHaveClass("bg-popover")
    }
  })
})

/** Every optional menu action, as mocks. */
function menuActions(extra: Record<string, unknown> = {}) {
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
    onInstallEditBlueprint: vi.fn(),
    ...extra,
  }
}

/** The tile (its outer box) whose main button is `button`. */
const tileOf = (button: HTMLElement) => button.parentElement!

/** Open tile `index`'s ⋯ menu and return the menu. */
async function openMenu(index: number) {
  await userEvent.click(
    screen.getAllByRole("button", { name: "More actions" })[index]!
  )
  return screen.findByRole("menu")
}

/** The names of a menu's items, in order. */
function itemNames(menu: HTMLElement) {
  return within(menu)
    .getAllByRole("menuitem")
    .map((item) => item.textContent)
}

describe("GalleryPanel tile menu", () => {
  it("shows only Favourite, Delete and ⋯ on a tile; the picture takes the rest", () => {
    const { container } = render(
      panel(rows(2), { ...bulk(), ...menuActions() })
    )
    const tile = tileOf(tileButtons(container)[0]!)
    const names = within(tile)
      .getAllByRole("button")
      .map((b) => b.getAttribute("aria-label"))
    expect(names).toEqual(["Image: p0", "Favourite", "Delete", "More actions"])
    expect(within(tile).queryByRole("checkbox")).toBeNull()
  })

  it("lists the actions in Create, Prompt and File groups, with Delete last", async () => {
    render(panel(rows(2), menuActions()))
    const menu = await openMenu(1)
    expect(
      within(menu)
        .getAllByRole("group")
        .map((g) => g.firstElementChild?.textContent)
    ).toEqual(["Create", "Prompt", "File"])
    expect(itemNames(menu)).toEqual([
      "Vary",
      "Edit",
      "Inpaint",
      "Upscale or refine",
      "Remove background",
      "Use as control image",
      "Reuse prompt",
      "Reuse all settings",
      "Image to Prompt",
      "Copy to clipboard",
      "Save as…",
      "Show in Explorer",
      "Delete",
    ])
  })

  it.each([
    ["Vary", "onVary", "item"],
    ["Edit", "onEdit", "item"],
    ["Inpaint", "onInpaint", "item"],
    ["Upscale or refine", "onUpscale", "item"],
    ["Remove background", "onRemoveBackground", "item"],
    ["Use as control image", "onUseAsControl", "item"],
    ["Reuse prompt", "onReusePrompt", "item"],
    ["Reuse all settings", "onReuseSettings", "item"],
    ["Image to Prompt", "onImageToPrompt", "item"],
    ["Copy to clipboard", "onCopy", "id"],
    ["Save as…", "onSaveAs", "id"],
    ["Show in Explorer", "onReveal", "id"],
    ["Delete", "onDelete", "id"],
  ] as const)(
    "%s calls %s for that tile's image",
    async (name, handler, arg) => {
      const items = rows(2)
      const actions = menuActions()
      render(panel(items, actions))
      const menu = await openMenu(1)
      await userEvent.click(within(menu).getByRole("menuitem", { name }))
      expect(actions[handler]).toHaveBeenCalledTimes(1)
      expect(actions[handler]).toHaveBeenCalledWith(
        arg === "item" ? items[1] : "g1"
      )
      await waitFor(() => expect(screen.queryByRole("menu")).toBeNull())
    }
  )

  it("leaves out what the rail doesn't offer, and reuse without a recipe", async () => {
    const [plain] = rows(1)
    render(panel([{ ...plain!, metadataJson: "" }]))
    const menu = await openMenu(0)
    expect(itemNames(menu)).toEqual([
      "Copy to clipboard",
      "Show in Explorer",
      "Delete",
    ])
  })

  it("opens the same menu with a right-click on the tile", async () => {
    const actions = menuActions()
    const { container } = render(panel(rows(2), actions))
    const shown = fireEvent.contextMenu(tileButtons(container)[1]!, {
      clientX: 40,
      clientY: 50,
    })
    // The webview's own menu doesn't show.
    expect(shown).toBe(false)
    const menu = await screen.findByRole("menu")
    await userEvent.click(within(menu).getByRole("menuitem", { name: "Vary" }))
    expect(actions.onVary).toHaveBeenCalledWith(
      expect.objectContaining({ id: "g1" })
    )
  })

  it.each([
    ["Shift+F10", { key: "F10", shiftKey: true }],
    ["the Menu key", { key: "ContextMenu" }],
  ])("opens from the keyboard with %s on a focused tile", async (_, key) => {
    const onSelect = vi.fn()
    const { container } = render(panel(rows(2), { onSelect }))
    const tile = tileButtons(container)[0]!
    expect(tile).toHaveAttribute("aria-keyshortcuts", "Delete Shift+F10")
    tile.focus()
    fireEvent.keyDown(tile, key)
    const menu = await screen.findByRole("menu")
    expect(within(menu).getByRole("menuitem", { name: "Delete" })).toBeVisible()
    // The arrow keys move through the menu, not the grid.
    expect(onSelect).not.toHaveBeenCalled()
    await userEvent.keyboard("{Escape}")
    await waitFor(() => expect(screen.queryByRole("menu")).toBeNull())
  })

  it("greys out Inpaint and Use as control image where the Blueprint can't, saying why", async () => {
    const actions = menuActions({
      imageActions: {
        canEdit: true,
        editBlueprints: [],
        canInpaint: false,
        canUseAsControl: false,
      },
    })
    render(panel(rows(1), actions))
    const menu = await openMenu(0)
    const inpaint = within(menu).getByRole("menuitem", { name: /Inpaint/ })
    expect(inpaint).toHaveAttribute("aria-disabled", "true")
    expect(inpaint).toHaveTextContent("can't inpaint")
    const control = within(menu).getByRole("menuitem", {
      name: /Use as control image/,
    })
    expect(control).toHaveAttribute("aria-disabled", "true")
    expect(control).toHaveTextContent("takes no control image")
    await userEvent.click(inpaint)
    expect(actions.onInpaint).not.toHaveBeenCalled()
  })

  it("offers the installed edit Blueprints when this one can't edit", async () => {
    const items = rows(1)
    const actions = menuActions({
      imageActions: {
        canEdit: false,
        editBlueprints: [
          { id: "klein", name: "FLUX.2 klein 4B" },
          { id: "qwen-edit", name: "Qwen-Image-Edit-2511" },
        ],
        canInpaint: true,
        canUseAsControl: true,
      },
    })
    render(panel(items, actions))
    const menu = await openMenu(0)
    await userEvent.click(within(menu).getByRole("menuitem", { name: "Edit" }))
    const sub = await screen.findByRole("menuitem", {
      name: "Qwen-Image-Edit-2511",
    })
    expect(screen.getByText("Edit with")).toBeInTheDocument()
    await userEvent.click(sub)
    expect(actions.onEdit).toHaveBeenCalledWith(items[0], "qwen-edit")
  })

  it("says none can edit, with a way to install one", async () => {
    const actions = menuActions({
      imageActions: {
        canEdit: false,
        editBlueprints: [],
        canInpaint: true,
        canUseAsControl: true,
      },
    })
    render(panel(rows(1), actions))
    const menu = await openMenu(0)
    await userEvent.click(within(menu).getByRole("menuitem", { name: "Edit" }))
    expect(
      await screen.findByText(/No installed Blueprint can edit/)
    ).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("menuitem", { name: "Install one…" })
    )
    expect(actions.onInstallEditBlueprint).toHaveBeenCalled()
    expect(actions.onEdit).not.toHaveBeenCalled()
  })

  it("opens the viewer on a double-click, with the image on stage", () => {
    const onSelect = vi.fn()
    const onOpenViewer = vi.fn()
    const { container } = render(
      panel(rows(2), { onSelect, onOpenViewer, ...bulk() })
    )
    fireEvent.doubleClick(tileButtons(container)[1]!)
    expect(onSelect).toHaveBeenLastCalledWith("g1")
    expect(onOpenViewer).toHaveBeenCalledTimes(1)
    // While picking, a double-click doesn't open it.
    fireEvent.click(tileButtons(container)[0]!, { ctrlKey: true })
    fireEvent.doubleClick(tileButtons(container)[1]!)
    expect(onOpenViewer).toHaveBeenCalledTimes(1)
  })

  it("has no axe violations with the menu open", async () => {
    render(panel(rows(2), menuActions()))
    await openMenu(0)
    await expectNoAxeViolations()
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

  it("shows every image by default, and shows or hides chat pictures from the menu", async () => {
    const user = userEvent.setup()
    const onFilterChange = vi.fn()
    const { rerender } = render(panel(rows(2), { onFilterChange }))
    const trigger = screen.getByRole("button", { name: "From chat filter" })
    expect(trigger).not.toHaveAttribute("data-pressed")

    await user.click(trigger)
    const all = await screen.findByRole("menuitemradio", { name: "All images" })
    expect(all).toHaveAttribute("aria-checked", "true")
    await user.click(screen.getByRole("menuitemradio", { name: "From chat" }))
    expect(onFilterChange).toHaveBeenLastCalledWith({ chat: "only" })

    // While it narrows, the button looks pressed and Clear filters offers itself.
    rerender(panel(rows(2), { onFilterChange, filter: { chat: "only" } }))
    expect(trigger).toHaveAttribute("data-pressed")
    expect(
      screen.getByRole("button", { name: "Clear filters" })
    ).toBeInTheDocument()
    await user.click(trigger)
    await user.click(
      await screen.findByRole("menuitemradio", { name: "Not from chat" })
    )
    expect(onFilterChange).toHaveBeenLastCalledWith({ chat: "hide" })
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

describe("GalleryPanel drag-out", () => {
  /** Fire `dragstart` on a tile; returns whether the webview's own drag was cancelled. */
  function dragTile(tile: HTMLElement) {
    const drag = new Event("dragstart", { bubbles: true, cancelable: true })
    act(() => {
      tile.dispatchEvent(drag)
    })
    return drag.defaultPrevented
  }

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
