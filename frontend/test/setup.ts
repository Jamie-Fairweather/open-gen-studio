// Keeps the jest-dom matcher types everywhere without loading the module.
import type {} from "@testing-library/jest-dom/vitest"
import { afterEach, vi } from "vitest"

// Testing Library only matters in tests with a DOM (the jsdom project). Loading it
// in the ~120 node test files too doubled the summed setup time of the suite.
if (typeof document !== "undefined") {
  await import("@testing-library/jest-dom/vitest")
  const { cleanup } = await import("@testing-library/react")
  afterEach(() => {
    cleanup()
  })
}

// jsdom gaps used by shell / overlay tests
if (
  typeof document !== "undefined" &&
  typeof document.execCommand !== "function"
) {
  Object.defineProperty(document, "execCommand", {
    configurable: true,
    value: vi.fn(() => true),
  })
}

if (typeof window !== "undefined" && typeof window.matchMedia !== "function") {
  Object.defineProperty(window, "matchMedia", {
    configurable: true,
    writable: true,
    value: vi.fn((query: string) => ({
      matches: false,
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  })
}
