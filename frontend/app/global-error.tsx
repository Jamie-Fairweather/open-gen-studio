"use client"

import "./globals.css"
import { fontVariables } from "./fonts"
import { CrashScreen, type CrashError } from "@/components/shell/crash-screen"
import { cn } from "@/lib/utils"

/**
 * Last-resort boundary for a crash in the root layout itself. It replaces the layout, so it
 * brings its own `<html>`, styles and fonts; the crash screen adds a titlebar so the
 * frameless window can still be moved, closed or reloaded.
 */
export default function GlobalError({
  error,
  unstable_retry,
}: {
  error: CrashError
  unstable_retry: () => void
}) {
  return (
    <html lang="en" className={cn("dark antialiased", fontVariables)}>
      <body className="font-sans">
        <CrashScreen error={error} onRetry={unstable_retry} />
      </body>
    </html>
  )
}
