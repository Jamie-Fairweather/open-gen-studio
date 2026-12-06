import { vi } from "vitest"

/**
 * An in-memory `localStorage` for `vi.stubGlobal("localStorage", …)`. Node's own global
 * can shadow jsdom's with a stub whose methods don't work, so a test that saves to
 * storage brings its own.
 */
export function memoryStorage() {
  const items = new Map<string, string>()
  return {
    getItem: vi.fn((key: string) => items.get(key) ?? null),
    setItem: vi.fn((key: string, value: string) => {
      items.set(key, value)
    }),
    removeItem: vi.fn((key: string) => {
      items.delete(key)
    }),
  }
}

/** A `localStorage` whose every read throws, like storage the browser blocks. */
export function throwingStorage() {
  const blocked = () => {
    throw new Error("storage is blocked")
  }
  return {
    getItem: vi.fn(blocked),
    setItem: vi.fn(blocked),
    removeItem: vi.fn(blocked),
  }
}
