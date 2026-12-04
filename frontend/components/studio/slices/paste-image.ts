import { isTauri, pasteToolImage } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notifyInfo } from "@/lib/notify"

/** Said when Paste finds no image on the clipboard. */
export const NO_CLIPBOARD_IMAGE =
  "No image on the clipboard. Copy an image first."

/** How one image input's Paste speaks, so it matches that input's Upload. */
export type PasteImageToasts = {
  /** Title of a failure toast (the Upload's, e.g. "Can't use that picture"). */
  title: string
  /** Toast id, so a new message replaces the last. */
  id: string
  /** Said in the browser preview, which has no host to read the clipboard. */
  desktopOnly: string
}

/**
 * Save the image on the system clipboard as an upload and return its path, for the
 * Studio's start, style or control image. The host reads the clipboard, so a file copied
 * in the file manager works as well as a copied picture or a screenshot, and checks it
 * like any upload. Returns null after saying why when there is no image, or it can't be
 * saved.
 */
export async function pasteClipboardImage(
  toasts: PasteImageToasts
): Promise<string | null> {
  if (!isTauri()) {
    notifyInfo("Desktop app only", toasts.desktopOnly, toasts.id)
    return null
  }
  try {
    const path = await pasteToolImage()
    if (!path) notifyInfo("Nothing to paste", NO_CLIPBOARD_IMAGE, toasts.id)
    return path
  } catch (e) {
    notifyHostError(e, toasts.title, { id: toasts.id })
    return null
  }
}
