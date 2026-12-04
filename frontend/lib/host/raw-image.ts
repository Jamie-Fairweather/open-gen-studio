import { invoke } from "@tauri-apps/api/core"

/**
 * Largest image the host takes from the webview, in bytes (50 MiB). Mirrors
 * `MAX_IMAGE_BYTES` in `backend/src/image_bytes.rs`, which has the final say; checking here
 * spares sending a file the host would refuse.
 */
export const MAX_IMAGE_BYTES = 50 * 1024 * 1024

/** Header carrying a pack id next to a raw thumbnail body (`PACK_ID_HEADER` in Rust). */
export const PACK_ID_HEADER = "ogs-pack-id"

/** Image types the host keeps; it checks the bytes too, so this only gives an early answer. */
export const ACCEPTED_IMAGE_TYPES = ["image/png", "image/jpeg", "image/webp"]

const ACCEPTED_ONLY = "Use a PNG, JPEG or WebP image."

/**
 * Why `file` can't be sent as an image, in plain words, or null when it may be. A file with
 * no type (some HEIC or oddly named files) is let through for the host to judge by its bytes.
 */
export function imageFileProblem(
  file: Pick<File, "type" | "size">
): string | null {
  const type = file.type.toLowerCase()
  if (type && !type.startsWith("image/")) {
    return `That file isn't an image. ${ACCEPTED_ONLY}`
  }
  if (type && !ACCEPTED_IMAGE_TYPES.includes(type)) {
    const name = type
      .slice("image/".length)
      .replace(/^x-(ms-)?/, "")
      .replace(/\+.*$/, "")
      .toUpperCase()
    return `${name} images can't be used here. ${ACCEPTED_ONLY}`
  }
  if (file.size > MAX_IMAGE_BYTES) {
    const mb = Math.ceil(file.size / (1024 * 1024))
    return `That image is ${mb} MB. Use one under ${MAX_IMAGE_BYTES / (1024 * 1024)} MB.`
  }
  return null
}

/**
 * Call a host command that reads an image as its raw request body (Rust `RawBody`), so the
 * bytes cross IPC as binary instead of a JSON number array about four times their size.
 * Other values go in `headers`; each is URI-encoded, since a header can't carry every
 * character.
 */
export async function invokeWithImage<T>(
  command: string,
  bytes: Uint8Array,
  headers: Record<string, string> = {}
): Promise<T> {
  const encoded = Object.fromEntries(
    Object.entries(headers).map(([k, v]) => [k, encodeURIComponent(v)])
  )
  return invoke<T>(command, bytes, { headers: encoded })
}
