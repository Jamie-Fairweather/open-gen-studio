"use client"

import { RotateCwIcon } from "lucide-react"
import { useEffect } from "react"
import { BrandMark } from "@/components/brand/brand-mark"
import { Titlebar } from "@/components/shell/titlebar"
import { Button } from "@/components/ui/button"

/** The error a Next.js error boundary (`error.tsx`, `global-error.tsx`) hands its fallback. */
export type CrashError = Error & { digest?: string }

type CrashScreenProps = {
  error: CrashError
  /** Re-render the crashed part without reloading (Next's `unstable_retry`). */
  onRetry?: () => void
  /**
   * `window`: the shell itself crashed, so the studio titlebar is gone — cover the whole
   * window (splash and setup included) and bring a titlebar of our own. `panel`: only a
   * page crashed — fill the page area and keep the studio titlebar and tabs.
   */
  variant?: "window" | "panel"
}

/** Error text for the details box: the message plus Next's digest when there is one. */
function crashDetails(error: CrashError): string {
  const message = error.message || String(error)
  return error.digest ? `${message}\n\nDigest: ${error.digest}` : message
}

/**
 * Fallback for a render crash: says what happened, shows the error text (selectable, for
 * bug reports) and offers Reload — the only way back in release builds, where F5 is off.
 */
export function CrashScreen({
  error,
  onRetry,
  variant = "window",
}: CrashScreenProps) {
  useEffect(() => {
    console.error("[crash]", error)
  }, [error])

  const content = (
    <div className="mx-auto flex w-full max-w-lg flex-col gap-4 px-6">
      <div role="alert" className="space-y-2">
        <h1 className="font-heading text-xl font-semibold tracking-tight">
          Something went wrong
        </h1>
        <p className="text-sm text-muted-foreground">
          {variant === "window" ? "Open Gen Studio" : "This page"} hit a problem
          it couldn&apos;t recover from. Reload to carry on. If it keeps
          happening, copy the details below into a bug report.
        </p>
        <pre className="max-h-48 overflow-auto rounded-lg border bg-card p-3 text-xs break-words whitespace-pre-wrap text-muted-foreground">
          {crashDetails(error)}
        </pre>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button type="button" onClick={() => window.location.reload()}>
          <RotateCwIcon />
          Reload
        </Button>
        {onRetry ? (
          <Button type="button" variant="outline" onClick={onRetry}>
            Try again
          </Button>
        ) : null}
      </div>
    </div>
  )

  if (variant === "panel") {
    return (
      <div className="flex h-full min-h-0 flex-col items-center justify-center overflow-auto py-8">
        {content}
      </div>
    )
  }

  return (
    <div className="fixed inset-0 z-(--z-crash) flex flex-col bg-background">
      <Titlebar
        leading={
          <div className="flex items-center gap-2 text-sm font-medium">
            <BrandMark className="size-4" />
            <span className="hidden sm:inline">Open Gen Studio</span>
          </div>
        }
      />
      <div className="flex min-h-0 flex-1 flex-col items-center justify-center overflow-auto py-8">
        {content}
      </div>
    </div>
  )
}
