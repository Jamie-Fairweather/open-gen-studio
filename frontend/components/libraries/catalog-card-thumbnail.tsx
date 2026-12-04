"use client"

import type { LucideIcon } from "lucide-react"
import type { ReactNode } from "react"

/**
 * Picture area of a Blueprint or LoRA picker card. The card's Select / Add button is its
 * one control; the picture is only a mouse shortcut to it, so it is hidden from screen
 * readers and skipped by Tab instead of being a second, nameless button. Clicks on the
 * badges fall through to the picture; a badge with its own tooltip opts back in with
 * `pointer-events-auto`.
 */
export function CatalogCardThumbnail({
  src,
  fallbackIcon: FallbackIcon,
  onSelect,
  badges,
}: {
  /** Thumbnail URL, or null for the placeholder. */
  src: string | null
  /** Icon on the placeholder when there is no thumbnail. */
  fallbackIcon: LucideIcon
  /** Same action as the card's Select / Add button. */
  onSelect: () => void
  /** Badges along the bottom edge. */
  badges: ReactNode
}) {
  return (
    <div className="relative aspect-[4/3] w-full overflow-hidden bg-muted">
      <div
        aria-hidden
        className="group absolute inset-0 cursor-pointer"
        onClick={onSelect}
      >
        {src ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={src}
            alt=""
            className="absolute inset-0 size-full object-cover motion-safe:transition-transform motion-safe:duration-300 motion-safe:group-hover:scale-[1.02]"
          />
        ) : (
          <div className="absolute inset-0 flex items-center justify-center bg-gradient-to-br from-zinc-800 to-zinc-950">
            <FallbackIcon className="size-10 text-muted-foreground opacity-40 transition-opacity group-hover:opacity-70" />
          </div>
        )}
      </div>
      <div className="pointer-events-none absolute inset-x-0 bottom-0 flex flex-wrap gap-1.5 p-2">
        {badges}
      </div>
    </div>
  )
}
