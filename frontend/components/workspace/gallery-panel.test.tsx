/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react"
import type { GalleryItem } from "@/lib/host"

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => `asset://${p}`,
  invoke: vi.fn(),
}))

import { GalleryPanel } from "./gallery-panel"

/** Matches the fallback tile edge (9rem) plus the grid gap, used when jsdom measures 0. */
const ROW_PX = 144 + 8

function rows(count: number, from = 0): GalleryItem[] {
  return Array.from({ length: count }, (_, i) => ({
    id: `g${from + i}`,
    jobId: null,
    path: `g${from + i}.png`,
    thumbnailPath: `thumb-g${from + i}.png`,
    metadataJson: JSON.stringify({ prompt: `p${from + i}` }),
    createdAt: 0,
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
})
