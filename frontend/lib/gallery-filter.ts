import type {
  GalleryChatFilter,
  GalleryFilter,
  MediaCategory,
} from "@/lib/host"

/** The gallery's date choices; each one means "saved on or after the start of that day". */
export type GalleryDateRange = "any" | "today" | "week" | "month" | "year"

/** Date choices in menu order, with how many days back each one reaches (today counts). */
export const GALLERY_DATE_RANGES: ReadonlyArray<{
  value: GalleryDateRange
  label: string
  days: number | null
}> = [
  { value: "any", label: "Any time", days: null },
  { value: "today", label: "Today", days: 1 },
  { value: "week", label: "Past 7 days", days: 7 },
  { value: "month", label: "Past 30 days", days: 30 },
  { value: "year", label: "Past year", days: 365 },
]

/** The "From chat" filter's choices in menu order. "All" (the default) narrows nothing. */
export const GALLERY_CHAT_FILTERS: ReadonlyArray<{
  value: GalleryChatFilter
  label: string
}> = [
  { value: "all", label: "All images" },
  { value: "only", label: "From chat" },
  { value: "hide", label: "Not from chat" },
]

/**
 * What the gallery rail is narrowed to. The host filter (`GalleryFilter`) plus the date
 * choice it came from, since `since` alone can't say which menu item is picked.
 */
export type GalleryView = GalleryFilter & { range?: GalleryDateRange }

/** The whole gallery, nothing narrowed: what startup loads. */
export const NO_GALLERY_FILTER: GalleryView = Object.freeze({})

/** True when `view` narrows the gallery at all (blank search text does not). */
export function isGalleryFiltered(view: GalleryView): boolean {
  return Boolean(
    view.query?.trim() ||
    view.blueprintId ||
    view.since != null ||
    view.until != null ||
    view.favoritesOnly ||
    chatChoice(view) !== null
  )
}

/** The "From chat" choice that narrows the gallery, or null for "All" (or none). */
function chatChoice(view: GalleryView): GalleryChatFilter | null {
  return view.chat && view.chat !== "all" ? view.chat : null
}

/** What `list_gallery` is sent for one tab's rows under `view`. */
export function toHostFilter(
  view: GalleryView,
  category: MediaCategory
): GalleryFilter {
  const query = view.query?.trim()
  return {
    category,
    query: query || null,
    blueprintId: view.blueprintId || null,
    since: view.since ?? null,
    until: view.until ?? null,
    favoritesOnly: Boolean(view.favoritesOnly),
    chat: chatChoice(view),
  }
}

/**
 * Unix seconds a date choice starts at: local midnight, `days - 1` days before `now`
 * (so "Today" starts this midnight). Null for "Any time".
 */
export function rangeSince(range: GalleryDateRange, now: Date): number | null {
  const days = GALLERY_DATE_RANGES.find((r) => r.value === range)?.days
  if (days == null) return null
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate())
  start.setDate(start.getDate() - (days - 1))
  return Math.floor(start.getTime() / 1000)
}

/** `view` narrowed to a date choice, with its start worked out from `now`. */
export function withDateRange(
  view: GalleryView,
  range: GalleryDateRange,
  now: Date = new Date()
): GalleryView {
  return { ...view, range, since: rangeSince(range, now), until: null }
}
