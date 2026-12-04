"use client"

import type { ReactNode } from "react"
import { SelectLabel } from "@/components/ui/select"

/**
 * Small caption for a Refine select. It must sit inside its `Select`: Base UI
 * then names the trigger after it, and a click on it only focuses the
 * trigger. A `<label>` wrapping the row instead sent caption clicks to the
 * first button inside (the trigger, or a Download button).
 */
export function RefineSelectLabel({ children }: { children: ReactNode }) {
  return (
    <SelectLabel className="text-[10px] font-normal text-muted-foreground not-in-data-[slot=field]:mb-0 sm:text-[10px]">
      {children}
    </SelectLabel>
  )
}
