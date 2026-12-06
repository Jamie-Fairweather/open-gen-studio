import {
  GALLERY_PAGE_SIZE,
  listGallery,
  type GalleryItem,
  type GalleryPage,
  type MediaCategory,
  type PageCursor,
  type StudioTab,
} from "@/lib/host"
import { toHostFilter, type GalleryView } from "@/lib/gallery-filter"

/** Every studio tab with a gallery. Each one pages through its own rows. */
export const GALLERY_TABS: readonly MediaCategory[] = Object.freeze([
  "image",
  "video",
  "audio",
])

/** Where one tab's gallery paging stands. */
export type GalleryTabPaging = {
  /** Where the tab's next host page starts; null once every row is loaded. */
  next: PageCursor | null
  /**
   * Rows the host holds for the tab (under the filter) that are not loaded yet, so
   * the rail can show an exact count before every page is in.
   */
  unloaded: number
}

/** Paging for every gallery tab. */
export type GalleryPaging = Readonly<Record<MediaCategory, GalleryTabPaging>>

const DONE: GalleryTabPaging = Object.freeze({ next: null, unloaded: 0 })

/** Paging before anything is loaded: no tab has more to fetch. */
export const NO_GALLERY_PAGING: GalleryPaging = Object.freeze({
  image: DONE,
  video: DONE,
  audio: DONE,
})

/**
 * The gallery a studio tab works from: its own on a media tab, the images on Tools
 * (Image to Prompt picks from them) and on Chat (its rail shows them), none elsewhere.
 */
export function galleryTabFor(tab: StudioTab): MediaCategory | null {
  if (tab === "image" || tab === "video" || tab === "audio") return tab
  return tab === "tools" || tab === "chat" ? "image" : null
}

/**
 * A tab's paging once `page` (fetched from `before`, or the first page when it is
 * null) has loaded. Rows newer than the first page arrive by other means, so only
 * the rows still older than the cursor count as unloaded.
 */
export function pagingAfter(
  was: GalleryTabPaging,
  page: GalleryPage,
  before: PageCursor | null
): GalleryTabPaging {
  if (!page.next) return DONE
  const left = before === null ? page.total : was.unloaded
  return { next: page.next, unloaded: Math.max(0, left - page.items.length) }
}

/**
 * `gallery` with the `older` rows merged in, keeping the list newest first. Rows that
 * share a second keep their order, with the ones already listed first: a later page
 * of a tab never jumps ahead of that tab's rows already listed.
 */
export function mergeNewestFirst(
  gallery: readonly GalleryItem[],
  older: readonly GalleryItem[]
): GalleryItem[] {
  const out: GalleryItem[] = []
  let i = 0
  let j = 0
  while (i < gallery.length && j < older.length) {
    if (older[j]!.createdAt > gallery[i]!.createdAt) out.push(older[j++]!)
    else out.push(gallery[i++]!)
  }
  return out.concat(gallery.slice(i), older.slice(j))
}

/**
 * The first page of every gallery tab under `view`, fetched together and merged
 * newest first, with each tab's paging. Rejects when any tab fails to load.
 */
export async function listGalleryFirstPages(view: GalleryView): Promise<{
  items: GalleryItem[]
  paging: GalleryPaging
}> {
  const pages = await Promise.all(
    GALLERY_TABS.map((tab) =>
      listGallery(null, GALLERY_PAGE_SIZE, toHostFilter(view, tab))
    )
  )
  let items: GalleryItem[] = []
  const paging = { ...NO_GALLERY_PAGING }
  GALLERY_TABS.forEach((tab, at) => {
    const page = pages[at]!
    items = mergeNewestFirst(items, page.items)
    paging[tab] = pagingAfter(DONE, page, null)
  })
  return { items, paging }
}
