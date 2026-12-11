"use client"

import { ChevronDownIcon, LayersIcon } from "lucide-react"
import { Button } from "@/components/ui/button"

/** Props for {@link BlueprintButton}. */
export type BlueprintButtonProps = {
  /** The Blueprint's name; null when none is chosen yet. */
  name: string | null
  /** Opens the Blueprint picker (`BlueprintPickerDialog`). */
  onClick: () => void
  disabled?: boolean
}

/**
 * The button that shows the Blueprint in use and opens the Blueprint picker: the Studio
 * prompt bar's and the Chat composer's, so both look and work the same. The name is
 * truncated; with none chosen it says "Choose blueprint".
 */
export function BlueprintButton({
  name,
  onClick,
  disabled = false,
}: BlueprintButtonProps) {
  return (
    <Button
      type="button"
      size="sm"
      variant="secondary"
      className="rounded-full"
      onClick={onClick}
      disabled={disabled}
    >
      <LayersIcon className="size-3.5 text-primary" />
      <span className="max-w-[10rem] truncate">
        {name ?? "Choose blueprint"}
      </span>
      <ChevronDownIcon className="size-3.5 opacity-60" />
    </Button>
  )
}
