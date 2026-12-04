"use client"

import { Button } from "@/components/ui/button"

/** Props for the one-click fix shown under a new pack's taken id. */
export type CreatorIdSuggestionProps = {
  /** The id that is taken. */
  taken: string
  /** A free id the backend suggested. */
  suggestion: string
  /** Put `suggestion` in the Id field. */
  onUse: () => void
  disabled?: boolean
}

/** "'my-flux' is taken" with a button that swaps in the suggested free id. */
export function CreatorIdSuggestion({
  taken,
  suggestion,
  onUse,
  disabled = false,
}: CreatorIdSuggestionProps) {
  return (
    <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
      <span>
        <span className="font-mono">{taken}</span> is taken.
      </span>
      <Button
        type="button"
        size="xs"
        variant="outline"
        disabled={disabled}
        onClick={onUse}
      >
        Use <span className="font-mono">{suggestion}</span>
      </Button>
    </div>
  )
}
