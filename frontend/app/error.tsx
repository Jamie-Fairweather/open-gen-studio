"use client"

import { CrashScreen, type CrashError } from "@/components/shell/crash-screen"

/**
 * Catches a render crash in the studio shell (anything under the root layout). The studio
 * titlebar went down with it, so the crash screen covers the window and brings its own.
 */
export default function RootError({
  error,
  unstable_retry,
}: {
  error: CrashError
  unstable_retry: () => void
}) {
  return <CrashScreen error={error} onRetry={unstable_retry} />
}
