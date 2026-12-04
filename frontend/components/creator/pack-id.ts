/** Longest id the backend accepts for a new Blueprint or LoRA pack. */
const MAX_ID_LENGTH = 64

/**
 * Folder-safe pack id from a display name, shared by the Blueprint and LoRA
 * forms: lowercase ASCII letters, numbers, and hyphens, at most 64 characters.
 * Accents are dropped ("Café" → "cafe"). A name with no Latin letters or
 * numbers at all (e.g. "風景") becomes `<prefix>-<hash>`, so a non-empty name
 * never gives an empty id. The same name always gives the same id.
 */
export function slugify(name: string, prefix = "pack"): string {
  const trimmed = name.trim()
  if (!trimmed) return ""
  const slug = trimmed
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+/, "")
    .slice(0, MAX_ID_LENGTH)
    .replace(/-+$/, "")
  return slug || `${prefix}-${hashName(trimmed)}`
}

/**
 * Clean an id while the user types it: lowercase, and anything other than
 * letters, numbers, `-` and `_` becomes `-`. Ends are left alone so typing
 * `my-` keeps the hyphen; the backend rejects an id that is still invalid.
 */
export function cleanIdInput(raw: string): string {
  return raw
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .slice(0, MAX_ID_LENGTH)
}

/** FNV-1a hash of `text` in base 36 - short, stable, and folder-safe. */
function hashName(text: string): string {
  let hash = 0x811c9dc5
  for (const ch of text) {
    hash ^= ch.codePointAt(0) ?? 0
    hash = Math.imul(hash, 0x01000193)
  }
  return (hash >>> 0).toString(36)
}

/**
 * The free id the backend suggests when a new pack's id is taken ("… Pick another id,
 * such as 'my-flux-2'." from `user_packs::ensure_new_id`), or null when `message`
 * holds none.
 */
export function suggestedIdFromError(message: string): string | null {
  const match = /Pick another id, such as '([a-z0-9][a-z0-9_-]*)'/.exec(message)
  return match?.[1] ?? null
}

/** A new pack's id the backend refused as taken, and the free id it suggested. */
export type IdSuggestion = {
  /** The id that was refused. */
  taken: string
  /** A free id to use instead. */
  suggestion: string
}

/**
 * The suggestion to offer for a failed save of `id`, or null when the error suggests
 * no id.
 */
export function idSuggestionFromError(
  id: string,
  error: unknown
): IdSuggestion | null {
  const message = error instanceof Error ? error.message : String(error)
  const suggestion = suggestedIdFromError(message)
  return suggestion && suggestion !== id ? { taken: id, suggestion } : null
}
