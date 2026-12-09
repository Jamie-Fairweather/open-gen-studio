/**
 * Chat mode is on for everyone: the Studio | Chat toggle, the "How do you want to start?"
 * setup step and Settings → Start in all show. Setting this back to `false` hides them
 * again: `/chat` lands on Image and launch always opens in Studio.
 */
export const CHAT_ENABLED = true

/** The localStorage key that turns Chat on in a build where `CHAT_ENABLED` is off. */
export const CHAT_FLAG_KEY = "ogs.chat"

/**
 * Whether Chat mode is on: `CHAT_ENABLED`, or the `ogs.chat` override (`chatOverride`) in
 * a build where the constant is off.
 */
export function chatEnabled(): boolean {
  if (CHAT_ENABLED) return true
  return chatOverride()
}

/**
 * Whether `ogs.chat` is set to `"1"` in localStorage, so a dev build with `CHAT_ENABLED`
 * off can still try Chat without a code change. Storage that is missing (prerendering) or
 * throws (blocked, private mode) counts as off. Callers use `chatEnabled`.
 */
export function chatOverride(): boolean {
  // Prerendering has no window. Don't touch storage there: Node's own `localStorage`
  // warns when it is read without a backing file.
  if (typeof window === "undefined") return false
  try {
    return globalThis.localStorage?.getItem(CHAT_FLAG_KEY) === "1"
  } catch {
    return false
  }
}
