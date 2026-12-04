"use client"

import { useSyncExternalStore } from "react"

/** localStorage key for "Don't tell me again" on the Downloads page's missing-keys warning. */
export const KEYS_WARNING_DISMISS = "downloads_provider_keys_warning_dismissed"

/** Dismissed this session where localStorage refused to save it (storage blocked). */
let dismissedWithoutStorage = false
const listeners = new Set<() => void>()

function subscribe(onChange: () => void) {
  listeners.add(onChange)
  return () => {
    listeners.delete(onChange)
  }
}

function readDismissed() {
  if (dismissedWithoutStorage) return true
  try {
    return localStorage.getItem(KEYS_WARNING_DISMISS) === "1"
  } catch {
    return false
  }
}

/** The prerendered HTML can't read localStorage: hidden until the page has hydrated. */
function readDismissedOnServer() {
  return true
}

/**
 * Whether the user said "Don't tell me again" to the missing-keys warning. The saved
 * answer is read only after hydration (SHELL-27): reading localStorage in the first render
 * made a reloaded page's HTML disagree with the client, a hydration mismatch.
 */
export function useKeysWarningDismissed(): boolean {
  return useSyncExternalStore(subscribe, readDismissed, readDismissedOnServer)
}

/** Hide the missing-keys warning for good (for this session when storage is blocked). */
export function dismissKeysWarning() {
  try {
    localStorage.setItem(KEYS_WARNING_DISMISS, "1")
  } catch {
    dismissedWithoutStorage = true
  }
  for (const listener of listeners) listener()
}

/** Forget a dismissal kept only in memory. @internal vitest */
export function resetKeysWarningForTests() {
  dismissedWithoutStorage = false
}
