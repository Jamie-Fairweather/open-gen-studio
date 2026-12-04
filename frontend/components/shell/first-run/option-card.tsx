"use client"

import { CheckIcon } from "lucide-react"
import { cn } from "@/lib/utils"

/**
 * The selection mark on a setup option: a filled tick when chosen, an empty ring when
 * not, so the choice reads without relying on colour.
 */
export function SelectionMark({
  selected,
  className,
}: {
  selected: boolean
  className?: string
}) {
  return (
    <span
      aria-hidden
      data-selected={selected || undefined}
      className={cn(
        "flex size-4 shrink-0 items-center justify-center rounded-full border",
        selected
          ? "border-primary bg-primary text-primary-foreground"
          : "border-muted-foreground/50",
        className
      )}
    >
      {selected ? <CheckIcon className="size-3" strokeWidth={3} /> : null}
    </span>
  )
}

/**
 * A pick-one option on a setup step (storage folder, GPU vendor). Exposes its state as
 * `aria-pressed` and shows a tick, not just a coloured border.
 */
export function OptionCard({
  selected,
  disabled,
  onSelect,
  children,
}: {
  selected: boolean
  disabled?: boolean
  onSelect: () => void
  children: React.ReactNode
}) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      disabled={disabled}
      onClick={onSelect}
      className={cn(
        "flex items-start gap-3 rounded-lg border px-3 py-2.5 text-left text-sm transition-colors",
        selected
          ? "border-primary bg-primary/5"
          : "border-border hover:bg-muted/50"
      )}
    >
      <SelectionMark selected={selected} className="mt-0.5" />
      <span className="flex min-w-0 flex-1 flex-col items-start gap-0.5">
        {children}
      </span>
    </button>
  )
}
