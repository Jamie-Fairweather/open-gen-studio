"use client"

import { getCurrentWindow } from "@tauri-apps/api/window"
import { HardDriveIcon } from "lucide-react"
import { useEffect, useRef, useSyncExternalStore } from "react"
import { Titlebar } from "@/components/shell/titlebar"
import { Button } from "@/components/ui/button"
import { useModalLayer } from "@/hooks/use-modal-layer"
import {
  getDataDirMoveActive,
  getDataDirMoveProgress,
  getDataDirMoveRestartNeeded,
  rejoinDataDirMove,
  subscribeDataDirMove,
  updateDataDirMove,
} from "@/lib/data-dir-move"
import { formatBytes } from "@/lib/format"
import { createListenerScope } from "@/lib/host/listener-scope"
import {
  getDataDirInfo,
  isDataDirMoving,
  isTauri,
  onDataDirCloseBlocked,
  onDataDirProgress,
  relaunchApp,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notifyError } from "@/lib/notify"
import { cn } from "@/lib/utils"

/**
 * Full-screen modal blocker during data-dir relocate: the studio (and the setup wizard,
 * if open) is inert until it closes. Subscribes to the move store and host progress; do
 * not dismiss until inactive.
 */
export function DataDirMoveOverlay() {
  const active = useSyncExternalStore(
    subscribeDataDirMove,
    getDataDirMoveActive,
    () => false
  )
  const restartNeeded = useSyncExternalStore(
    subscribeDataDirMove,
    getDataDirMoveRestartNeeded,
    () => false
  )
  const progress = useSyncExternalStore(
    subscribeDataDirMove,
    getDataDirMoveProgress,
    () => null
  )
  const coverRef = useRef<HTMLDivElement>(null)
  const showing = active || restartNeeded
  useModalLayer(coverRef, showing)

  useEffect(() => {
    if (!isTauri()) return
    let cancelled = false
    const listeners = createListenerScope()
    listeners.add(
      onDataDirProgress((p) => {
        if (cancelled) return
        updateDataDirMove(p)
      })
    )
    listeners.add(
      onDataDirCloseBlocked((message) => {
        notifyError(message, "Can't close yet")
      })
    )
    // A webview reload mid-move loses the overlay; ask Rust and put it back.
    rejoinDataDirMove({
      isMoving: isDataDirMoving,
      dataDirPath: async () => (await getDataDirInfo()).path,
      relaunch: relaunchApp,
      onError: (message) =>
        notifyHostError(message, "Could not change data folder"),
      isCancelled: () => cancelled,
    }).catch((e: unknown) => notifyHostError(e, "Could not change data folder"))
    return () => {
      cancelled = true
      listeners.dispose()
    }
  }, [])

  if (!showing) return null

  // `total: 0` means a stage with nothing to count yet (pausing, checking).
  const indeterminate = !progress || progress.total === 0
  const total = Math.max(1, progress?.total ?? 1)
  const current = Math.min(total, progress?.current ?? 0)
  const pct = Math.round((current / total) * 100)
  const message = progress?.message ?? "Moving library files…"
  const copying = progress?.stage === "copying" && progress.total > 0

  return (
    <div
      ref={coverRef}
      tabIndex={-1}
      className="fixed inset-0 z-(--z-data-move) flex flex-col bg-background outline-none"
      role="alertdialog"
      aria-modal="true"
      aria-label="Moving data folder"
      aria-busy={!restartNeeded}
    >
      <Titlebar
        leading={
          <div className="flex items-center gap-2 text-sm font-medium">
            <HardDriveIcon
              className="size-4 text-muted-foreground"
              aria-hidden
            />
            <span className="hidden sm:inline">Moving data folder</span>
          </div>
        }
      />
      <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-4 px-6">
        {restartNeeded ? (
          <div className="w-full max-w-md space-y-3 text-center">
            <h1 className="font-heading text-xl font-semibold tracking-tight">
              Restart to finish
            </h1>
            <p className="text-sm break-words text-muted-foreground select-text">
              {message}
            </p>
            <Button
              onClick={() => {
                getCurrentWindow()
                  .close()
                  .catch((e: unknown) =>
                    notifyHostError(e, "Couldn't close the window")
                  )
              }}
            >
              Close Open Gen Studio
            </Button>
          </div>
        ) : (
          <div className="w-full max-w-md space-y-3">
            <h1 className="text-center font-heading text-xl font-semibold tracking-tight">
              Moving your library
            </h1>
            <p className="text-center text-sm text-muted-foreground">
              Please wait — don&apos;t close the app until this finishes. Large
              model folders can take a while. If anything goes wrong, your
              library stays where it is.
            </p>
            <div
              className="h-2 overflow-hidden rounded-full bg-muted"
              role="progressbar"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={indeterminate ? undefined : pct}
            >
              <div
                className={cn(
                  "h-full rounded-full bg-primary transition-[width] duration-300 ease-out",
                  indeterminate && "animate-pulse motion-reduce:animate-none"
                )}
                style={{ width: indeterminate ? "15%" : `${pct}%` }}
              />
            </div>
            <p className="text-center font-mono text-xs text-muted-foreground">
              {message}
              {copying
                ? ` (${formatBytes(current)} of ${formatBytes(total)})`
                : ""}
            </p>
          </div>
        )}
      </div>
    </div>
  )
}
