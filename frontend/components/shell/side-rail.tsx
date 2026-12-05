"use client"

import type { ButtonHTMLAttributes, CSSProperties, ReactNode } from "react"
import { ScrollArea } from "@/components/ui/scroll-area"
import { WithTooltip } from "@/components/ui/tooltip"
import { cn } from "@/lib/utils"

export const SIDE_RAIL_BG = "bg-popover"
export const SIDE_RAIL_WIDTH = "min(20rem, 40vw)"
/**
 * Narrowest window (px) that fits both rails beside a usable stage: two 320 px rails
 * leave 384 px here. Below it only one rail shows at a time.
 */
export const RAILS_SIDE_BY_SIDE_MIN_WIDTH = 1024

type SideRailProps = {
  open: boolean
  side: "left" | "right"
  width?: string
  children: ReactNode
  className?: string
}

/**
 * Slide-in rail that stays mounted when closed (translate + pointer-events-none). A closed
 * rail is `inert`: off the tab order and hidden from screen readers, so Tab can't land on
 * (and Enter can't press) a control the user can't see. With reduced motion it opens and
 * closes at once instead of sliding.
 */
export function SideRail({
  open,
  side,
  width = SIDE_RAIL_WIDTH,
  children,
  className,
}: SideRailProps) {
  return (
    <aside
      className={cn(
        "absolute inset-y-0 z-20 flex flex-col overflow-hidden shadow-2xl transition-transform duration-300 ease-out motion-reduce:transition-none",
        SIDE_RAIL_BG,
        side === "left"
          ? "left-0 border-r border-border"
          : "right-0 border-l border-border",
        open
          ? "translate-x-0"
          : side === "left"
            ? "pointer-events-none -translate-x-full"
            : "pointer-events-none translate-x-full",
        className
      )}
      style={{ width }}
      inert={!open}
    >
      {children}
    </aside>
  )
}

/** Centered rail title with optional count, leading and trailing actions. */
export function SideRailHeader({
  title,
  count,
  leading,
  action,
}: {
  title: string
  count?: number | string
  /** Optional control anchored to the header leading edge (e.g. open full screen). */
  leading?: ReactNode
  /** Optional control anchored to the header trailing edge (e.g. reveal). */
  action?: ReactNode
}) {
  const label = count != null ? `${title} • ${count}` : title
  return (
    <div className="relative shrink-0 px-4 pt-4 pb-3">
      <div className="relative flex min-h-7 items-center justify-center">
        {leading ? (
          <div className="absolute start-0 top-1/2 -translate-y-1/2">
            {leading}
          </div>
        ) : null}
        <p
          className={cn(
            "text-center text-sm font-medium tracking-tight text-foreground",
            (action || leading) && "px-9"
          )}
        >
          {label}
        </p>
        {action ? (
          <div className="absolute end-0 top-1/2 -translate-y-1/2">
            {action}
          </div>
        ) : null}
      </div>
      <div
        aria-hidden
        className="mt-3 h-px bg-gradient-to-r from-transparent via-border to-transparent"
      />
    </div>
  )
}

/** Scrollable padded column for rail content. */
export function SideRailBody({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return (
    <div className={cn("relative min-h-0 flex-1", className)}>
      <ScrollArea className="h-full">
        <div className="flex flex-col gap-4 px-3.5 pb-5">{children}</div>
      </ScrollArea>
    </div>
  )
}

type SideRailHandleProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  side: "left" | "right"
  open: boolean
  offset: string
  icon: ReactNode
  count?: number | string
  tooltip?: string
}

/**
 * Edge tab whose transform tracks the rail so it rides the same 300ms open/close (or jumps
 * with it under reduced motion). It reports the rail's state as `aria-expanded`.
 */
export function SideRailHandle({
  side,
  open,
  offset,
  icon,
  count,
  tooltip,
  className,
  style,
  children,
  ...props
}: SideRailHandleProps) {
  // Match SideRail: transform + duration-300 ease-out (not left/right).
  const edgeStyle: CSSProperties = {
    ...(side === "left" ? { left: 0 } : { right: 0 }),
    transform: open
      ? side === "left"
        ? `translate(${offset}, -50%)`
        : `translate(calc(-1 * ${offset}), -50%)`
      : "translate(0, -50%)",
    ...style,
  }

  return (
    <WithTooltip label={tooltip} side={side === "left" ? "right" : "left"}>
      <button
        type="button"
        className={cn(
          "absolute top-1/2 z-30 flex h-20 w-9 flex-col items-center justify-center gap-1.5 border border-border bg-card py-2.5 text-muted-foreground shadow-xl transition-[transform,colors] duration-300 ease-out hover:bg-muted hover:text-foreground motion-reduce:transition-colors",
          side === "left"
            ? open
              ? "rounded-l-none rounded-r-xl border-l-0"
              : "rounded-r-xl border-l-0"
            : open
              ? "rounded-l-xl rounded-r-none border-r-0"
              : "rounded-l-xl border-r-0",
          className
        )}
        style={edgeStyle}
        aria-expanded={open}
        {...props}
      >
        {icon}
        {children}
        {count != null ? (
          <span className="font-mono text-3xs font-medium text-muted-foreground tabular-nums">
            {count}
          </span>
        ) : null}
      </button>
    </WithTooltip>
  )
}
