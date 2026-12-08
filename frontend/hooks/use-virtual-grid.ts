"use client"

import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react"

/** Tile edge used until the grid can be measured (first paint, tests): 9rem. */
const FALLBACK_TILE = 144
/** Viewport height used when there is no scroll container to measure. */
const FALLBACK_VIEWPORT = 900
/** Grid width used until it can be measured, for a grid whose columns follow it. */
const FALLBACK_WIDTH = 1280

type VisibleRows = {
  /** First row inside the viewport (may pass the last row while a list shrinks). */
  first: number
  /** Row just past the viewport. */
  last: number
  /** Measured tile edge in px. */
  tile: number
  /** Columns the grid has at its measured width. */
  columns: number
}

type VirtualGridOptions = {
  /** Cells in the grid. */
  count: number
  /**
   * A fixed column count. Without it, the grid fits as many `tileSize` columns as
   * its width holds (at least one), and tiles stretch to fill the row.
   */
  columns?: number
  /** Smallest tile edge in px when the columns follow the width. */
  tileSize?: number
  /** Gap between cells in px, both ways (match the grid's gap). */
  gap: number
  /** Rows rendered past each edge of the viewport. */
  overscan?: number
}

/** Which cells of a square-celled grid to render, and where to put them. */
export type VirtualGrid = {
  /** Pass as `ref` on the full-height grid box (inside the scroll container). */
  attach: (el: HTMLDivElement | null) => void
  /** Columns the grid has now (the fixed count, or what its width fits). */
  columns: number
  /** First cell to render. */
  start: number
  /** Cell just past the last one to render. */
  end: number
  /** First cell in the viewport (rendering starts a few rows above it). */
  firstVisible: number
  /** Distance from the grid top to the first rendered row, in px. */
  offsetTop: number
  /** Height of the whole grid, so the scrollbar matches every cell. */
  height: number
  /** True when the rendered rows reach the last row: time to load more cells. */
  nearEnd: boolean
  /**
   * Scroll the least needed to bring cell `index` fully into view (nothing when it
   * already is). Its row then renders, as on any scroll.
   */
  scrollToCell: (index: number) => void
}

/** The scroll container a grid sits in: the coss ScrollArea viewport, else the nearest scroller. */
function scrollParent(el: HTMLElement): HTMLElement | null {
  const area = el.closest<HTMLElement>('[data-slot="scroll-area-viewport"]')
  if (area) return area
  for (let p = el.parentElement; p; p = p.parentElement) {
    const { overflowY } = getComputedStyle(p)
    if (overflowY === "auto" || overflowY === "scroll") return p
  }
  return null
}

/** Columns of at least `tile` px (plus gaps) that fit in `width`; at least one. */
function fitColumns(width: number, tile: number, gap: number): number {
  return Math.max(1, Math.floor((width + gap) / (tile + gap)))
}

/**
 * Window a grid of square cells (width split into columns, rows `gap` apart) so only
 * the rows near the viewport mount. Thousands of cells cost a few dozen elements, and
 * scrolling re-renders only when the visible row range changes. When the column count
 * changes (a resize, a new tile size), the first image in view stays at the top.
 */
