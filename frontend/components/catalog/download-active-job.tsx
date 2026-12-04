"use client"

import { PauseIcon, PlayIcon, XIcon } from "lucide-react"
import type { DownloadJobView } from "@/lib/host"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import {
  activeStepOf,
  checkingLine,
  detailPct,
  formatPct,
  jobPct,
  transferLine,
  withoutTrailingPct,
} from "./download-progress"
import { DownloadStepList, TransferSummary } from "./download-progress-view"

/** In-progress download job plus pause/resume/cancel handlers and queue count. */
export type DownloadActiveJobProps = {
  active: DownloadJobView
  /** Jobs in the queue, this one included; named in the title when more than one. */
  pendingCount?: number
  speedBps: number
  /** No bytes have arrived for a while: say so instead of a frozen speed and ETA. */
  stalled?: boolean
  /** The live status line of a non-download step ("Extracting… 20%"). */
  activeDetail?: string | null
  onPause: (jobId: string) => void
  onResume: (jobId: string) => void
  onCancel: (jobId: string) => void
  /** `li` as a row of the Downloads list (default); `div` on its own, as in Tools. */
  as?: "li" | "div"
}

/**
 * In-progress download card: transfer rail, ETA, and per-step status, with Pause / Resume
 * and Cancel. Downloads and a tool's model card both show a running job with it.
 */
export function DownloadActiveJob({
  active,
  pendingCount = 0,
  speedBps,
  stalled = false,
  activeDetail = null,
  onPause,
  onResume,
  onCancel,
  as: Tag = "li",
}: DownloadActiveJobProps) {
  const activeStep = activeStepOf(active)
  const isTransfer = activeStep?.stepKind === "http"
  const pct = isTransfer ? jobPct(active) : detailPct(activeDetail)
  const workLabel =
    checkingLine(activeStep) ||
    (pct != null ? withoutTrailingPct(activeDetail) : activeDetail?.trim()) ||
    (activeStep ? `${activeStep.label}…` : "Working…")

  return (
    <Tag className="overflow-hidden rounded-2xl border border-primary/30 bg-card/80">
      <div className="space-y-4 p-4 md:p-5">
        <div className="flex items-center justify-between gap-3">
          <div className="min-w-0">
            <p className="flex items-center gap-1.5 truncate font-mono text-sm font-medium">
              {active.status === "paused" ? (
                <PauseIcon className="size-3.5 shrink-0 text-primary" />
              ) : (
                <Spinner className="size-3.5 shrink-0 text-primary" />
              )}
              {active.title}
              {pendingCount > 1 ? ` · ${pendingCount} jobs in queue` : null}
            </p>
          </div>
          <div className="flex shrink-0 gap-2">
            {active.status === "paused" ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="rounded-full before:hidden"
                onClick={() => onResume(active.id)}
              >
                <PlayIcon />
                Resume
              </Button>
            ) : (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="rounded-full before:hidden"
                onClick={() => onPause(active.id)}
              >
                <PauseIcon />
                Pause
              </Button>
            )}
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="rounded-full before:hidden"
              onClick={() => onCancel(active.id)}
            >
              <XIcon />
              Cancel
            </Button>
          </div>
        </div>

        <TransferSummary
          value={pct ?? 0}
          label={`${active.title} progress`}
          detail={transferLine(active, speedBps, { stalled }) ?? workLabel}
          status={pct != null ? formatPct(pct) : "-"}
        />

        {active.steps.length > 1 ? (
          <DownloadStepList
            items={active.steps.map((step) => ({ key: step.id, step }))}
            activeJob={active}
            activeDetail={activeDetail}
          />
        ) : null}
      </div>
    </Tag>
  )
}
