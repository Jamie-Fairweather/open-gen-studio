/**
 * Chat mode ships switched off: the Chat tab, its route and its screens stay hidden from
 * normal users until the mode is ready (#420 turns this on).
 */
export const CHAT_ENABLED = false

/** The localStorage key that turns Chat on in a build where `CHAT_ENABLED` is off. */
export const CHAT_FLAG_KEY = "ogs.chat"

/**
 * Whether Chat mode is on: `CHAT_ENABLED`, or `ogs.chat` set to `"1"` in localStorage (so a
 * dev build can try Chat without a code change). Storage that is missing (prerendering) or
 * throws (blocked, private mode) counts as off.
 */
export function chatEnabled(): boolean {
  if (CHAT_ENABLED) return true
  // Prerendering has no window. Don't touch storage there: Node's own `localStorage`
  // warns when it is read without a backing file.
  if (typeof window === "undefined") return false
  try {
    return globalThis.localStorage?.getItem(CHAT_FLAG_KEY) === "1"
  } catch {
    return false
  }
}
