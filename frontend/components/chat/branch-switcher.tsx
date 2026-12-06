"use client"

import { ChevronLeftIcon, ChevronRightIcon } from "lucide-react"
import { Button } from "@/components/ui/button"
import type { ChatMessageView } from "@/lib/host"

/** Props for {@link BranchSwitcher}. */
export type BranchSwitcherProps = {
  /** The message on screen, with its place among its versions. */
  view: ChatMessageView
  /** A turn is running in the thread, so switching would hide it and its Stop. */
  disabled: boolean
  /** Show version `messageId` of the message (`chat_switch_branch`). */
  onShow: (messageId: string) => void
}

/**
 * The `‹ 2 / 3 ›` switcher under a message that has other versions (from Edit message,
 * Retry or Continue from here). The arrows show the version before or after; nothing is
 * deleted by switching. Nothing shows for a message with one version.
 */
export function BranchSwitcher({
  view,
  disabled,
  onShow,
}: BranchSwitcherProps) {
  const { siblingIndex: index, siblingIds: ids } = view
  if (ids.length < 2) return null
  const before = ids[index - 1]
  const after = ids[index + 1]
  return (
    <div
      role="group"
      aria-label={`Version ${index + 1} of ${ids.length}`}
      className="flex items-center text-xs text-muted-foreground"
    >
      <Button
        type="button"
        size="icon-xs"
        variant="ghost"
        aria-label="Previous version"
        disabled={disabled || before === undefined}
        onClick={() => {
          if (before !== undefined) onShow(before)
        }}
      >
        <ChevronLeftIcon />
      </Button>
      <span aria-hidden className="min-w-9 text-center tabular-nums">
        {index + 1} / {ids.length}
      </span>
      <Button
        type="button"
        size="icon-xs"
        variant="ghost"
        aria-label="Next version"
        disabled={disabled || after === undefined}
        onClick={() => {
          if (after !== undefined) onShow(after)
        }}
      >
        <ChevronRightIcon />
      </Button>
    </div>
  )
}
