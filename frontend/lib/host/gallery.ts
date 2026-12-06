import { convertFileSrc } from "@tauri-apps/api/core"
import { commands } from "@/lib/generated/bindings"
import type {
  ChatJobRef,
  GalleryBlueprint,
  GalleryExport,
  GalleryFilter,
  GalleryItem,
  GalleryMetadata,
  GalleryPage,
  GalleryRecipe,
  GalleryRescan,
  GenerateBatch,
  PageCursor,
  ReuseImages,
} from "./types"

// Selectors read every row's recipe on every store change, so each row's metadata is
// parsed once. Rows are never edited in place (a patch swaps in a new object), so the
// row object is a safe key, and a dropped row frees its entry.
const recipeCache = new WeakMap<GalleryItem, GalleryRecipe | null>()

/**
 * Regenerate settings from a gallery item, if present. Parsed once per row and
 * shared by every caller, so the result is frozen: copy it before changing it.
 * Its `category` is the row's own (`GalleryItem.category`, worked out by the host).
 */
export function parseGalleryRecipe(item: GalleryItem): GalleryRecipe | null {
  let recipe = recipeCache.get(item)
  if (recipe === undefined) {
    recipe = readRecipe(item)
    recipeCache.set(item, recipe)
  }
  return recipe
}

/**
 * A gallery row's stored metadata (`GalleryMetadata`, written by Rust). Every field may be
 * missing or of another type on rows older builds saved, so each one is checked on read.
 */
type StoredGalleryMetadata = { [K in keyof GalleryMetadata]?: unknown }

function isWholeNumber(v: unknown): v is number {
  return typeof v === "number" && Number.isInteger(v) && v >= 0
}

/** A stored batch, or null when it is missing or malformed. */
function readBatch(raw: unknown): GenerateBatch | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null
  const { id, index, count } = raw as Record<string, unknown>
  if (typeof id !== "string" || !id) return null
  if (!isWholeNumber(index) || !isWholeNumber(count) || index >= count) {
    return null
  }
  return Object.freeze({ id, index, count })
}

/**
 * The chat message a picture came from, or null. A blank thread id is no chat, as the
 * host's generated `gallery_items.chat_thread_id` column (and so the "From chat" filter)
 * reads it.
 */
function readChat(raw: unknown): ChatJobRef | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null
  const { threadId, messageId } = raw as Record<string, unknown>
  if (typeof threadId !== "string" || !threadId) return null
  return Object.freeze({
    threadId,
    messageId: typeof messageId === "string" ? messageId : "",
  })
}

/** True when a stored keep-untouched record says the original was blended back in. */
function readKeepUntouchedApplied(raw: unknown): boolean {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return false
  return (raw as Record<string, unknown>).applied === true
}

function readRecipe(item: GalleryItem): GalleryRecipe | null {
  try {
    const meta = JSON.parse(item.metadataJson) as StoredGalleryMetadata
    const values =
      meta.values &&
      typeof meta.values === "object" &&
      !Array.isArray(meta.values)
        ? { ...(meta.values as Record<string, unknown>) }
        : {}

    const promptFromMeta =
      typeof meta.prompt === "string" ? meta.prompt : undefined
    const promptFromValues =
      typeof values.prompt === "string" ? values.prompt : undefined
    const prompt = promptFromMeta ?? promptFromValues ?? ""

    const blueprintId =
      typeof meta.blueprintId === "string" && meta.blueprintId
        ? meta.blueprintId
        : null

    if (!blueprintId && !prompt && Object.keys(values).length === 0) {
      return null
    }

    return Object.freeze({
      blueprintId,
      blueprintName:
        typeof meta.blueprintName === "string" ? meta.blueprintName : null,
      category: item.category,
      runtime: typeof meta.runtime === "string" ? meta.runtime : null,
      prompt,
      values: Object.freeze(values),
      batch: readBatch(meta.batch),
      sourceId:
        typeof meta.sourceId === "string" && meta.sourceId.trim()
          ? meta.sourceId
          : null,
      backgroundRemoved: meta.backgroundRemoved === true,
      chat: readChat(meta.chat),
      keepUntouchedApplied: readKeepUntouchedApplied(meta.keepUntouched),
    })
  } catch {
    return null
  }
}

/**
 * Convert a filesystem path to a webview-loadable asset URL (`convertFileSrc`).
 *
 * The webview caches pictures by URL, so a path that later holds another picture would
 * keep showing the old one. Pass a `version` that changes with the picture (a gallery
 * row's id, say) and the URL changes with it. The asset protocol ignores the query
 * string, so the same file is served either way.
 */
export function gallerySrc(
  path: string,
  version?: string | number | null
): string {
  const url = convertFileSrc(path)
  if (version == null || version === "") return url
  return `${url}?v=${encodeURIComponent(String(version))}`
}

