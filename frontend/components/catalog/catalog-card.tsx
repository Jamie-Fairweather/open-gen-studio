"use client"

import { CheckIcon, DownloadIcon, Trash2Icon } from "lucide-react"
import type { LucideIcon } from "lucide-react"
import type { ReactNode } from "react"
import { Badge, type BadgeProps } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { WithTooltip } from "@/components/ui/tooltip"
import { cn } from "@/lib/utils"

/*
 * The one Blueprint / LoRA catalog card, in parts: the Blueprint and LoRA pickers, the
 * first-run Blueprint step and the Creator's two lists all build their cards from these,
 * so the frame, picture, badges and buttons look the same everywhere.
 */

/**
 * Classes for a catalog card's frame. A selected card takes the lime border and ring
 * (DESIGN.md: selection); others lift their hairline on hover. Pass extra classes after.
 */
export function catalogCardClassName(
  selected = false,
  className?: string
): string {
  return cn(
    "flex flex-col overflow-hidden rounded-xl border bg-card text-left transition-colors",
    selected
      ? "border-primary ring-1 ring-primary/40"
      : "border-border hover:border-foreground/20",
    className
  )
}

/**
 * The picture at the top of a catalog card: the pack's thumbnail, or a quiet gradient with
 * an icon when it has none, and badges along the bottom edge. Built from `<span>`s so it can
 * sit inside a card that is itself a button. It zooms slightly on hover.
 *
 * With `onSelect` the picture is a mouse shortcut to the card's Select / Add button. The
 * button stays the card's one control: the picture is hidden from screen readers and
 * skipped by Tab instead of being a second, nameless button. Badges let clicks fall
 * through; one with its own tooltip opts back in with `pointer-events-auto`.
 */
export function CatalogCardPicture({
  src,
  fallbackIcon: FallbackIcon,
  onSelect,
  badges,
  children,
}: {
  /** Thumbnail URL, or null for the placeholder. */
  src: string | null
  /** Icon on the placeholder when there is no thumbnail. */
  fallbackIcon: LucideIcon
  /** Same action as the card's Select / Add button. */
  onSelect?: () => void
  /** Badges along the bottom edge (`CatalogBadge`, `VramFitBadge`, …). */
  badges?: ReactNode
  /** More marks over the picture, under the badges (a selection tick). */
  children?: ReactNode
}) {
  return (
    <span className="relative block aspect-[4/3] w-full overflow-hidden bg-muted">
      <span
        aria-hidden
        className={cn("group absolute inset-0", onSelect && "cursor-pointer")}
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
          <span className="absolute inset-0 flex items-center justify-center bg-linear-to-br from-muted to-background">
            <FallbackIcon
              className="size-10 text-muted-foreground opacity-40 transition-opacity group-hover:opacity-70"
              aria-hidden
            />
          </span>
        )}
      </span>
      {children}
      {badges ? (
        // A dark fade behind the badges, sized to them (one row or two) and fading out above,
        // so they read on a bright thumbnail without darkening the rest of the picture.
        <span
          data-slot="catalog-card-badges"
          className="pointer-events-none absolute inset-x-0 bottom-0 flex flex-wrap gap-1.5 bg-linear-to-t from-background/85 via-background/45 to-transparent p-2 pt-10"
        >
          {badges}
        </span>
      ) : null}
    </span>
  )
}

/**
 * A fact badge over a card's picture (model family, Official / Mine): small text on a dark
 * scrim so it reads over any thumbnail.
 */
export function CatalogBadge({ className, ...props }: BadgeProps) {
  return (
    <Badge
      variant="secondary"
      className={cn(
        "rounded-md bg-background/55 text-3xs text-foreground backdrop-blur-sm",
        className
      )}
      {...props}
    />
  )
}

/** The mono facts line on a catalog card (`3/4 models · 12 GB · 8 GB VRAM`). */
export function CatalogCardFacts({
  className,
  children,
}: {
  className?: string
  children: ReactNode
}) {
  return (
    <span
      className={cn(
        "block font-mono text-2xs text-muted-foreground",
        className
      )}
    >
      {children}
    </span>
  )
}

/**
 * The button row of a picker card: Select / Add (lime once chosen), then the one install
 * action the pack is in: Downloading, Queued, Uninstall or Install. Downloading and Queued
 * are disabled and keep their tooltip, which says where the work is.
 */
export function CatalogCardActions({
  selected,
  selectLabel,
  selectedLabel,
  installing,
  queued,
  installed,
  installingTooltip,
  installTooltip,
  uninstallTooltip,
  onSelect,
  onInstall,
  onRequestUninstall,
}: {
  selected: boolean
  /** "Select" / "Add". */
  selectLabel: string
  /** "Selected" / "In stack". */
  selectedLabel: string
  installing: boolean
  queued: boolean
  /** Its files are on disk, so Uninstall replaces Install. */
  installed: boolean
  installingTooltip: string
  installTooltip: string
  uninstallTooltip: string
  onSelect: () => void
  onInstall: () => void
  onRequestUninstall: () => void
}) {
  return (
    <div className="mt-auto flex gap-2 pt-1">
      <Button
        type="button"
        size="sm"
        variant={selected ? "default" : "outline"}
        className="min-w-0 flex-1"
        onClick={onSelect}
      >
        {selected ? (
          <>
            <CheckIcon />
            {selectedLabel}
          </>
        ) : (
          selectLabel
        )}
      </Button>
      {installing ? (
        <WithTooltip label={installingTooltip}>
          <Button type="button" size="sm" variant="outline" disabled>
            <Spinner className="size-3.5" />
            Downloading
          </Button>
        </WithTooltip>
      ) : queued ? (
        <WithTooltip label="Queued in Downloads">
          <Button type="button" size="sm" variant="outline" disabled>
            Queued
          </Button>
        </WithTooltip>
      ) : installed ? (
        <WithTooltip label={uninstallTooltip}>
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={onRequestUninstall}
          >
            <Trash2Icon />
            Uninstall
          </Button>
        </WithTooltip>
      ) : (
        <WithTooltip label={installTooltip}>
          <Button type="button" size="sm" variant="outline" onClick={onInstall}>
            <DownloadIcon />
            Install
          </Button>
        </WithTooltip>
      )}
    </div>
  )
}
