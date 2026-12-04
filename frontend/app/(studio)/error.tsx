"use client"

import { CrashScreen, type CrashError } from "@/components/shell/crash-screen"

/**
 * Catches a render crash in one studio page. The studio layout (titlebar, tabs, job queue)
 * stays up, so the user can switch to another tab, try again, or reload.
 */
export default function StudioPageError({
  error,
  unstable_retry,
}: {
  error: CrashError
  unstable_retry: () => void
}) {
  return <CrashScreen error={error} onRetry={unstable_retry} variant="panel" />
}
