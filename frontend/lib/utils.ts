import { type ClassValue, clsx } from "clsx"
import { extendTailwindMerge } from "tailwind-merge"

/**
 * tailwind-merge that knows the app's own theme names (`globals.css`), so `tracking-label`
 * is merged as letter-spacing instead of being kept beside a later `tracking-*`.
 * (`text-2xs` / `text-3xs` already read as font sizes.)
 */
const twMerge = extendTailwindMerge({
  extend: { theme: { tracking: ["label"] } },
})

/** Merge Tailwind class lists; later conflicting utilities win. */
export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs))
}