/**
 * Asset URL for a gallery row's full image. Its id is the version: a new row at a path
 * a deleted row once had (older libraries, a rescan, a hand-edited folder) never shows
 * the deleted picture from the webview's cache.
 */
export function galleryImageSrc(
  item: Pick<GalleryItem, "id" | "path">
): string {
  return gallerySrc(item.path, item.id)
}

/**
 * Asset URL for a gallery row's thumbnail, or its full image when it has none. Versioned
 * by the row's id and `thumbnailRev`, which the host bumps each time it writes the
 * thumbnail file again, so a remade thumbnail shows straight away.
 */
export function galleryThumbSrc(
  item: Pick<GalleryItem, "id" | "path" | "thumbnailPath" | "thumbnailRev">
): string {
  if (!item.thumbnailPath) return galleryImageSrc(item)
  return gallerySrc(item.thumbnailPath, `${item.id}.${item.thumbnailRev}`)
}

// A replaced pack thumbnail keeps its path (`thumbnail.png`), so the webview would keep
// showing its cached copy. The version starts fresh each launch and goes up on every write.
const thumbnailSession = Date.now().toString(36)
let thumbnailVersion = 0

/**
 * Asset URL for a Blueprint or LoRA pack thumbnail, with a cache-buster so a replaced
 * image shows straight away. The asset protocol ignores the query string.
 */
export function packThumbnailSrc(path: string): string {
  return gallerySrc(path, `${thumbnailSession}.${thumbnailVersion}`)
}

/** Call after a pack thumbnail is written so every `packThumbnailSrc` URL changes. */
export function bumpPackThumbnails(): void {
  thumbnailVersion += 1
}

/** Rows per gallery page: a few screens of the rail, small enough to send at once. */
export const GALLERY_PAGE_SIZE = 200

/**
 * One page of saved generations via `list_gallery`, newest first, narrowed by `filter`
 * (studio tab, search, Blueprint, dates, favourites; null lists everything). Pass the
 * previous page's `next` as `before` for the page after it, with the same filter; `next`
 * is null on the last page. `total` counts every row the filter keeps.
 */
export async function listGallery(
  before: PageCursor | null = null,
  limit: number = GALLERY_PAGE_SIZE,
  filter: GalleryFilter | null = null
): Promise<GalleryPage> {
  return commands.listGallery(before, limit, filter)
}

/** Remove gallery items and their files (to the OS trash) via `delete_gallery_items`. */
export async function deleteGalleryItems(ids: string[]): Promise<void> {
  await commands.deleteGalleryItems(ids)
}

/** Star or unstar gallery items via `set_gallery_favorite`. */
export async function setGalleryFavorite(
  ids: string[],
  favorite: boolean
): Promise<void> {
  await commands.setGalleryFavorite(ids, favorite)
}

/** Blueprints the gallery holds images from (installed or not), for its filter. */
export async function listGalleryBlueprints(): Promise<GalleryBlueprint[]> {
  return commands.listGalleryBlueprints()
}

/**
 * List the images in the gallery folder that have no gallery row again (deleted, then put
 * back from the Recycle Bin) via `rescan_gallery_folder`.
 */
export async function rescanGalleryFolder(): Promise<GalleryRescan> {
  return commands.rescanGalleryFolder()
}

/**
 * Ask for a folder and copy the images into it via `export_gallery_items`. Null when
 * the user cancels the folder picker.
 */
export async function exportGalleryItems(
  ids: string[]
): Promise<GalleryExport | null> {
  return commands.exportGalleryItems(ids)
}

/**
 * Ask where to save one image (a Save dialog) and write a copy there via
 * `save_gallery_item_as`. Resolves to the path it went to, or null when the user cancels.
 */
export async function saveGalleryItemAs(id: string): Promise<string | null> {
  return commands.saveGalleryItemAs(id)
}

/**
 * Hand gallery images to the OS as a drag of files (to Explorer or another app) via
 * `start_gallery_drag`. Call it from `dragstart` after `preventDefault()`, while the mouse
 * button is still down; it settles once the images are dropped or the drag is cancelled.
 */
export async function startGalleryDrag(ids: string[]): Promise<void> {
  await commands.startGalleryDrag(ids)
}

/** Reveal a gallery file, or open the gallery folder when `id` is null/undefined. */
export async function revealGalleryItem(id?: string | null): Promise<string> {
  return commands.revealGalleryItem(id ?? null)
}

/** Copy a gallery image onto the system clipboard via `copy_gallery_image_to_clipboard`. */
export async function copyGalleryImageToClipboard(id: string): Promise<void> {
  await commands.copyGalleryImageToClipboard(id)
}

/**
 * The pictures gallery image `id` was made from that are still there, via
 * `find_reuse_images`: its start image (found by its gallery row first, then by
 * its path) and inpaint mask, its control image and its style reference. Each is
 * null when it was made without one or that file is gone.
 */
export async function findReuseImages(id: string): Promise<ReuseImages> {
  return commands.findReuseImages(id)
}
