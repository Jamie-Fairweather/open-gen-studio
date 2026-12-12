"use client"

import { ClipboardCopyIcon, ScrollTextIcon } from "lucide-react"
import { Button } from "@/components/ui/button"
import type { ExplainedError } from "@/lib/explain-error"
import { isTauri } from "@/lib/host"
import { copyDiagnostics, openLogs } from "@/lib/host-error"
import { cn } from "@/lib/utils"

/**
 * Open logs (desktop app only) and Copy diagnostics for an error shown in place, such as a
 * failed row or an alert. Toasts get the same two buttons from `errorActions`.
 */
export function HostErrorActions({
  error,
  className,
}: {
  error: ExplainedError
  className?: string
}) {
  return (
    <div className={cn("flex flex-wrap gap-1.5", className)}>
      {isTauri() ? (
        <Button
          type="button"
          size="xs"
          variant="outline"
          onClick={() => {
            // openLogs shows its own failure.
            openLogs().catch(() => {})
          }}
        >
          <ScrollTextIcon className="size-3.5" />
          Open logs
        </Button>
      ) : null}
      <Button
        type="button"
        size="xs"
        variant="outline"
        onClick={() => {
          // copyDiagnostics shows its own failure.
          copyDiagnostics(error).catch(() => {})
        }}
      >
        <ClipboardCopyIcon className="size-3.5" />
        Copy diagnostics
      </Button>
    </div>
  )
}

/**
 * A host or ComfyUI error shown in place, the way `notifyHostError` shows it in a toast: a
 * title, what happened, what to try next, then Open logs / Copy diagnostics. Run the text
 * through `explainError` first, so the raw text only reaches the diagnostics.
 */
export function HostErrorDetails({
  error,
  className,
}: {
  error: ExplainedError
  className?: string
}) {
  return (
    <div className={cn("space-y-1.5", className)}>
      <div className="text-xs select-text">
        <p className="font-medium text-destructive">{error.title}</p>
        <p className="mt-0.5 text-foreground/90">{error.message}</p>
        <p className="mt-0.5 text-muted-foreground">{error.action}</p>
      </div>
      <HostErrorActions error={error} />
    </div>
  )
}
