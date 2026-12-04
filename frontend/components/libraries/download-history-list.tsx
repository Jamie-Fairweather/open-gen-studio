"use client"

import { RotateCcwIcon } from "lucide-react"
import type { DownloadJobView } from "@/lib/host"
import { HostErrorDetails } from "@/components/shell/host-error-details"
import { SectionLabel } from "@/components/shell/section-label"
import { Button } from "@/components/ui/button"
import { explainError } from "@/lib/explain-error"
import { cn } from "@/lib/utils"
import { statusLabel } from "./download-progress"

/** A finished job that can be started again from history: it failed or was cancelled. */
export function canRetryDownload(job: DownloadJobView): boolean {
  return job.status === "error" || job.status === "cancelled"
}

/**
 * Recent finished download jobs (empty list renders nothing). A failed or cancelled job has
 * Retry, so it can be started again without finding the picker it came from.
 */
export function DownloadHistoryList({
  history,
  onRetry,
  onClear,
}: {
  history: DownloadJobView[]
  /** Start the job again; without it, no Retry buttons show. */
  onRetry?: (job: DownloadJobView) => void
  /** Drop every finished job from the list; without it, no Clear button shows. */
  onClear?: () => void
}) {
  if (history.length === 0) return null
  return (
    <li className="pt-2">
      <div className="mb-2 flex items-center justify-between gap-3">
        <SectionLabel mono>Recent</SectionLabel>
        {onClear ? (
          <Button
            type="button"
            size="xs"
            variant="ghost"
            className="text-muted-foreground"
            onClick={onClear}
          >
            Clear finished
          </Button>
        ) : null}
      </div>
      <ul className="divide-y divide-border/50 rounded-2xl border border-border/60 bg-card/40">
        {history.map((job) => (
          <li
            key={job.id}
            className="flex items-center justify-between gap-3 px-4 py-3.5 md:px-5"
          >
            <div className="min-w-0">
              <p className="truncate text-sm font-medium">{job.title}</p>
              {job.status === "error" ? (
                // Plain words and a next step, like a toast; the raw text is in Copy diagnostics.
                <HostErrorDetails
                  className="mt-1"
                  error={explainError(
                    job.error?.trim() || "The download failed.",
                    "Download failed"
                  )}
                />
              ) : job.error ? (
                // Full text, selectable, so it can be read and pasted into a bug report.
                <p className="mt-0.5 text-xs break-words whitespace-pre-wrap text-muted-foreground select-text">
                  {job.error}
                </p>
              ) : (
                <p className="mt-0.5 truncate text-xs text-muted-foreground">
                  {statusLabel(job.status)}
                </p>
              )}
            </div>
            <div className="flex shrink-0 items-center gap-3">
              <span
                className={cn(
                  "text-xs font-medium",
                  job.status === "done" && "text-success-foreground",
                  job.status === "error" && "text-destructive",
                  (job.status === "cancelled" || job.status === "paused") &&
                    "text-muted-foreground"
                )}
              >
                {statusLabel(job.status)}
              </span>
              {onRetry && canRetryDownload(job) ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="rounded-full before:hidden"
                  aria-label={`Retry ${job.title}`}
                  onClick={() => onRetry(job)}
                >
                  <RotateCcwIcon />
                  Retry
                </Button>
              ) : null}
            </div>
          </li>
        ))}
      </ul>
    </li>
  )
}
