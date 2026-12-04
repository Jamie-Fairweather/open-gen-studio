"use client"

import type { ReactNode } from "react"
import type { DownloadJobView, DownloadStepView } from "@/lib/host"
import { formatBytes } from "@/lib/format"
import { cn } from "@/lib/utils"
import {
  checkPct,
  detailPct,
  formatPct,
  statusLabel,
  stepStatusIcon,
} from "./download-progress"
import { TransferRail } from "./transfer-rail"

/*
 * The one progress view for downloads and installs: Downloads, a tool's model card and
 * first-run setup all show a job with these, so bars, byte lines and step lists read the same.
 */

/**
 * A progress bar with its mono caption: what is happening on the left (bytes and ETA, or
 * the current step), the percent or state on the right.
 */
export function TransferSummary({
  value,
  label,
  idle,
  working,
  detail,
  status,
}: {
  /** 0–100. */
  value: number
  /** Accessible name of the bar, e.g. "Install progress". */
  label: string
  /** No percent to show: hides the fill. */
  idle?: boolean
  /** Pulse the track while a step runs that reports no percent of its own. */
  working?: boolean
  detail: ReactNode
  status: ReactNode
}) {
  return (
    <div className="space-y-2">
      <TransferRail value={value} label={label} idle={idle} working={working} />
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 font-mono text-2xs text-muted-foreground tabular-nums">
        <span>{detail}</span>
        <span className="text-foreground/85">{status}</span>
      </div>
    </div>
  )
}

/**
 * A job's steps, one mono line each: a status glyph, the label, and on the right the
 * bytes and percent (or Ready / Waiting / Failed). A non-download step of the live job
 * shows the percent parsed from its status line (`activeDetail`). A step reading a file
 * back to check its hash shows "Checking…" and how far the check is instead.
 */
export function DownloadStepList({
  items,
  activeJob,
  activeDetail = null,
  numbered = false,
}: {
  /** Steps in order, with a key unique across the list (two jobs may be merged). */
  items: { key: string; step: DownloadStepView }[]
  /** The job that is working now; only its steps take the live percent. */
  activeJob?: Pick<DownloadJobView, "steps"> | null
  /** The live status line, e.g. "Extracting… 20%". */
  activeDetail?: string | null
  /** Prefix each label with its position ("1."), for a long merged list. */
  numbered?: boolean
}) {
  return (
    <ul className="space-y-1.5 border-t border-border/50 pt-3">
      {items.map(({ key, step }, index) => {
        const isActive = step.status === "running" || step.status === "paused"
        const total = step.bytesTotal ?? 0
        const sized = total > 0
        const stepPct =
          sized && (isActive || step.status === "done" || step.bytesDone > 0)
            ? Math.min(100, (step.bytesDone / total) * 100)
            : null
        const livePct =
          isActive &&
          step.stepKind !== "http" &&
          activeJob?.steps.some((s) => s.id === step.id)
            ? detailPct(activeDetail)
            : null
        const rightPct = stepPct ?? livePct
        const checking = isActive ? checkPct(step) : null
        return (
          <li
            key={key}
            className={cn(
              "flex items-center justify-between gap-3 font-mono text-2xs",
              isActive
                ? "text-foreground"
                : step.status === "done"
                  ? "text-muted-foreground"
                  : "text-muted-foreground/80"
            )}
          >
            <span className="min-w-0 truncate">
              <span className="mr-2 inline-block w-3 text-center">
                {stepStatusIcon(step.status)}
              </span>
              {numbered ? (
                <>
                  <span className="text-muted-foreground/80">
                    {index + 1}.
                  </span>{" "}
                </>
              ) : null}
              {step.label}
            </span>
            <span className="shrink-0 tabular-nums">
              {sized
                ? isActive || step.bytesDone > 0
                  ? `${formatBytes(step.bytesDone)} / ${formatBytes(total)} · `
                  : `${formatBytes(total)} · `
                : null}
              {checking != null
                ? `Checking… ${formatPct(checking)}`
                : rightPct != null
                  ? formatPct(rightPct)
                  : statusLabel(step.status)}
            </span>
          </li>
        )
      })}
    </ul>
  )
}