export function useVirtualGrid({
  count,
  columns: fixedColumns,
  tileSize = FALLBACK_TILE,
  gap,
  overscan = 4,
}: VirtualGridOptions): VirtualGrid {
  // State, not a ref: the grid may mount later (after an empty state), and the
  // listeners must attach to that element when it does.
  const [el, setEl] = useState<HTMLDivElement | null>(null)
  const [rows, setRows] = useState<VisibleRows>(() => {
    const tile = fixedColumns ? FALLBACK_TILE : tileSize
    return {
      first: 0,
      last: Math.ceil(FALLBACK_VIEWPORT / (tile + gap)),
      tile,
      columns: fixedColumns ?? fitColumns(FALLBACK_WIDTH, tileSize, gap),
    }
  })
  // The first cell in view at the last measure: kept at the top when the columns change.
  const anchor = useRef<{ cell: number; columns: number } | null>(null)
  // Where to scroll after the next render, to keep that cell at the top.
  const restoreTo = useRef<{ viewport: HTMLElement; top: number } | null>(null)
  // The last measure, for `scrollToCell` (so it keeps one identity across scrolls).
  const rowsRef = useRef(rows)
  useEffect(() => {
    rowsRef.current = rows
  }, [rows])

  useLayoutEffect(() => {
    const restore = restoreTo.current
    if (!restore) return
    restoreTo.current = null
    restore.viewport.scrollTop = restore.top
  }, [rows])

  useEffect(() => {
    if (!el) return
    const viewport = scrollParent(el)
    const measure = () => {
      const width = el.clientWidth
      const columns =
        fixedColumns ??
        fitColumns(width > 0 ? width : FALLBACK_WIDTH, tileSize, gap)
      const tile =
        width > 0
          ? (width - gap * (columns - 1)) / columns
          : fixedColumns
            ? FALLBACK_TILE
            : tileSize
      const stride = tile + gap
      const viewHeight =
        viewport?.clientHeight || window.innerHeight || FALLBACK_VIEWPORT
      // Grid top within the scrolled content (headers or padding may sit above it).
      const gridTop = viewport
        ? el.getBoundingClientRect().top -
          viewport.getBoundingClientRect().top +
          viewport.scrollTop
        : 0
      const before = anchor.current
      let seen = (viewport?.scrollTop ?? 0) - gridTop
      if (viewport && before && before.columns !== columns && before.cell > 0) {
        // Scroll there once the grid has its new height (it may grow past the old one).
        seen = Math.floor(before.cell / columns) * stride
        restoreTo.current = { viewport, top: gridTop + seen }
      }
      const first = Math.max(0, Math.floor(seen / stride))
      const last = Math.max(first + 1, Math.ceil((seen + viewHeight) / stride))
      anchor.current = { cell: first * columns, columns }
      setRows((prev) =>
        prev.first === first &&
        prev.last === last &&
        prev.tile === tile &&
        prev.columns === columns
          ? prev
          : { first, last, tile, columns }
      )
    }
    measure()
    viewport?.addEventListener("scroll", measure, { passive: true })
    // The grid's own size changes with the rail width and with the cell count.
    const ro =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure)
    ro?.observe(el)
    if (viewport) ro?.observe(viewport)
    return () => {
      viewport?.removeEventListener("scroll", measure)
      ro?.disconnect()
    }
  }, [el, fixedColumns, tileSize, gap])

  const scrollToCell = useCallback(
    (index: number) => {
      const viewport = el ? scrollParent(el) : null
      // Nothing laid out yet (or no scroller): there is nowhere to scroll to.
      if (!el || !viewport || viewport.clientHeight === 0 || index < 0) return
      const { tile, columns } = rowsRef.current
      const gridTop =
        el.getBoundingClientRect().top -
        viewport.getBoundingClientRect().top +
        viewport.scrollTop
      const top = gridTop + Math.floor(index / columns) * (tile + gap)
      const bottom = top + tile
      if (top < viewport.scrollTop) viewport.scrollTop = top
      else if (bottom > viewport.scrollTop + viewport.clientHeight)
        viewport.scrollTop = bottom - viewport.clientHeight
    },
    [el, gap]
  )

  const { columns } = rows
  const rowCount = Math.ceil(count / columns)
  const stride = rows.tile + gap
  const startRow = Math.min(Math.max(0, rows.first - overscan), rowCount)
  const endRow = Math.min(rows.last + overscan, rowCount)
  return {
    attach: setEl,
    columns,
    start: startRow * columns,
    end: Math.min(endRow * columns, count),
    firstVisible: Math.min(rows.first * columns, Math.max(count - 1, 0)),
    offsetTop: startRow * stride,
    height: rowCount > 0 ? rowCount * stride - gap : 0,
    nearEnd: endRow >= rowCount,
    scrollToCell,
  }
}
