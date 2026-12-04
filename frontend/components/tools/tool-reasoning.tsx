"use client"

import { ChevronRightIcon } from "lucide-react"

/**
 * "Show reasoning": what the model thought before it wrote the result, when Think first
 * was on. Folded away until opened, read-only, and never part of Copy or Use in Studio,
 * which take the result alone. Nothing renders without reasoning.
 */
export function ToolReasoning({ reasoning }: { reasoning: string | null }) {
  if (!reasoning) return null
  return (
    <details className="group mt-3 rounded-lg border border-border">
      <summary className="flex min-h-9 cursor-pointer list-none items-center gap-1.5 px-3 text-xs font-medium text-muted-foreground select-none hover:text-foreground [&::-webkit-details-marker]:hidden">
        <ChevronRightIcon
          aria-hidden
          className="size-3.5 transition-transform group-open:rotate-90 motion-reduce:transition-none"
        />
        <span className="group-open:hidden">Show reasoning</span>
        <span className="hidden group-open:inline">Hide reasoning</span>
      </summary>
      <p className="max-h-64 overflow-y-auto border-t border-border px-3 py-2 text-xs leading-relaxed break-words whitespace-pre-wrap text-muted-foreground select-text">
        {reasoning}
      </p>
    </details>
  )
}
