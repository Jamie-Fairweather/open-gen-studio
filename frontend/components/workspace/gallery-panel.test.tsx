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
