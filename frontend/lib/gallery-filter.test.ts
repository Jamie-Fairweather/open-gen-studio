import { describe, expect, it } from "vitest"
import {
  GALLERY_DATE_RANGES,
  NO_GALLERY_FILTER,
  isGalleryFiltered,
  rangeSince,
  toHostFilter,
  withDateRange,
} from "./gallery-filter"

/** Local midnight `daysBack` days before 15 Mar 2026, in unix seconds. */
const midnight = (daysBack: number) =>
  new Date(2026, 2, 15 - daysBack).getTime() / 1000

describe("gallery filter", () => {
  it("tells which filters narrow the gallery", () => {
    expect(isGalleryFiltered(NO_GALLERY_FILTER)).toBe(false)
    expect(isGalleryFiltered({ query: " " })).toBe(false)
    expect(isGalleryFiltered({ range: "any", since: null })).toBe(false)
    expect(isGalleryFiltered({ query: "a" })).toBe(true)
    expect(isGalleryFiltered({ blueprintId: "flux" })).toBe(true)
    expect(isGalleryFiltered({ since: 0 })).toBe(true)
    expect(isGalleryFiltered({ until: 5 })).toBe(true)
    expect(isGalleryFiltered({ favoritesOnly: true })).toBe(true)
  })

  it("sends the host one tab's trimmed filter, without the menu's date choice", () => {
    expect(toHostFilter(NO_GALLERY_FILTER, "image")).toEqual({
      category: "image",
      query: null,
      blueprintId: null,
      since: null,
      until: null,
      favoritesOnly: false,
    })
    expect(toHostFilter({ query: "  " }, "video")).toMatchObject({
      category: "video",
      query: null,
    })
    expect(
      toHostFilter(
        {
          query: " red car ",
          blueprintId: "",
          range: "week",
          since: 100,
          favoritesOnly: true,
        },
        "audio"
      )
    ).toEqual({
      category: "audio",
      query: "red car",
      blueprintId: null,
      since: 100,
      until: null,
      favoritesOnly: true,
    })
  })

  it("starts each date choice at local midnight", () => {
    const now = new Date(2026, 2, 15, 18, 30)
    expect(rangeSince("any", now)).toBeNull()
    expect(rangeSince("today", now)).toBe(midnight(0))
    expect(rangeSince("week", now)).toBe(midnight(6))
    expect(rangeSince("month", now)).toBe(midnight(29))
    expect(rangeSince("year", now)).toBe(midnight(364))
    // Every menu choice has a start (or none, for Any time).
    for (const { value, days } of GALLERY_DATE_RANGES) {
      expect(rangeSince(value, now) === null).toBe(days === null)
    }
  })

  it("keeps the rest of the view when the date changes", () => {
    const now = new Date(2026, 2, 15, 9)
    const view = withDateRange(
      { query: "cat", until: 5, favoritesOnly: true },
      "today",
      now
    )
    expect(view).toEqual({
      query: "cat",
      favoritesOnly: true,
      range: "today",
      since: midnight(0),
      until: null,
    })
    expect(withDateRange(view, "any", now)).toMatchObject({
      range: "any",
      since: null,
    })
  })
})
